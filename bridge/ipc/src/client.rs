//! Plugin side: find a registered app, attach to it, exchange blocks.

use crate::layout::{
    self, app_state, process_mode, response_status, Channel, Request, Response, MAGIC, MAX_EVENTS,
    MAX_FRAMES, MAX_INPUTS, MAX_OUTPUTS, PROTOCOL_VERSION,
};
use crate::os::{process_alive, Shm, Signal};
use crate::registry::{AppEntry, Registry};
use crate::server::SessionInfo;
use std::fmt;
use std::io;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub enum ConnectError {
    /// No registered app (matching the target).
    NotFound,
    /// The app is attached to another plugin instance.
    Busy(String),
    Incompatible(String),
    Io(io::Error),
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConnectError::NotFound => write!(f, "no app registered"),
            ConnectError::Busy(id) => write!(f, "'{id}' is used by another plugin instance"),
            ConnectError::Incompatible(m) => write!(f, "incompatible app: {m}"),
            ConnectError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl From<io::Error> for ConnectError {
    fn from(e: io::Error) -> Self {
        ConnectError::Io(e)
    }
}

/// Apps currently registered and alive.
pub fn list_apps() -> io::Result<Vec<AppEntry>> {
    Ok(Registry::open()?.list())
}

/// Result of one block exchange.
pub enum Outcome<'a> {
    Done(&'a Response),
    /// The app answered but has no engine for this session yet.
    NotReady,
    /// No answer in time; the request stays pending.
    Timeout,
    /// The previous request is still unanswered, nothing was sent.
    Stalled,
}

pub struct Connection {
    shm: Shm,
    req_sig: Signal,
    resp_sig: Signal,
    token: u64,
    entry: AppEntry,
    pending: Option<(u32, Instant)>,
}

impl Connection {
    /// `target`: app id to attach to; `None` = the first free app.
    pub fn connect(target: Option<&str>, session: &SessionInfo) -> Result<Connection, ConnectError> {
        let reg = Registry::open()?;
        let apps: Vec<AppEntry> =
            reg.list().into_iter().filter(|a| target.map_or(true, |t| a.app_id == t)).collect();
        if apps.is_empty() {
            return Err(ConnectError::NotFound);
        }
        let mut last = ConnectError::NotFound;
        for app in apps {
            match Self::attach(app, session) {
                Ok(c) => return Ok(c),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    fn attach(entry: AppEntry, session: &SessionInfo) -> Result<Connection, ConnectError> {
        let name = layout::channel_name(entry.pid, entry.generation);
        let shm = Shm::open(&name, std::mem::size_of::<Channel>())?;
        // SAFETY: header is written before the slot became READY and never changes.
        let ch = unsafe { &*(shm.ptr() as *const Channel) };
        let h = unsafe { *ch.header.get() };
        if h.magic != MAGIC || h.version != PROTOCOL_VERSION {
            return Err(ConnectError::Incompatible(format!("protocol {}", h.version)));
        }
        if h.channel_size as usize != std::mem::size_of::<Channel>()
            || h.max_frames as usize != MAX_FRAMES
            || h.max_inputs as usize != MAX_INPUTS
            || h.max_outputs as usize != MAX_OUTPUTS
            || h.max_events as usize != MAX_EVENTS
        {
            return Err(ConnectError::Incompatible("layout size mismatch".into()));
        }
        let req_sig = Signal::open(&format!("{name}.req"))?;
        let resp_sig = Signal::open(&format!("{name}.resp"))?;

        let c = &ch.control;
        if c.app_state.load(Ordering::Acquire) != app_state::RUNNING {
            return Err(ConnectError::NotFound);
        }
        let token = new_token();
        let mut cur = 0u64;
        loop {
            match c.owner_token.compare_exchange(cur, token, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => break,
                Err(other) => {
                    // take over only from a dead host
                    if cur == 0 && !process_alive(c.owner_pid.load(Ordering::Acquire)) {
                        cur = other;
                        continue;
                    }
                    return Err(ConnectError::Busy(entry.app_id.clone()));
                }
            }
        }
        c.owner_pid.store(std::process::id(), Ordering::Release);
        let s = &c.session;
        s.sample_rate_bits.store(session.sample_rate.to_bits(), Ordering::Release);
        s.max_frames.store(session.max_frames.min(MAX_FRAMES as u32), Ordering::Release);
        s.num_inputs.store(session.num_inputs.min(MAX_INPUTS as u32), Ordering::Release);
        s.num_outputs.store(session.num_outputs.min(MAX_OUTPUTS as u32), Ordering::Release);
        s.process_mode.store(
            if session.offline { process_mode::OFFLINE } else { process_mode::REALTIME },
            Ordering::Release,
        );
        c.attach_seq.fetch_add(1, Ordering::AcqRel);
        c.doorbell.fetch_add(1, Ordering::AcqRel);
        req_sig.notify(&c.doorbell);

        // a request left by a previous owner must be answered before we write a new one
        let req = c.req_seq.load(Ordering::Acquire);
        let pending = (req != c.resp_seq.load(Ordering::Acquire)).then(|| (req, Instant::now()));
        Ok(Connection { shm, req_sig, resp_sig, token, entry, pending })
    }

    // Unbounded lifetime: the mapping outlives every use inside `self`'s methods.
    fn ch<'a>(&self) -> &'a Channel {
        // SAFETY: mapped for the connection's lifetime.
        unsafe { &*(self.shm.ptr() as *const Channel) }
    }

    pub fn app(&self) -> &AppEntry {
        &self.entry
    }

    /// Fill a request, send it and wait up to `timeout` for the answer.
    pub fn process(&mut self, fill: impl FnOnce(&mut Request), timeout: Duration) -> Outcome<'_> {
        let c = &self.ch().control;
        if let Some((seq, _)) = self.pending {
            if c.resp_seq.load(Ordering::Acquire) != seq {
                return Outcome::Stalled;
            }
            self.pending = None;
        }
        let ch: &Channel = unsafe { &*(self.shm.ptr() as *const Channel) };
        // SAFETY: no request is outstanding, so the request buffer is ours.
        fill(unsafe { &mut *ch.request.get() });
        let prev = c.req_seq.load(Ordering::Relaxed);
        let seq = prev.wrapping_add(1);
        c.req_seq.store(seq, Ordering::Release);
        c.doorbell.fetch_add(1, Ordering::AcqRel);
        self.req_sig.notify(&c.doorbell);

        if !self.resp_sig.wait_while_eq(&c.resp_seq, prev, timeout) {
            self.pending = Some((seq, Instant::now()));
            return Outcome::Timeout;
        }
        // SAFETY: the app published the response (release on resp_seq, acquired above).
        let resp = unsafe { &*ch.response.get() };
        if resp.status == response_status::OK {
            Outcome::Done(resp)
        } else {
            Outcome::NotReady
        }
    }

    /// How long the current request has been unanswered.
    pub fn stalled_for(&self) -> Option<Duration> {
        self.pending.map(|(_, t)| t.elapsed())
    }

    /// The app is running and we still own the channel.
    pub fn is_alive(&self) -> bool {
        let c = &self.ch().control;
        c.app_state.load(Ordering::Acquire) == app_state::RUNNING
            && c.owner_token.load(Ordering::Acquire) == self.token
            && process_alive(self.entry.pid)
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let c = &self.ch().control;
        if c.owner_token.compare_exchange(self.token, 0, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            c.owner_pid.store(0, Ordering::Release);
            c.attach_seq.fetch_add(1, Ordering::AcqRel);
            c.doorbell.fetch_add(1, Ordering::AcqRel);
            self.req_sig.notify(&c.doorbell);
        }
    }
}

fn new_token() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let local = &nanos as *const u64 as u64; // a little per-instance entropy
    ((std::process::id() as u64) << 32) ^ nanos ^ local.rotate_left(17) | 1
}
