//! The standalone app's audio: the engine of `z16-core` on a cpal device, its CPU settings, and
//! the handover to the Universal Bridge.

use crate::player::{mixer, Mixer, Remote};
use crate::compare;
use crate::recorder::Recorder;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, HostId, SampleFormat, SampleRate, Stream, StreamConfig};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
pub use z16_core::audio_engine::*;
use z16_core::host::HostRenderer;
use z16_core::voice_engine::{ChannelRuntime, NUM_CHANNELS};

// ==================== CPU & MULTI-CORE THREADING CONFIG + OS AFFINITY ====================

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AudioCpuConfig {
    /// 0 = Auto, 1..=logical_cores = fixed DSP worker thread count (including audio callback thread)
    #[serde(default)]
    pub dsp_threads: u32,
    /// 0 = All Cores (unrestricted), 1..=logical_cores = limit OS process/thread CPU core affinity
    #[serde(default)]
    pub app_max_cores: u32,
    /// Automatically sleep silent channels and Master Aux FX after tails decay below -120 dBFS
    #[serde(default = "default_true")]
    pub idle_sleep: bool,
}

impl Default for AudioCpuConfig {
    fn default() -> Self {
        Self {
            dsp_threads: 0,   // Auto
            app_max_cores: 0, // All Cores
            idle_sleep: true,
        }
    }
}

pub fn logical_cpu_cores() -> u32 {
    std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(1)
        .max(1)
}

pub fn resolve_dsp_threads(dsp_threads: u32, app_max_cores: u32, total_cores: u32) -> usize {
    let total = total_cores.max(1);
    let max_allowed = if app_max_cores == 0 {
        total
    } else {
        app_max_cores.min(total)
    }
    .max(1);

    let target = if dsp_threads == 0 {
        // Auto: 1 thread on 1-2 core CPUs, otherwise half the allowed cores (clamped 2..=6)
        if max_allowed <= 2 {
            1
        } else {
            (max_allowed / 2).clamp(2, 6)
        }
    } else {
        dsp_threads.clamp(1, max_allowed)
    };
    (target.clamp(1, 16)) as usize
}

#[cfg(target_os = "windows")]
mod os_affinity {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessAffinityMask(
            h_process: isize,
            lp_process_affinity_mask: *mut usize,
            lp_system_affinity_mask: *mut usize,
        ) -> i32;
        fn SetProcessAffinityMask(h_process: isize, dw_process_affinity_mask: usize) -> i32;
    }

    pub fn apply_process(max_cores: usize) -> Result<String, String> {
        unsafe {
            let proc = GetCurrentProcess();
            let mut proc_mask: usize = 0;
            let mut sys_mask: usize = 0;
            if GetProcessAffinityMask(proc, &mut proc_mask, &mut sys_mask) == 0 || sys_mask == 0 {
                return Err("Failed to query Windows CPU affinity mask".to_string());
            }
            let target_mask = if max_cores == 0 {
                sys_mask
            } else {
                let mut mask: usize = 0;
                let mut picked: usize = 0;
                for bit in 0..(usize::BITS as usize) {
                    let b = 1usize << bit;
                    if (sys_mask & b) != 0 {
                        mask |= b;
                        picked += 1;
                        if picked >= max_cores {
                            break;
                        }
                    }
                }
                if mask == 0 {
                    sys_mask
                } else {
                    mask
                }
            };
            if SetProcessAffinityMask(proc, target_mask) == 0 {
                return Err("Failed to apply Windows process CPU affinity".to_string());
            }
            let count = target_mask.count_ones();
            Ok(if max_cores == 0 {
                format!("All {} Cores (Win Affinity)", count)
            } else {
                format!("Pinned {} Core(s) (Win Affinity)", count)
            })
        }
    }

    pub fn apply_current_thread(_max_cores: usize, _total_cores: usize) {
        // Process-level affinity on Windows automatically governs all threads in the process.
    }
}

#[cfg(target_os = "linux")]
mod os_affinity {
    #[repr(C)]
    struct CpuSet {
        bits: [usize; 16],
    }

    extern "C" {
        fn sched_setaffinity(pid: i32, cpusetsize: usize, mask: *const CpuSet) -> i32;
    }

    pub fn apply_current_thread(max_cores: usize, total_cores: usize) {
        let limit = if max_cores == 0 {
            total_cores.max(1)
        } else {
            max_cores.min(total_cores.max(1)).max(1)
        };
        let mut set = CpuSet { bits: [0; 16] };
        let word_bits = usize::BITS as usize;
        let max_bits = set.bits.len() * word_bits;
        for cpu in 0..limit.min(max_bits) {
            set.bits[cpu / word_bits] |= 1usize << (cpu % word_bits);
        }
        unsafe {
            let _ = sched_setaffinity(0, std::mem::size_of::<CpuSet>(), &set);
        }
    }

    pub fn apply_process(max_cores: usize) -> Result<String, String> {
        let total = super::logical_cpu_cores() as usize;
        apply_current_thread(max_cores, total);
        Ok(if max_cores == 0 {
            format!("All {} Cores (Linux Affinity)", total)
        } else {
            format!("Pinned {} Core(s) (Linux Affinity)", max_cores.min(total))
        })
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux")))]
mod os_affinity {
    pub fn apply_process(max_cores: usize) -> Result<String, String> {
        let total = super::logical_cpu_cores() as usize;
        Ok(if max_cores == 0 {
            format!("All {} Cores (OS Managed)", total)
        } else {
            format!("Capped {} Core(s) (Thread Pool)", max_cores.min(total))
        })
    }

    pub fn apply_current_thread(_max_cores: usize, _total_cores: usize) {}
}

// ==================== CPAL HOST & AUDIO ENGINE CONTROLLER ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub name: String,
    pub max_channels: u16,
    pub default_sample_rate: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioHardwareInfo {
    pub drivers: Vec<String>,
    pub active_driver: String,
    pub devices: Vec<AudioDeviceInfo>,
    pub active_device: String,
    pub active_channels: u16,
    pub sample_rate: u32,
    pub buffer_size: u32,
    pub status: String,
    pub logical_cores: u32,
    pub dsp_threads_setting: u32,
    pub effective_dsp_threads: u32,
    pub app_max_cores: u32,
    pub idle_sleep: bool,
    pub affinity_status: String,
}

struct ActiveStreamHolder {
    _stream: Option<Stream>,
    driver: String,
    device: String,
    channels: u16,
    sample_rate: u32,
    buffer_size: u32,
    status: String,
    cpu_cfg: AudioCpuConfig,
    effective_dsp_threads: u32,
    affinity_status: String,
}

// SAFETY: Stream is created, stored, and dropped only behind the control-plane Mutex (never sent across audio threads).
unsafe impl Send for ActiveStreamHolder {}

/// What an audio callback renders: the engine and the tracks of the setlist, and all of it to REC.
struct AppRenderer {
    rt: EngineRenderer,
    channels: usize,
    telemetry: Arc<SharedTelemetry>,
    recorder: Arc<Recorder>,
    rec_tracks: Arc<AtomicBool>,
    rate: f32,
    commands: crossbeam_channel::Sender<AudioCommand>,
    /// Only the callback that is running takes it: never waited for
    tracks: Arc<Mutex<Mixer>>,
    /// What the soft limiters take away, for a recording to be mastered
    over: Vec<f32>,
    /// Original and master, listened to
    compare: Arc<Mutex<compare::Player>>,
}

impl AppRenderer {
    fn render(&mut self, out: &mut [f32]) {
        let n = self.channels.max(1);
        let mut tracks = self.tracks.try_lock().ok();
        let play = tracks.as_mut().is_some_and(|t| t.begin(out.len() / n, self.rate));
        if play && !self.telemetry.perf_playing.load(Ordering::Relaxed) {
            let _ = self.commands.try_send(AudioCommand::SeqTransport { play: true });
        }
        // the length is there already, unless a driver gives blocks longer than any other
        let over = if self.recorder.wants_over() {
            if self.over.len() < out.len() / n * 2 {
                self.over.resize(out.len() / n * 2, 0.0);
            }
            &mut self.over[..out.len() / n * 2]
        } else {
            &mut []
        };
        self.rt.render_over(out, over);
        let playing = self.telemetry.perf_playing.load(Ordering::Relaxed);
        let with_tracks = self.rec_tracks.load(Ordering::Relaxed);
        if let Some(t) = &mut tracks {
            t.duck(out, over, n, self.rate);
        }
        if !with_tracks {
            self.recorder.tap(out, over, n, playing);
        }
        if let Some(t) = &mut tracks {
            t.mix(out, over, n, self.rate);
        }
        if with_tracks {
            self.recorder.tap(out, over, n, playing);
        }
        // after REC, and after every limiter: it has to be heard as it is
        if let Ok(mut c) = self.compare.try_lock() {
            c.mix(out, n, self.rate);
        }
    }
}

/// The engine on an audio device (cpal), or on the DAW's clock through the Universal Bridge.
pub struct AudioEngine {
    core: EngineCore,
    stream_holder: Mutex<ActiveStreamHolder>,
    /// A DAW drives the engine through the Universal Bridge: no own audio stream.
    bridged: std::sync::atomic::AtomicBool,
    recorder: Arc<Recorder>,
    rec_tracks: Arc<AtomicBool>,
    tracks: Arc<Mutex<Mixer>>,
    remote: Remote,
    compare: Arc<Mutex<compare::Player>>,
    pub listening: compare::Remote,
    /// Sample rate of the open device, 0 = none
    out_rate: AtomicU32,
}

impl std::ops::Deref for AudioEngine {
    type Target = EngineCore;
    fn deref(&self) -> &EngineCore {
        &self.core
    }
}

impl AudioEngine {
    pub fn new(
        initial_channels: [ChannelRuntime; NUM_CHANNELS],
        initial_cpu_cfg: AudioCpuConfig,
    ) -> Self {
        let total_cores = logical_cpu_cores();
        let clamped_cpu = AudioCpuConfig {
            dsp_threads: initial_cpu_cfg.dsp_threads.min(total_cores.min(16)),
            app_max_cores: initial_cpu_cfg.app_max_cores.min(total_cores),
            idle_sleep: initial_cpu_cfg.idle_sleep,
        };
        let affinity_status = os_affinity::apply_process(clamped_cpu.app_max_cores as usize)
            .unwrap_or_else(|e| format!("Default ({})", e));
        let eff_threads = resolve_dsp_threads(
            clamped_cpu.dsp_threads,
            clamped_cpu.app_max_cores,
            total_cores,
        ) as u32;

        let (tracks, remote) = mixer();
        let (compare, listening) = compare::player();
        let engine = Self {
            core: EngineCore::new(initial_channels, clamped_cpu.idle_sleep),
            stream_holder: Mutex::new(ActiveStreamHolder {
                _stream: None,
                driver: default_driver_name(),
                device: "Default".to_string(),
                channels: 2,
                sample_rate: 48000,
                buffer_size: 256,
                status: "Initializing".to_string(),
                cpu_cfg: clamped_cpu,
                effective_dsp_threads: eff_threads,
                affinity_status,
            }),
            bridged: std::sync::atomic::AtomicBool::new(false),
            recorder: Arc::default(),
            rec_tracks: Arc::new(AtomicBool::new(true)),
            tracks: Arc::new(Mutex::new(tracks)),
            remote,
            compare: Arc::new(Mutex::new(compare)),
            listening,
            out_rate: AtomicU32::new(0),
        };

        let _ = engine.configure(None, None, 48000, 256);
        engine
    }

    /// Records the output in `dir`, at once or from PLAY; `whole`: as it is before the soft limiter.
    pub fn record(&self, dir: &std::path::Path, name: &str, with_play: bool, whole: bool) -> Result<(), String> {
        if self.is_bridged() {
            return Err("The DAW has the audio (Universal Bridge): record there".to_string());
        }
        let holder = self.stream_holder.lock().unwrap();
        if holder._stream.is_none() {
            return Err("No audio device is open".to_string());
        }
        self.recorder.start(dir, name, holder.sample_rate, with_play, whole)
    }

    pub fn recorder(&self) -> &Recorder {
        &self.recorder
    }

    /// The tracks of the setlist in the recordings too, or only what is played over them.
    pub fn set_rec_tracks(&self, on: bool) {
        self.rec_tracks.store(on, Ordering::Relaxed);
    }

    pub fn tracks(&self) -> Remote {
        self.remote.clone()
    }

    pub fn out_rate(&self) -> u32 {
        self.out_rate.load(Ordering::Acquire)
    }

    fn app_renderer(&self, cfg: RenderConfig) -> AppRenderer {
        AppRenderer {
            channels: cfg.channels,
            rate: cfg.sample_rate,
            commands: self.core.cmd_tx.clone(),
            tracks: Arc::clone(&self.tracks),
            rec_tracks: Arc::clone(&self.rec_tracks),
            rt: self.core.renderer(cfg),
            telemetry: Arc::clone(&self.telemetry),
            recorder: Arc::clone(&self.recorder),
            over: vec![0.0; 2 * 8192],
            compare: Arc::clone(&self.compare),
        }
    }

    pub fn available_drivers() -> Vec<String> {
        cpal::available_hosts()
            .into_iter()
            .map(host_id_name)
            .collect()
    }

    fn host_by_name(name: Option<&str>) -> (cpal::Host, String) {
        if let Some(target) = name {
            for hid in cpal::available_hosts() {
                if host_id_name(hid).eq_ignore_ascii_case(target) {
                    if let Ok(h) = cpal::host_from_id(hid) {
                        return (h, host_id_name(hid));
                    }
                }
            }
        }
        let h = cpal::default_host();
        let n = host_id_name(h.id());
        (h, n)
    }

    pub fn list_devices(driver_name: Option<&str>) -> Vec<AudioDeviceInfo> {
        let (host, _) = Self::host_by_name(driver_name);
        let Ok(devs) = host.output_devices() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for d in devs {
            let name = d.name().unwrap_or_else(|_| "Unknown Output".to_string());
            let mut max_ch = 2u16;
            let mut def_sr = 48000u32;
            if let Ok(cfg) = d.default_output_config() {
                max_ch = cfg.channels();
                def_sr = cfg.sample_rate().0;
            }
            if let Ok(ranges) = d.supported_output_configs() {
                for r in ranges {
                    if r.channels() > max_ch {
                        max_ch = r.channels();
                    }
                }
            }
            out.push(AudioDeviceInfo {
                name,
                max_channels: max_ch,
                default_sample_rate: def_sr,
            });
        }
        out
    }

    pub fn get_hardware_info(&self) -> AudioHardwareInfo {
        let holder = self.stream_holder.lock().unwrap();
        let drivers = Self::available_drivers();
        let devices = Self::list_devices(Some(&holder.driver));
        AudioHardwareInfo {
            drivers,
            active_driver: holder.driver.clone(),
            devices,
            active_device: holder.device.clone(),
            active_channels: holder.channels,
            sample_rate: holder.sample_rate,
            buffer_size: holder.buffer_size,
            status: holder.status.clone(),
            logical_cores: logical_cpu_cores(),
            dsp_threads_setting: holder.cpu_cfg.dsp_threads,
            effective_dsp_threads: holder.effective_dsp_threads,
            app_max_cores: holder.cpu_cfg.app_max_cores,
            idle_sleep: holder.cpu_cfg.idle_sleep,
            affinity_status: holder.affinity_status.clone(),
        }
    }

    /// Updates multi-core DSP worker threads, app CPU affinity cap, and idle auto-sleep.
    /// Rebuilds the worker pool cleanly when thread count or core limit changes.
    pub fn set_cpu_config(&self, cfg: AudioCpuConfig) -> Result<AudioHardwareInfo, String> {
        let total_cores = logical_cpu_cores();
        let clamped = AudioCpuConfig {
            dsp_threads: cfg.dsp_threads.min(total_cores.min(16)),
            app_max_cores: cfg.app_max_cores.min(total_cores),
            idle_sleep: cfg.idle_sleep,
        };
        let eff_threads =
            resolve_dsp_threads(clamped.dsp_threads, clamped.app_max_cores, total_cores) as u32;

        // Live glitch-free update for idle sleep flag
        self.telemetry
            .idle_sleep_enabled
            .store(clamped.idle_sleep, Ordering::Relaxed);

        let affinity_status = os_affinity::apply_process(clamped.app_max_cores as usize)
            .unwrap_or_else(|e| format!("Fallback ({})", e));

        let (need_restart, drv, dev, sr, buf) = {
            let mut holder = self.stream_holder.lock().unwrap();
            let restart = holder.effective_dsp_threads != eff_threads
                || holder.cpu_cfg.app_max_cores != clamped.app_max_cores;
            holder.cpu_cfg = clamped;
            holder.effective_dsp_threads = eff_threads;
            holder.affinity_status = affinity_status;
            (
                restart,
                holder.driver.clone(),
                holder.device.clone(),
                holder.sample_rate,
                holder.buffer_size,
            )
        };

        if need_restart {
            let dev_opt = if dev == "Default" { None } else { Some(dev) };
            self.configure(Some(drv), dev_opt, sr, buf)
        } else {
            Ok(self.get_hardware_info())
        }
    }

    /// Rebuilds the `cpal` multi-channel output stream while preserving all 16 channel programs & bus routing.
    pub fn configure(
        &self,
        driver_name: Option<String>,
        device_name: Option<String>,
        requested_sr: u32,
        requested_buf: u32,
    ) -> Result<AudioHardwareInfo, String> {
        if self.is_bridged() {
            // remembered and applied when the DAW lets go
            let mut holder = self.stream_holder.lock().unwrap();
            if let Some(d) = driver_name {
                holder.driver = d;
            }
            if let Some(d) = device_name {
                holder.device = d;
            }
            holder.sample_rate = requested_sr;
            holder.buffer_size = requested_buf;
            return Err("Audio is driven by the DAW (Universal Bridge): the device applies when the plugin is removed".to_string());
        }
        // Drop existing stream first so audio device & old DSP worker threads release cleanly
        let (eff_threads, app_max_cores) = {
            let mut holder = self.stream_holder.lock().unwrap();
            holder._stream = None;
            self.out_rate.store(0, Ordering::Release);
            (
                holder.effective_dsp_threads as usize,
                holder.cpu_cfg.app_max_cores as usize,
            )
        };

        let (host, actual_driver) = Self::host_by_name(driver_name.as_deref());
        let device = if let Some(ref want) = device_name {
            host.output_devices()
                .ok()
                .and_then(|mut it| it.find(|d| d.name().map(|n| n == *want).unwrap_or(false)))
                .or_else(|| host.default_output_device())
        } else {
            host.default_output_device()
        };

        let Some(device) = device else {
            let mut holder = self.stream_holder.lock().unwrap();
            holder.status = "No Audio Output Device Found".to_string();
            return Err("No audio output device available".to_string());
        };

        let actual_device = device.name().unwrap_or_else(|_| "Default Output".to_string());
        let default_cfg = device
            .default_output_config()
            .map_err(|e| format!("Failed to query output config: {}", e))?;

        // Choose maximum multi-out channels (up to 16 = 8 stereo buses!) supported by this device
        let mut chosen_channels = default_cfg.channels().clamp(1, 16);
        let mut chosen_sr = requested_sr.clamp(22050, 192000);
        let mut chosen_fmt = default_cfg.sample_format();

        if let Ok(ranges) = device.supported_output_configs() {
            let mut best_ch = 0u16;
            for r in ranges {
                let c = r.channels().min(16);
                let sr_ok =
                    chosen_sr >= r.min_sample_rate().0 && chosen_sr <= r.max_sample_rate().0;
                if c > best_ch && (sr_ok || best_ch == 0) {
                    best_ch = c;
                    chosen_fmt = r.sample_format();
                    if !sr_ok {
                        chosen_sr = r
                            .max_sample_rate()
                            .0
                            .min(default_cfg.sample_rate().0)
                            .max(r.min_sample_rate().0);
                    }
                }
            }
            if best_ch > 0 {
                chosen_channels = best_ch;
            }
        }

        let buf_size = if requested_buf >= 32 && requested_buf <= 4096 {
            BufferSize::Fixed(requested_buf)
        } else {
            BufferSize::Default
        };

        let stream_cfg = StreamConfig {
            channels: chosen_channels,
            sample_rate: SampleRate(chosen_sr),
            buffer_size: buf_size,
        };

        let render_cfg = |channels: u16, sample_rate: u32| RenderConfig {
            sample_rate: sample_rate as f32,
            channels: channels as usize,
            dsp_threads: eff_threads,
            thread_init: Some(core_limit_init(app_max_cores)),
        };
        self.recorder.device_rate(chosen_sr);
        let mut rt = self.app_renderer(render_cfg(chosen_channels, chosen_sr));

        // Pre-allocated scratch buffer for non-f32 device formats (zero allocations in audio callback!)
        let max_scratch = ((requested_buf as usize).max(4096)) * (chosen_channels as usize);
        let mut scratch_f32 = vec![0.0f32; max_scratch];

        let err_fn = |err| {
            eprintln!("[SY.CORE Z-16] Audio stream error: {}", err);
        };

        let build_res = match chosen_fmt {
            SampleFormat::F32 => device.build_output_stream(
                &stream_cfg,
                move |data: &mut [f32], _| {
                    rt.render(data);
                },
                err_fn,
                None,
            ),
            SampleFormat::I16 => device.build_output_stream(
                &stream_cfg,
                move |data: &mut [i16], _| {
                    let n = data.len().min(scratch_f32.len());
                    rt.render(&mut scratch_f32[..n]);
                    for i in 0..n {
                        data[i] = (scratch_f32[i].clamp(-1.0, 1.0) * 32767.0) as i16;
                    }
                    for s in &mut data[n..] {
                        *s = 0;
                    }
                },
                err_fn,
                None,
            ),
            SampleFormat::U16 => device.build_output_stream(
                &stream_cfg,
                move |data: &mut [u16], _| {
                    let n = data.len().min(scratch_f32.len());
                    rt.render(&mut scratch_f32[..n]);
                    for i in 0..n {
                        let norm = (scratch_f32[i].clamp(-1.0, 1.0) * 0.5) + 0.5;
                        data[i] = (norm * 65535.0) as u16;
                    }
                    for s in &mut data[n..] {
                        *s = 32768;
                    }
                },
                err_fn,
                None,
            ),
            SampleFormat::I32 => device.build_output_stream(
                &stream_cfg,
                move |data: &mut [i32], _| {
                    let n = data.len().min(scratch_f32.len());
                    rt.render(&mut scratch_f32[..n]);
                    for i in 0..n {
                        data[i] = (scratch_f32[i].clamp(-1.0, 1.0) * 2_147_483_000.0) as i32;
                    }
                    for s in &mut data[n..] {
                        *s = 0;
                    }
                },
                err_fn,
                None,
            ),
            _ => {
                // Retry with default F32 fallback if exotic sample format encountered
                let fallback_cfg = StreamConfig {
                    channels: default_cfg.channels().clamp(1, 16),
                    sample_rate: default_cfg.sample_rate(),
                    buffer_size: BufferSize::Default,
                };
                device.build_output_stream(
                    &fallback_cfg,
                    move |data: &mut [f32], _| {
                        rt.render(data);
                    },
                    err_fn,
                    None,
                )
            }
        };

        let stream = match build_res {
            Ok(s) => s,
            Err(e) => {
                // Graceful fallback to default buffer size if Fixed buffer size rejected by WASAPI/CoreAudio
                let mut retry_cfg = stream_cfg;
                retry_cfg.buffer_size = BufferSize::Default;
                let mut rt2 = self.app_renderer(render_cfg(chosen_channels, chosen_sr));
                device
                    .build_output_stream(
                        &retry_cfg,
                        move |data: &mut [f32], _| {
                            rt2.render(data);
                        },
                        |err| eprintln!("[SY.CORE Z-16] Audio fallback error: {}", err),
                        None,
                    )
                    .map_err(|e2| format!("Audio stream failed: {} / fallback: {}", e, e2))?
            }
        };

        stream
            .play()
            .map_err(|e| format!("Failed to start audio stream: {}", e))?;

        self.telemetry
            .active_hw_channels
            .store(chosen_channels, Ordering::Relaxed);

        {
            let mut holder = self.stream_holder.lock().unwrap();
            holder._stream = Some(stream);
            self.out_rate.store(chosen_sr, Ordering::Release);
            holder.driver = actual_driver;
            holder.device = actual_device;
            holder.channels = chosen_channels;
            holder.sample_rate = chosen_sr;
            holder.buffer_size = requested_buf;
            holder.status = format!(
                "Active ({} CH OUT @ {} Hz · {} DSP Thread{})",
                chosen_channels,
                chosen_sr,
                eff_threads,
                if eff_threads == 1 { "" } else { "s" }
            );
        }

        Ok(self.get_hardware_info())
    }

    pub fn is_bridged(&self) -> bool {
        self.bridged.load(Ordering::Acquire)
    }

    /// Universal Bridge attached: closes the own audio stream and hands out an engine rendered by
    /// the DAW's clock (`channels` interleaved outputs at `sample_rate`).
    pub fn bridge_attach(&self, sample_rate: u32, channels: usize, max_frames: usize) -> HostRenderer {
        let channels = channels.clamp(1, 16);
        self.bridged.store(true, Ordering::Release);
        self.telemetry.midi_in_muted.store(true, Ordering::Release);
        let (eff_threads, app_max_cores) = {
            let mut holder = self.stream_holder.lock().unwrap();
            holder._stream = None;
            self.out_rate.store(0, Ordering::Release);
            holder.status = format!("Universal Bridge · DAW ({} CH OUT @ {} Hz)", channels, sample_rate);
            (holder.effective_dsp_threads as usize, holder.cpu_cfg.app_max_cores as usize)
        };
        self.recorder.stop(); // the stream is closed: nothing more comes
        let cfg = RenderConfig {
            sample_rate: sample_rate as f32,
            channels,
            dsp_threads: eff_threads,
            thread_init: Some(core_limit_init(app_max_cores)),
        };
        self.telemetry.active_hw_channels.store(channels as u16, Ordering::Relaxed);
        HostRenderer::new(&self.core, cfg, max_frames)
    }

    /// The DAW let go: reopen the last (or last requested) audio device. Drop the
    /// [`HostRenderer`] first so only one engine reads the command queue.
    pub fn bridge_detach(&self) {
        self.bridged.store(false, Ordering::Release);
        self.telemetry.midi_in_muted.store(false, Ordering::Release);
        let (driver, device, sr, buf) = {
            let h = self.stream_holder.lock().unwrap();
            (h.driver.clone(), h.device.clone(), h.sample_rate, h.buffer_size)
        };
        if let Err(e) = self.configure(Some(driver), Some(device), sr, buf) {
            eprintln!("[SY.CORE Z-16] Could not reopen audio after bridge: {}", e);
            let _ = self.configure(None, None, sr, buf);
        }
    }
}

/// Keeps the engine's threads on the cores allowed to the app (see `os_affinity`).
fn core_limit_init(app_max_cores: usize) -> ThreadInit {
    let total_cores = logical_cpu_cores() as usize;
    Arc::new(move || os_affinity::apply_current_thread(app_max_cores, total_cores))
}

#[allow(unreachable_patterns)]
fn host_id_name(id: HostId) -> String {
    match id {
        #[cfg(target_os = "windows")]
        HostId::Wasapi => "WASAPI".to_string(),
        #[cfg(all(target_os = "windows", feature = "asio"))]
        HostId::Asio => "ASIO".to_string(),
        #[cfg(target_os = "macos")]
        HostId::CoreAudio => "CoreAudio".to_string(),
        #[cfg(target_os = "linux")]
        HostId::Alsa => "ALSA".to_string(),
        #[cfg(all(target_os = "linux", feature = "jack"))]
        HostId::Jack => "JACK".to_string(),
        other => format!("{:?}", other),
    }
}

fn default_driver_name() -> String {
    host_id_name(cpal::default_host().id())
}
