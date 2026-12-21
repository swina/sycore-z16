//! App side: register with the bridge and render blocks for the plugin, synchronously.
//!
//! ```ignore
//! let server = BridgeServer::start(AppInfo::new("my-app", "My App", 2), MyHandler::default())?;
//! // keep `server` alive; dropping it unregisters the app
//! ```

use crate::layout::{
    self, app_state, process_mode, response_status, Channel, ChannelHeader, MidiEvent,
    TransportInfo, MAGIC, MAX_EVENTS, MAX_FRAMES, MAX_INPUTS, MAX_OUTPUTS, MAX_PARAMS, PROTOCOL_VERSION,
};
use crate::os::{boost_current_thread, process_alive, Shm, Signal};
use crate::registry::Registry;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How the app presents itself in the registry.
#[derive(Clone, Debug)]
pub struct AppInfo {
    /// Stable id stored in DAW projects (e.g. `"sycore-z16"`).
    pub app_id: String,
    pub display_name: String,
    /// Output channels rendered per block (1..=32).
    pub num_outputs: u32,
}

impl AppInfo {
    pub fn new(app_id: &str, display_name: &str, num_outputs: u32) -> Self {
        Self {
            app_id: app_id.to_string(),
            display_name: display_name.to_string(),
            num_outputs: num_outputs.clamp(1, MAX_OUTPUTS as u32),
        }
    }
}

/// Parameters of the plugin session, fixed until the next attach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SessionInfo {
    pub sample_rate: f64,
    pub max_frames: u32,
    pub num_inputs: u32,
    /// Channels the host layout carries (the app may render fewer or more; extra are dropped).
    pub num_outputs: u32,
    pub offline: bool,
}

/// One block to render. Outputs are zeroed before [`BridgeHandler::process`].
pub struct Block<'a> {
    pub frames: usize,
    pub sample_rate: f64,
    pub transport: &'a TransportInfo,
    /// Sorted by frame.
    pub events: &'a [MidiEvent],
    /// Plugin parameters A..P (0..1) and the bit mask of those that changed.
    pub params: &'a [f32; MAX_PARAMS],
    pub params_changed: u32,
    /// MIDI channel the parameters apply to: 0 = all, 1..16 = that channel only.
    pub param_channel: u32,
    inputs: &'a [[f32; MAX_FRAMES]],
    outputs: &'a mut [[f32; MAX_FRAMES]],
}

impl Block<'_> {
    pub fn num_inputs(&self) -> usize {
        self.inputs.len()
    }
    pub fn num_outputs(&self) -> usize {
        self.outputs.len()
    }
    pub fn input(&self, ch: usize) -> &[f32] {
        &self.inputs[ch][..self.frames]
    }
    pub fn output(&mut self, ch: usize) -> &mut [f32] {
        &mut self.outputs[ch][..self.frames]
    }
}

/// Implemented by the app. Every call runs on the bridge thread, one at a time.
pub trait BridgeHandler: Send + 'static {
    /// A plugin attached: switch the engine to bridge rendering (stop the own audio device).
    /// Return `false` to answer NOT_READY (silence) until the next attach.
    fn attach(&mut self, session: &SessionInfo) -> bool;
    /// The plugin detached (or its host died): go back to the own audio device.
    fn detach(&mut self);
    fn process(&mut self, block: &mut Block<'_>);
}

/// Live state for the app UI.
#[derive(Default)]
pub struct ServerStatus {
    attached: AtomicBool,
    host_pid: AtomicU32,
    sample_rate: AtomicU32,
}

impl ServerStatus {
    pub fn attached(&self) -> bool {
        self.attached.load(Ordering::Relaxed)
    }
    pub fn host_pid(&self) -> u32 {
        self.host_pid.load(Ordering::Relaxed)
    }
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.load(Ordering::Relaxed)
    }
}

pub struct BridgeServer {
    stop: Arc<AtomicBool>,
    status: Arc<ServerStatus>,
    thread: Option<JoinHandle<()>>,
}

impl BridgeServer {
    pub fn start<H: BridgeHandler>(info: AppInfo, handler: H) -> io::Result<BridgeServer> {
        let registry = Registry::open()?;
        let (slot, generation) = registry.claim(&info.app_id, &info.display_name, info.num_outputs)?;
        let name = layout::channel_name(std::process::id(), generation);
        let setup = (|| -> io::Result<(Shm, Signal, Signal)> {
            let (mut shm, _) = Shm::create(&name, std::mem::size_of::<Channel>())?;
            shm.unlink_on_drop(&name);
            let req = Signal::create(&format!("{name}.req"))?;
            let resp = Signal::create(&format!("{name}.resp"))?;
            Ok((shm, req, resp))
        })();
        let (shm, req_sig, resp_sig) = match setup {
            Ok(v) => v,
            Err(e) => {
                registry.release(slot, generation);
                return Err(e);
            }
        };
        // SAFETY: freshly created segment of exactly this size; nobody else knows it yet.
        let ch = unsafe { &*(shm.ptr() as *const Channel) };
        unsafe {
            *ch.header.get() = ChannelHeader {
                magic: MAGIC,
                version: PROTOCOL_VERSION,
                channel_size: std::mem::size_of::<Channel>() as u32,
                max_frames: MAX_FRAMES as u32,
                max_inputs: MAX_INPUTS as u32,
                max_outputs: MAX_OUTPUTS as u32,
                max_events: MAX_EVENTS as u32,
                num_outputs: info.num_outputs,
                _reserved: 0,
            };
        }
        let c = &ch.control;
        c.owner_token.store(0, Ordering::Relaxed);
        c.owner_pid.store(0, Ordering::Relaxed);
        let s = c.req_seq.load(Ordering::Relaxed);
        c.resp_seq.store(s, Ordering::Relaxed);
        c.app_state.store(app_state::RUNNING, Ordering::Release);
        registry.publish(slot);

        let stop = Arc::new(AtomicBool::new(false));
        let status = Arc::new(ServerStatus::default());
        let mut worker = Worker {
            registry,
            slot,
            generation,
            shm,
            req_sig,
            resp_sig,
            handler,
            attached: false,
            ready: false,
            last_attach: c.attach_seq.load(Ordering::Acquire),
            session: None,
            stop: Arc::clone(&stop),
            status: Arc::clone(&status),
        };
        let thread = std::thread::Builder::new()
            .name("universal-bridge".into())
            .spawn(move || worker.run())?;
        Ok(BridgeServer { stop, status, thread: Some(thread) })
    }

    pub fn status(&self) -> Arc<ServerStatus> {
        Arc::clone(&self.status)
    }
}

impl Drop for BridgeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Worker<H: BridgeHandler> {
    registry: Registry,
    slot: usize,
    generation: u32,
    shm: Shm,
    req_sig: Signal,
    resp_sig: Signal,
    handler: H,
    attached: bool,
    ready: bool,
    last_attach: u32,
    session: Option<SessionInfo>,
    stop: Arc<AtomicBool>,
    status: Arc<ServerStatus>,
}

impl<H: BridgeHandler> Worker<H> {
    // Unbounded lifetime: the mapping outlives every use inside `self`'s methods.
    fn ch<'a>(&self) -> &'a Channel {
        // SAFETY: mapped for the worker's lifetime.
        unsafe { &*(self.shm.ptr() as *const Channel) }
    }

    fn run(&mut self) {
        boost_current_thread();
        let mut last_owner_check = Instant::now();
        while !self.stop.load(Ordering::Acquire) {
            let bell = self.ch().control.doorbell.load(Ordering::Acquire);

            let a = self.ch().control.attach_seq.load(Ordering::Acquire);
            if a != self.last_attach {
                self.last_attach = a;
                self.on_attach_change();
            }

            if self.attached && last_owner_check.elapsed() > Duration::from_secs(1) {
                last_owner_check = Instant::now();
                let pid = self.ch().control.owner_pid.load(Ordering::Acquire);
                if !process_alive(pid) {
                    // the host died without detaching
                    let c = &self.ch().control;
                    c.owner_token.store(0, Ordering::Release);
                    c.owner_pid.store(0, Ordering::Release);
                    self.set_detached();
                }
            }

            let c = &self.ch().control;
            let req = c.req_seq.load(Ordering::Acquire);
            if req != c.resp_seq.load(Ordering::Relaxed) {
                self.answer(req);
                continue;
            }

            self.req_sig
                .wait_while_eq(&self.ch().control.doorbell, bell, Duration::from_millis(100));
        }
        self.set_detached();
        let c = &self.ch().control;
        c.app_state.store(app_state::CLOSED, Ordering::Release);
        self.resp_sig.notify(&c.resp_seq);
        self.registry.release(self.slot, self.generation);
    }

    fn on_attach_change(&mut self) {
        let c = &self.ch().control;
        let owner = c.owner_token.load(Ordering::Acquire);
        if self.attached {
            self.set_detached();
        }
        if owner == 0 {
            return;
        }
        let s = &c.session;
        let info = SessionInfo {
            sample_rate: f64::from_bits(s.sample_rate_bits.load(Ordering::Acquire)),
            max_frames: s.max_frames.load(Ordering::Acquire).min(MAX_FRAMES as u32),
            num_inputs: s.num_inputs.load(Ordering::Acquire).min(MAX_INPUTS as u32),
            num_outputs: s.num_outputs.load(Ordering::Acquire).min(MAX_OUTPUTS as u32),
            offline: s.process_mode.load(Ordering::Acquire) == process_mode::OFFLINE,
        };
        self.attached = true;
        self.ready = self.handler.attach(&info);
        self.session = Some(info);
        self.status.host_pid.store(c.owner_pid.load(Ordering::Relaxed), Ordering::Relaxed);
        self.status.sample_rate.store(info.sample_rate as u32, Ordering::Relaxed);
        self.status.attached.store(true, Ordering::Relaxed);
    }

    fn set_detached(&mut self) {
        if self.attached {
            self.handler.detach();
        }
        self.attached = false;
        self.ready = false;
        self.session = None;
        self.status.attached.store(false, Ordering::Relaxed);
        self.status.host_pid.store(0, Ordering::Relaxed);
    }

    fn answer(&mut self, seq: u32) {
        let ch: &Channel = unsafe { &*(self.shm.ptr() as *const Channel) };
        // SAFETY: the plugin published the request with `req_seq` (release) and does not touch
        // either buffer until we publish `resp_seq`.
        let req = unsafe { &*ch.request.get() };
        let resp = unsafe { &mut *ch.response.get() };
        let frames = (req.frames as usize).min(MAX_FRAMES);
        // the block carries the host layout's channels; the app maps its own outputs onto them
        let n_out = (req.num_outputs as usize).min(MAX_OUTPUTS);
        let n_in = (req.num_inputs as usize).min(MAX_INPUTS);
        let n_ev = (req.num_events as usize).min(MAX_EVENTS);
        for o in resp.outputs[..n_out].iter_mut() {
            o[..frames].fill(0.0);
        }
        if self.attached && self.ready && frames > 0 {
            let mut block = Block {
                frames,
                sample_rate: req.sample_rate,
                transport: &req.transport,
                events: &req.events[..n_ev],
                params: &req.params,
                params_changed: req.params_changed,
                param_channel: req.param_channel.min(16),
                inputs: &req.inputs[..n_in],
                outputs: &mut resp.outputs[..n_out],
            };
            self.handler.process(&mut block);
            resp.status = response_status::OK;
        } else {
            resp.status = response_status::NOT_READY;
        }
        resp.num_outputs = n_out as u32;
        ch.control.resp_seq.store(seq, Ordering::Release);
        self.resp_sig.notify(&ch.control.resp_seq);
    }
}
