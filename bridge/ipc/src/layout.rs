//! Binary layout of the shared-memory segments (protocol version 2).
//!
//! Everything is `#[repr(C)]`, little-endian, fixed size, so an app written in any language can
//! implement the server side by mapping the same structs. See `bridge/README.md`.

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU32, AtomicU64};

/// `b"UBRIDGE1"` read as a little-endian u64.
pub const MAGIC: u64 = u64::from_le_bytes(*b"UBRIDGE1");
/// v2: automatable parameters in the request.
pub const PROTOCOL_VERSION: u32 = 2;

/// Largest block exchanged in one request; the plugin splits longer host blocks.
pub const MAX_FRAMES: usize = 4096;
pub const MAX_INPUTS: usize = 2;
pub const MAX_OUTPUTS: usize = 32;
pub const MAX_EVENTS: usize = 1024;
/// Automatable plugin parameters ("A".."P", 0..1) forwarded to the app.
pub const MAX_PARAMS: usize = 16;
/// Apps that can be registered at the same time.
pub const MAX_SLOTS: usize = 16;
/// Bytes of an app id / display name (UTF-8, zero padded).
pub const NAME_LEN: usize = 64;

// ---------------------------------------------------------------- registry

pub mod slot_state {
    pub const FREE: u32 = 0;
    pub const CLAIMING: u32 = 1;
    pub const READY: u32 = 2;
}

/// Zero-initialised by the OS; all zero = empty registry.
#[repr(C)]
pub struct RegistryHeader {
    pub magic: AtomicU64,
    pub version: AtomicU32,
    pub next_generation: AtomicU32,
}

/// Names are packed into atomics so readers never race on plain bytes.
#[repr(C)]
pub struct Slot {
    pub state: AtomicU32,
    pub pid: AtomicU32,
    pub generation: AtomicU32,
    pub num_outputs: AtomicU32,
    pub app_id: [AtomicU64; NAME_LEN / 8],
    pub display_name: [AtomicU64; NAME_LEN / 8],
}

#[repr(C)]
pub struct Registry {
    pub header: RegistryHeader,
    pub slots: [Slot; MAX_SLOTS],
}

// ---------------------------------------------------------------- channel

/// Written once by the app before the slot becomes READY.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ChannelHeader {
    pub magic: u64,
    pub version: u32,
    /// `size_of::<Channel>()`, checked by the plugin.
    pub channel_size: u32,
    pub max_frames: u32,
    pub max_inputs: u32,
    pub max_outputs: u32,
    pub max_events: u32,
    /// Output channels the app renders (2 = stereo, 16 = 8 stereo buses, …).
    pub num_outputs: u32,
    pub _reserved: u32,
}

pub mod app_state {
    pub const STARTING: u32 = 0;
    pub const RUNNING: u32 = 1;
    pub const CLOSED: u32 = 2;
}

pub mod process_mode {
    pub const REALTIME: u32 = 0;
    pub const BUFFERED: u32 = 1;
    pub const OFFLINE: u32 = 2;
}

/// Session parameters, written by the plugin before it bumps `attach_seq`.
#[repr(C)]
pub struct SessionBlock {
    pub sample_rate_bits: AtomicU64,
    pub max_frames: AtomicU32,
    pub num_inputs: AtomicU32,
    pub num_outputs: AtomicU32,
    pub process_mode: AtomicU32,
}

#[repr(C)]
pub struct Control {
    pub app_state: AtomicU32,
    /// Process id of the attached plugin host, 0 = none.
    pub owner_pid: AtomicU32,
    /// Random token of the attached plugin instance, 0 = free.
    pub owner_token: AtomicU64,
    /// Bumped by the plugin on every attach / detach.
    pub attach_seq: AtomicU32,
    /// Bumped by the plugin on every message (request, attach, detach): the app waits on it.
    pub doorbell: AtomicU32,
    /// Sequence of the last request written by the plugin.
    pub req_seq: AtomicU32,
    /// Sequence of the last request answered by the app (the plugin waits on it).
    pub resp_seq: AtomicU32,
    pub session: SessionBlock,
}

pub mod transport_flags {
    pub const PLAYING: u32 = 1 << 0;
    pub const RECORDING: u32 = 1 << 1;
    pub const HAS_TEMPO: u32 = 1 << 2;
    pub const HAS_BEATS: u32 = 1 << 3;
    pub const HAS_SAMPLES: u32 = 1 << 4;
    pub const HAS_TIME_SIG: u32 = 1 << 5;
    pub const HAS_LOOP: u32 = 1 << 6;
    pub const HAS_BAR: u32 = 1 << 7;
    pub const HAS_SECONDS: u32 = 1 << 8;
    /// Host renders offline (bounce / freeze): no deadline.
    pub const OFFLINE: u32 = 1 << 9;
}

/// Host transport at the first frame of the request.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TransportInfo {
    pub flags: u32,
    pub time_sig_num: u32,
    pub time_sig_den: u32,
    pub _reserved: u32,
    pub tempo: f64,
    pub pos_beats: f64,
    pub pos_seconds: f64,
    pub pos_samples: i64,
    pub bar_start_beats: f64,
    pub loop_start_beats: f64,
    pub loop_end_beats: f64,
}

impl TransportInfo {
    pub fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }
    pub fn playing(&self) -> bool {
        self.has(transport_flags::PLAYING)
    }
    pub fn tempo(&self) -> Option<f64> {
        self.has(transport_flags::HAS_TEMPO).then_some(self.tempo)
    }
    pub fn pos_beats(&self) -> Option<f64> {
        self.has(transport_flags::HAS_BEATS).then_some(self.pos_beats)
    }
}

/// A short MIDI 1.0 message at a frame offset inside the request.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MidiEvent {
    pub frame: u32,
    pub len: u8,
    pub data: [u8; 3],
}

impl MidiEvent {
    pub fn bytes(&self) -> &[u8] {
        &self.data[..(self.len as usize).min(3)]
    }
}

#[repr(C)]
pub struct Request {
    pub frames: u32,
    pub num_inputs: u32,
    pub num_outputs: u32,
    pub num_events: u32,
    pub sample_rate: f64,
    pub transport: TransportInfo,
    /// Bit i set: `params[i]` changed since the last request (or differs from its default on
    /// the first request after attach).
    pub params_changed: u32,
    /// MIDI channel the parameters apply to: 0 = all, 1..16 = that channel only.
    pub param_channel: u32,
    pub params: [f32; MAX_PARAMS],
    pub events: [MidiEvent; MAX_EVENTS],
    pub inputs: [[f32; MAX_FRAMES]; MAX_INPUTS],
}

pub mod response_status {
    pub const OK: u32 = 1;
    /// The app is attached but cannot render yet: the plugin outputs silence.
    pub const NOT_READY: u32 = 2;
}

#[repr(C)]
pub struct Response {
    pub status: u32,
    pub num_outputs: u32,
    pub outputs: [[f32; MAX_FRAMES]; MAX_OUTPUTS],
}

#[repr(C)]
pub struct Channel {
    pub header: UnsafeCell<ChannelHeader>,
    pub control: Control,
    /// Owned by the plugin until `req_seq` is published, then by the app until `resp_seq`.
    pub request: UnsafeCell<Request>,
    /// Owned by the app until `resp_seq` is published, then read by the plugin.
    pub response: UnsafeCell<Response>,
}

// SAFETY: the plain parts (`header`, `request`, `response`) are handed over between the two sides
// with the release/acquire sequence counters in `Control`; only one side touches each at a time.
unsafe impl Sync for Channel {}
unsafe impl Sync for Registry {}

// ---------------------------------------------------------------- names

/// Short names: macOS limits POSIX shm names to 31 bytes.
pub fn registry_name() -> String {
    "ubr1.reg".to_string()
}

pub fn channel_name(pid: u32, generation: u32) -> String {
    format!("ubr1.ch.{pid}.{generation}")
}

pub fn pack_name(s: &str, dst: &[AtomicU64; NAME_LEN / 8]) {
    let mut buf = [0u8; NAME_LEN];
    let mut n = s.len().min(NAME_LEN - 1);
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    buf[..n].copy_from_slice(&s.as_bytes()[..n]);
    for (i, w) in dst.iter().enumerate() {
        let mut b = [0u8; 8];
        b.copy_from_slice(&buf[i * 8..i * 8 + 8]);
        w.store(u64::from_le_bytes(b), std::sync::atomic::Ordering::Relaxed);
    }
}

pub fn unpack_name(src: &[AtomicU64; NAME_LEN / 8]) -> String {
    let mut buf = [0u8; NAME_LEN];
    for (i, w) in src.iter().enumerate() {
        buf[i * 8..i * 8 + 8]
            .copy_from_slice(&w.load(std::sync::atomic::Ordering::Relaxed).to_le_bytes());
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(NAME_LEN);
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_round_trip_and_truncation() {
        let w: [AtomicU64; NAME_LEN / 8] = Default::default();
        pack_name("sycore-z16", &w);
        assert_eq!(unpack_name(&w), "sycore-z16");
        let long = "è".repeat(40);
        pack_name(&long, &w);
        let back = unpack_name(&w);
        assert!(back.len() < NAME_LEN && long.starts_with(&back));
    }

    #[test]
    fn layout_sizes_are_stable() {
        assert_eq!(std::mem::size_of::<MidiEvent>(), 8);
        assert_eq!(std::mem::size_of::<TransportInfo>(), 72);
        assert_eq!(std::mem::size_of::<ChannelHeader>(), 40);
        assert_eq!(std::mem::align_of::<Channel>(), 8);
    }
}
