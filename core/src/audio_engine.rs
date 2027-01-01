use crate::performance::{PerfConfig, PerfPlay, PerfQuant, PerfRuntime, PERF_DRUMS};
use crate::keyboard_split::{KeyboardSplit, SplitActions, SplitRuntime, MAX_SPLITS, NO_CC};
use crate::drum_machine::{DmClock, DmOut, DrumPlay, DrumRuntime, FillState, DM_TRACKS};
use crate::modulation_matrix::{
    evaluate_mod_matrix, EnvParams, LfoParams, LfoState, ModInputs, ModMatrixSlot, ModTotals,
    NUM_MACROS,
};
use crate::voice_engine::{
    BlockRenderCtx, ChannelCtrl, ChannelMix, ChannelProgram, ChannelRuntime, InsertFxSlot,
    InsertFxType, PresetFxConfig, SampleBuffer, SynthConfig, VoicePool, VoiceShard,
    MAX_CHUNK_FRAMES, MAX_VOICES, NUM_CHANNELS, NUM_STEREO_BUSES,
};
use crate::zplane_filter::ZPlaneParams;
use crossbeam_channel::{bounded, Receiver, Sender};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use crate::takes::{self, Do, PlayTakes, What};
use crate::sequencer::{
    SeqDirection, SeqKeyMode, SeqPattern, SeqRuntime, SeqTrigger, SeqTriggerMode, SEQ_MAX_NOTES, SEQ_MAX_STEPS, SEQ_STEP_STOPPED,
};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU16, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

// ==================== DSP THREAD SCHEDULING ====================

#[cfg(target_os = "windows")]
mod os_thread {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThread() -> isize;
        fn SetThreadPriority(h_thread: isize, n_priority: i32) -> i32;
    }

    const THREAD_PRIORITY_TIME_CRITICAL: i32 = 15;

    /// DSP workers run at the audio thread's priority: a normal-priority worker can wake late
    /// (UI / WebView busy) and the audio callback waits for it, causing crackles.
    pub fn boost_current() {
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod os_thread {
    pub fn boost_current() {}
}

/// Called once at the start of each engine thread (audio thread and DSP workers), for the
/// standalone app's core limit. A plugin must not set one: the audio thread is the host's.
pub type ThreadInit = Arc<dyn Fn() + Send + Sync>;

/// How an [`EngineRenderer`] renders.
#[derive(Clone)]
pub struct RenderConfig {
    pub sample_rate: f32,
    /// Interleaved output channels, 1..=16
    pub channels: usize,
    /// Audio thread included; 1 = everything on the caller's thread
    pub dsp_threads: usize,
    pub thread_init: Option<ThreadInit>,
}

// ==================== SHARED LOCK-FREE TELEMETRY & MIDI MAP ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MidiLogEntry {
    pub seq: u64,
    pub channel: u8,
    pub msg_type: String,
    pub raw_hex: String,
    pub detail: String,
}

pub struct SharedTelemetry {
    pub cpu_tenths: AtomicU32,
    pub active_voices: AtomicU32,
    pub awake_channels: AtomicU8,
    pub idle_sleep_enabled: AtomicBool,
    /// Universal Bridge attached: the DAW is the only MIDI source, the hardware MIDI IN is ignored
    /// (a keyboard reaching both Z-16 and the DAW would play twice).
    pub midi_in_muted: AtomicBool,
    pub bpm_hundredths: AtomicU32,
    pub active_hw_channels: AtomicU16,
    pub ch_peaks: [AtomicU32; NUM_CHANNELS],
    /// Preset LIMITER gain reduction per channel, hundredths of a dB
    pub ch_gr: [AtomicU32; NUM_CHANNELS],
    /// Compressor gain reduction of insert FX 1, insert FX 2 and the preset per channel, hundredths of a dB
    pub ch_comp_gr: [[AtomicU32; 3]; NUM_CHANNELS],
    pub ch_activity: [AtomicU32; NUM_CHANNELS],
    pub ch_preset_idx: [AtomicU32; NUM_CHANNELS],
    pub pc_revision: AtomicU64,
    pub bus_peaks_l: [AtomicU32; NUM_STEREO_BUSES],
    pub bus_peaks_r: [AtomicU32; NUM_STEREO_BUSES],
    pub macro_values: [AtomicU32; NUM_MACROS],
    /// The same for each part: a controller, or an encoder of the PERFORMANCE, may move those of one part.
    /// Read them with `part_macro`
    pub part_macros: [[AtomicU32; NUM_MACROS]; NUM_CHANNELS],
    /// Grows when one of them moves
    pub macro_rev: AtomicU32,
    pub macro_activity: [AtomicU32; NUM_MACROS],
    pub macro_ccs: [AtomicU8; NUM_MACROS],
    pub learn_armed_macro: AtomicI32,
    /// Sequencer: step playing per channel (SEQ_STEP_STOPPED when stopped)
    pub seq_step: [AtomicU8; NUM_CHANNELS],
    /// Sequencer: MIDI trigger per channel (SeqTrigger::encode), read by the MIDI thread
    pub seq_trigger: [AtomicU16; NUM_CHANNELS],
    /// Sequencer MIDI Learn: channel armed, or -1
    pub seq_learn_armed: AtomicI32,
    /// SEQ ARM switched by MIDI CC: change counter (high 16 bits), armed parts (low 16 bits)
    pub seq_arm: AtomicU32,
    /// Step recording: 0 = off, else part + 1 | MIDI channel << 8 (16 = any). The notes of that
    /// channel sound on the part and go to the page, which writes them in the steps
    pub seq_rec: AtomicU32,
    /// What was played: (note, velocity), velocity 0 = released
    /// Or `midi_parser::SEQ_REC_STEP` in place of the note
    pub seq_rec_notes: (Sender<(u8, u8)>, Receiver<(u8, u8)>),
    /// The rack as a keyboard plays it
    pub rack: crate::rack_control::RackState,
    /// SEQ DENSITY (global, live), 0..=1000 = 0..100 %
    pub seq_density: AtomicU32,
    /// MIDI CC controlling SEQ DENSITY (255 = none) and its MIDI Learn
    pub seq_density_cc: AtomicU8,
    pub seq_density_learn: AtomicBool,
    /// SEQ CLOCK: 0 = AUTO (follow MIDI clock when it arrives), 1 = INTERNAL
    pub seq_clock_mode: AtomicU8,
    /// External MIDI clock is driving the sequencers now
    pub ext_clock_active: AtomicBool,
    /// Live MIDI Monitor on/off (off at every launch): when off the MIDI callback
    /// skips formatting and queueing log entries.
    pub midi_monitor_on: AtomicBool,
    /// MIDI IN routing: per MIDI channel, the mask of parts that listen to it (layers)
    pub midi_in_parts: [AtomicU16; NUM_CHANNELS],
    /// KEYBOARD SPLIT, read by the MIDI thread: keyboard MIDI channel 1..16 (0 = split off),
    /// parts of all splits (for the keyboard's non-note messages), LATCH CCs (255 = none)
    pub split_in_ch: AtomicU8,
    pub split_union: AtomicU16,
    pub split_ccs: [AtomicU8; MAX_SPLITS],
    /// KEYBOARD SPLIT LATCH MIDI Learn: split armed, or -1
    pub split_learn_armed: AtomicI32,
    /// KEYBOARD SPLIT LATCH state, written by the engine
    pub split_latch_on: [AtomicBool; MAX_SPLITS],
    /// DRUM MACHINE state, written by the engine: playing, bar step (0..15), playing pattern,
    /// pending pattern (255 = none), fill (0 off, 1 armed, 2 playing), ending armed, chain slot,
    /// bars since start, each track's step (polymetry)
    pub dm_playing: AtomicBool,
    /// PERFORMANCE: pads on, pads about to change (bit masks), transport and 16ths since its start
    pub perf_on: AtomicU32,
    pub perf_pending: AtomicU32,
    pub perf_playing: AtomicBool,
    /// STOP was pressed: it waits for the end of the bar, or fades out
    pub perf_stopping: AtomicBool,
    pub perf_pos: AtomicU32,
    /// Parts whose new sequence waits for the change; drum pattern that waits (255 = none)
    pub perf_seq_pending: AtomicU32,
    pub perf_drum_next: AtomicU8,
    /// Per part (16 = drums): slot that plays, or is about to play, a single time; 255 = none
    pub perf_once: [AtomicU8; NUM_CHANNELS + 1],
    /// Changed from MIDI or by a press: the settings, a part's sequence, EDIT pressed
    pub perf_rev: AtomicU32,
    pub perf_seq_rev: AtomicU32,
    pub perf_edit: AtomicU32,
    /// Performances loaded from a controller: the page reads everything again
    pub perf_loads: AtomicU32,
    /// REC pressed on a controller: the page does it, with its settings
    pub perf_rec: AtomicU32,
    /// Presets forward less presets back asked by a controller for the selected part: the page, that has
    /// the list, loads them
    pub perf_preset: std::sync::atomic::AtomicI32,
    /// The same for the performances, from a keyboard without a display of ours: the page shows the choice
    pub perf_browse: std::sync::atomic::AtomicI32,
    /// SHIFT of the page; a sequence pad pressed with it: presses counted * 8 + pad (0..=7)
    pub perf_shift: AtomicBool,
    /// SOLO of the PERFORMANCE page: not saved, and the mixer's own is not touched
    pub perf_solo: AtomicBool,
    /// What it lets through: a bit for the part, `PERF_DRUMS` for those of the drums; 0 = everything
    perf_solo_parts: AtomicU32,
    /// Those of them played from the keyboard: with SOLO they answer to it also with their pad off
    perf_solo_played: AtomicU32,
    /// STORE pressed: the next stage pressed is written
    pub perf_store: AtomicBool,
    /// Stage that comes at the next change (255 = none)
    pub perf_stage_next: AtomicU8,
    /// The stage recalled or stored last (255 = none): the pads may have been changed since
    pub perf_stage: AtomicU8,
    /// REC TAKE (`takes::REC_*`); the takes were changed
    pub take_state: AtomicU8,
    /// Where the take is, in its ticks; `u32::MAX` = none plays
    pub take_pos: AtomicU32,
    /// A take goes on or off at the next change
    pub take_waits: AtomicBool,
    /// Parts (a bit each) whose sound was changed since their preset pad put it on: the pad would bring back the old one
    pub pads_unsaved: AtomicU32,
    pub(crate) pad_watch: AtomicU32,
    pub takes_rev: AtomicU32,
    pub perf_gen: AtomicU32,
    /// Learned controllers of the PERFORMANCE encoders and sliders: value + 1 still to apply (0 = none)
    pub perf_ctl: [AtomicU8; crate::perf_controls::CTL_COUNT as usize],
    pub perf_ctl_rev: AtomicU32,
    /// DENSITY of the drums in the PERFORMANCE, 0..=1000
    pub perf_drum_density: AtomicU32,
    /// A MIDI input was opened, closed, plugged or unplugged
    pub midi_rev: AtomicU32,
    pub dm_step: AtomicU8,
    pub dm_pattern: AtomicU8,
    pub dm_pending: AtomicU8,
    pub dm_fill: AtomicU8,
    pub dm_stop_pending: AtomicBool,
    pub dm_chain_pos: AtomicU8,
    pub dm_bars: AtomicU32,
    pub dm_track_step: [AtomicU8; DM_TRACKS],
    /// DRUM MACHINE MIDI Learn, read by the MIDI thread: the learned controls (`dm_learn_any`
    /// = not empty), the action armed (-1 = none), FILL mode NOW and SYNC RETRIG
    pub dm_learn: Mutex<Vec<crate::drum_machine::DmLearn>>,
    pub dm_learn_any: AtomicBool,
    pub dm_learn_armed: AtomicI32,
    pub dm_fill_now: AtomicBool,
    pub dm_sync_retrig: AtomicBool,
    pub midi_seq: AtomicU64,
    pub midi_log: Mutex<VecDeque<MidiLogEntry>>,
}

impl SharedTelemetry {
    pub fn part_macro(&self, part: usize, index: usize) -> f32 {
        self.part_macros[part][index].load(Ordering::Relaxed) as f32 / 10000.0
    }

    pub fn macros_of(&self, part: usize) -> [f32; NUM_MACROS] {
        std::array::from_fn(|i| self.part_macro(part, i))
    }

    pub(crate) fn set_part_macro(&self, part: usize, index: usize, v: f32) {
        self.part_macros[part][index].store((v.clamp(0.0, 1.0) * 10000.0).round() as u32, Ordering::Relaxed);
        self.macro_rev.fetch_add(1, Ordering::Relaxed);
    }

    pub fn new(idle_sleep: bool) -> Self {
        Self {
            cpu_tenths: AtomicU32::new(0),
            active_voices: AtomicU32::new(0),
            awake_channels: AtomicU8::new(0),
            idle_sleep_enabled: AtomicBool::new(idle_sleep),
            midi_in_muted: AtomicBool::new(false),
            bpm_hundredths: AtomicU32::new(12000),
            active_hw_channels: AtomicU16::new(2),
            ch_peaks: std::array::from_fn(|_| AtomicU32::new(0)),
            ch_gr: std::array::from_fn(|_| AtomicU32::new(0)),
            ch_comp_gr: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU32::new(0))),
            ch_activity: std::array::from_fn(|_| AtomicU32::new(0)),
            ch_preset_idx: std::array::from_fn(|i| AtomicU32::new(i as u32)),
            pc_revision: AtomicU64::new(0),
            bus_peaks_l: std::array::from_fn(|_| AtomicU32::new(0)),
            bus_peaks_r: std::array::from_fn(|_| AtomicU32::new(0)),
            macro_values: std::array::from_fn(|_| AtomicU32::new(0)),
            part_macros: std::array::from_fn(|_| std::array::from_fn(|_| AtomicU32::new(0))),
            macro_rev: AtomicU32::new(0),
            macro_activity: std::array::from_fn(|_| AtomicU32::new(0)),
            macro_ccs: std::array::from_fn(|i| AtomicU8::new(20 + (i as u8))),
            learn_armed_macro: AtomicI32::new(-1),
            seq_rec: AtomicU32::new(0),
            seq_rec_notes: crossbeam_channel::bounded(64),
            rack: Default::default(),
            midi_monitor_on: AtomicBool::new(false),
            midi_in_parts: std::array::from_fn(|i| AtomicU16::new(1 << i)),
            split_in_ch: AtomicU8::new(0),
            split_union: AtomicU16::new(0),
            split_ccs: std::array::from_fn(|_| AtomicU8::new(NO_CC)),
            split_learn_armed: AtomicI32::new(-1),
            split_latch_on: std::array::from_fn(|_| AtomicBool::new(false)),
            dm_playing: AtomicBool::new(false),
            perf_on: AtomicU32::new(0),
            perf_pending: AtomicU32::new(0),
            perf_playing: AtomicBool::new(false),
            perf_stopping: AtomicBool::new(false),
            perf_pos: AtomicU32::new(0),
            perf_seq_pending: AtomicU32::new(0),
            perf_drum_next: AtomicU8::new(255),
            perf_once: std::array::from_fn(|_| AtomicU8::new(255)),
            perf_rev: AtomicU32::new(0),
            perf_seq_rev: AtomicU32::new(0),
            perf_edit: AtomicU32::new(0),
            perf_loads: AtomicU32::new(0),
            perf_rec: AtomicU32::new(0),
            perf_preset: Default::default(),
            perf_browse: Default::default(),
            perf_shift: AtomicBool::new(false),
            perf_solo: AtomicBool::new(false),
            perf_solo_parts: AtomicU32::new(0),
            perf_solo_played: AtomicU32::new(0),
            perf_store: AtomicBool::new(false),
            perf_stage_next: AtomicU8::new(255),
            perf_stage: AtomicU8::new(255),
            take_state: AtomicU8::new(0),
            take_waits: AtomicBool::new(false),
            take_pos: AtomicU32::new(u32::MAX),
            pads_unsaved: AtomicU32::new(0),
            pad_watch: AtomicU32::new(0),
            takes_rev: AtomicU32::new(0),
            perf_gen: AtomicU32::new(0),
            perf_ctl: std::array::from_fn(|_| AtomicU8::new(0)),
            perf_ctl_rev: AtomicU32::new(0),
            perf_drum_density: AtomicU32::new(1000),
            midi_rev: AtomicU32::new(0),
            dm_step: AtomicU8::new(0),
            dm_pattern: AtomicU8::new(0),
            dm_pending: AtomicU8::new(255),
            dm_fill: AtomicU8::new(0),
            dm_stop_pending: AtomicBool::new(false),
            dm_chain_pos: AtomicU8::new(0),
            dm_bars: AtomicU32::new(0),
            dm_track_step: std::array::from_fn(|_| AtomicU8::new(0)),
            dm_learn: Mutex::new(Vec::new()),
            dm_learn_any: AtomicBool::new(false),
            dm_learn_armed: AtomicI32::new(-1),
            dm_fill_now: AtomicBool::new(false),
            dm_sync_retrig: AtomicBool::new(true),
            seq_step: std::array::from_fn(|_| AtomicU8::new(SEQ_STEP_STOPPED)),
            seq_trigger: std::array::from_fn(|_| AtomicU16::new(crate::sequencer::SEQ_TRIGGER_NONE)),
            seq_learn_armed: AtomicI32::new(-1),
            seq_arm: AtomicU32::new(0),
            seq_density: AtomicU32::new(1000),
            seq_density_cc: AtomicU8::new(255),
            seq_density_learn: AtomicBool::new(false),
            seq_clock_mode: AtomicU8::new(0),
            ext_clock_active: AtomicBool::new(false),
            midi_seq: AtomicU64::new(0),
            midi_log: Mutex::new(VecDeque::with_capacity(64)),
        }
    }

    /// Rebuilds the MIDI IN -> parts masks from each part's MIDI IN channel.
    pub fn set_midi_in_routing(&self, midi_in: &[u8; NUM_CHANNELS]) {
        let mut masks = [0u16; NUM_CHANNELS];
        for (part, &src) in midi_in.iter().enumerate() {
            masks[(src as usize).min(NUM_CHANNELS - 1)] |= 1 << part;
        }
        for (c, m) in masks.iter().enumerate() {
            self.midi_in_parts[c].store(*m, Ordering::Relaxed);
        }
    }

    /// Step recording on `part` from a MIDI channel (0..=15, 16 = any); `None` stops it.
    pub fn set_seq_record(&self, part: Option<usize>, midi_channel: u8) {
        let v = part.filter(|&p| p < NUM_CHANNELS).map_or(0, |p| p as u32 + 1 | (midi_channel.min(16) as u32) << 8);
        self.seq_rec_notes.1.try_iter().for_each(drop);
        self.seq_rec.store(v, Ordering::Relaxed);
    }

    pub fn push_midi_log(&self, channel: u8, msg_type: &str, raw_hex: String, detail: String) {
        let seq = self.midi_seq.fetch_add(1, Ordering::Relaxed) + 1;
        if let Ok(mut q) = self.midi_log.lock() {
            if q.len() >= 128 {
                q.pop_front();
            }
            q.push_back(MidiLogEntry {
                seq,
                channel,
                msg_type: msg_type.to_string(),
                raw_hex,
                detail,
            });
        }
    }

    pub fn snapshot(&self) -> TelemetryFrame {
        let mut channel_peaks = [0.0f32; NUM_CHANNELS];
        let mut channel_activity = [0.0f32; NUM_CHANNELS];
        let mut channel_preset_indices = [0u32; NUM_CHANNELS];
        for i in 0..NUM_CHANNELS {
            channel_peaks[i] = (self.ch_peaks[i].load(Ordering::Relaxed) as f32) / 10000.0;
            let act = self.ch_activity[i].load(Ordering::Relaxed);
            channel_activity[i] = (act as f32) / 10000.0;
            if act > 0 {
                self.ch_activity[i].store(act.saturating_sub(1400), Ordering::Relaxed);
            }
            channel_preset_indices[i] = self.ch_preset_idx[i].load(Ordering::Relaxed);
        }
        let mut bus_peaks_l = [0.0f32; NUM_STEREO_BUSES];
        let mut bus_peaks_r = [0.0f32; NUM_STEREO_BUSES];
        for b in 0..NUM_STEREO_BUSES {
            bus_peaks_l[b] = (self.bus_peaks_l[b].load(Ordering::Relaxed) as f32) / 10000.0;
            bus_peaks_r[b] = (self.bus_peaks_r[b].load(Ordering::Relaxed) as f32) / 10000.0;
        }
        let mut macro_values = [0.0f32; NUM_MACROS];
        let mut macro_activity = [0.0f32; NUM_MACROS];
        let mut macro_ccs = [0u8; NUM_MACROS];
        for m in 0..NUM_MACROS {
            macro_values[m] = (self.macro_values[m].load(Ordering::Relaxed) as f32) / 10000.0;
            let ma = self.macro_activity[m].load(Ordering::Relaxed);
            macro_activity[m] = (ma as f32) / 10000.0;
            if ma > 0 {
                self.macro_activity[m].store(ma.saturating_sub(1500), Ordering::Relaxed);
            }
            macro_ccs[m] = self.macro_ccs[m].load(Ordering::Relaxed);
        }
        let midi_events = if let Ok(mut q) = self.midi_log.lock() {
            q.drain(..).collect()
        } else {
            Vec::new()
        };
        let armed = self.learn_armed_macro.load(Ordering::Relaxed);
        TelemetryFrame {
            cpu_percent: (self.cpu_tenths.load(Ordering::Relaxed) as f32) / 10.0,
            active_voices: self.active_voices.load(Ordering::Relaxed),
            max_voices: MAX_VOICES as u32,
            seq_rec_notes: self.seq_rec_notes.1.try_iter().collect(),
            rack_asks: self.rack.asks.1.try_iter().collect(),
            rack_rev: self.rack.rev.load(Ordering::Relaxed),
            awake_channels: self.awake_channels.load(Ordering::Relaxed),
            bpm: (self.bpm_hundredths.load(Ordering::Relaxed) as f32) / 100.0,
            active_channels: self.active_hw_channels.load(Ordering::Relaxed),
            channel_peaks,
            channel_gr_db: std::array::from_fn(|i| self.ch_gr[i].load(Ordering::Relaxed) as f32 / 100.0),
            midi_rev: self.midi_rev.load(Ordering::Relaxed),
            perf: PerfTelemetry {
                on: self.perf_on.load(Ordering::Relaxed),
                pending: self.perf_pending.load(Ordering::Relaxed),
                playing: self.perf_playing.load(Ordering::Relaxed),
                stopping: self.perf_stopping.load(Ordering::Relaxed),
                pos: self.perf_pos.load(Ordering::Relaxed),
                seq_pending: self.perf_seq_pending.load(Ordering::Relaxed),
                drum_next: self.perf_drum_next.load(Ordering::Relaxed),
                once: std::array::from_fn(|i| self.perf_once[i].load(Ordering::Relaxed)),
                rev: self.perf_rev.load(Ordering::Relaxed),
                seq_rev: self.perf_seq_rev.load(Ordering::Relaxed),
                edit: self.perf_edit.load(Ordering::Relaxed),
                loads: self.perf_loads.load(Ordering::Relaxed),
                rec: self.perf_rec.load(Ordering::Relaxed),
                preset: self.perf_preset.load(Ordering::Relaxed),
                browse: self.perf_browse.load(Ordering::Relaxed),
                ctl_rev: self.perf_ctl_rev.load(Ordering::Relaxed),
                macro_rev: self.macro_rev.load(Ordering::Relaxed),
                shift: self.perf_shift.load(Ordering::Relaxed),
                solo: self.perf_solo.load(Ordering::Relaxed),
                store: self.perf_store.load(Ordering::Relaxed),
                stage_next: self.perf_stage_next.load(Ordering::Relaxed),
                stage: self.perf_stage.load(Ordering::Relaxed),
                take: self.take_state.load(Ordering::Relaxed),
                take_pos: self.take_pos.load(Ordering::Relaxed),
                take_waits: self.take_waits.load(Ordering::Relaxed),
                unsaved: self.pads_unsaved.load(Ordering::Relaxed),
                takes_rev: self.takes_rev.load(Ordering::Relaxed),
                gen: self.perf_gen.load(Ordering::Relaxed),
            },
            comp_gr_db: std::array::from_fn(|i| std::array::from_fn(|k| self.ch_comp_gr[i][k].load(Ordering::Relaxed) as f32 / 100.0)),
            channel_activity,
            channel_preset_indices,
            pc_revision: self.pc_revision.load(Ordering::Relaxed),
            bus_peaks_l,
            bus_peaks_r,
            macro_values,
            macro_activity,
            macro_ccs,
            learn_armed_macro: if (0..NUM_MACROS as i32).contains(&armed) {
                Some(armed as u8)
            } else {
                None
            },
            midi_events,
            seq_steps: std::array::from_fn(|c| self.seq_step[c].load(Ordering::Relaxed)),
            seq_triggers: std::array::from_fn(|c| self.seq_trigger[c].load(Ordering::Relaxed)),
            seq_density: self.seq_density.load(Ordering::Relaxed) as f32 / 1000.0,
            seq_density_cc: match self.seq_density_cc.load(Ordering::Relaxed) {
                255 => None,
                c => Some(c),
            },
            seq_density_learn: self.seq_density_learn.load(Ordering::Relaxed),
            seq_clock_mode: self.seq_clock_mode.load(Ordering::Relaxed),
            ext_clock_active: self.ext_clock_active.load(Ordering::Relaxed),
            seq_arm: self.seq_arm.load(Ordering::Relaxed),
            seq_learn_armed: {
                let a = self.seq_learn_armed.load(Ordering::Relaxed);
                if (0..NUM_CHANNELS as i32).contains(&a) {
                    Some(a as u8)
                } else {
                    None
                }
            },
            split_latch_on: std::array::from_fn(|i| self.split_latch_on[i].load(Ordering::Relaxed)),
            split_ccs: std::array::from_fn(|i| match self.split_ccs[i].load(Ordering::Relaxed) {
                NO_CC => None,
                c => Some(c),
            }),
            split_learn_armed: {
                let a = self.split_learn_armed.load(Ordering::Relaxed);
                (0..MAX_SPLITS as i32).contains(&a).then_some(a as u8)
            },
            dm: DrumTelemetry {
                playing: self.dm_playing.load(Ordering::Relaxed),
                step: self.dm_step.load(Ordering::Relaxed),
                pattern: self.dm_pattern.load(Ordering::Relaxed),
                pending: match self.dm_pending.load(Ordering::Relaxed) {
                    255 => None,
                    p => Some(p),
                },
                fill: self.dm_fill.load(Ordering::Relaxed),
                stop_pending: self.dm_stop_pending.load(Ordering::Relaxed),
                chain_pos: self.dm_chain_pos.load(Ordering::Relaxed),
                bars: self.dm_bars.load(Ordering::Relaxed),
                track_step: std::array::from_fn(|t| self.dm_track_step[t].load(Ordering::Relaxed)),
                learn_armed: {
                    let a = self.dm_learn_armed.load(Ordering::Relaxed);
                    (a >= 0).then_some(a as u8)
                },
            },
        }
    }
}

/// PERFORMANCE state for the UI (see `SharedTelemetry::perf_on`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PerfTelemetry {
    pub loads: u32,
    pub rec: u32,
    pub preset: i32,
    pub browse: i32,
    pub take: u8,
    pub take_pos: u32,
    pub take_waits: bool,
    pub unsaved: u32,
    pub takes_rev: u32,
    pub on: u32,
    pub pending: u32,
    pub playing: bool,
    pub stopping: bool,
    pub pos: u32,
    pub seq_pending: u32,
    pub drum_next: u8,
    pub once: [u8; NUM_CHANNELS + 1],
    pub rev: u32,
    pub seq_rev: u32,
    pub edit: u32,
    pub ctl_rev: u32,
    pub macro_rev: u32,
    pub shift: bool,
    pub solo: bool,
    pub store: bool,
    pub stage_next: u8,
    pub stage: u8,
    pub gen: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryFrame {
    pub cpu_percent: f32,
    pub active_voices: u32,
    pub max_voices: u32,
    pub awake_channels: u8,
    pub bpm: f32,
    pub active_channels: u16,
    pub channel_peaks: [f32; NUM_CHANNELS],
    /// Preset LIMITER gain reduction, dB (>= 0)
    pub channel_gr_db: [f32; NUM_CHANNELS],
    /// Compressor gain reduction of insert FX 1, insert FX 2 and the preset, dB (>= 0)
    pub comp_gr_db: [[f32; 3]; NUM_CHANNELS],
    pub perf: PerfTelemetry,
    pub midi_rev: u32,
    pub channel_activity: [f32; NUM_CHANNELS],
    pub channel_preset_indices: [u32; NUM_CHANNELS],
    pub pc_revision: u64,
    pub bus_peaks_l: [f32; NUM_STEREO_BUSES],
    pub bus_peaks_r: [f32; NUM_STEREO_BUSES],
    pub macro_values: [f32; NUM_MACROS],
    pub macro_activity: [f32; NUM_MACROS],
    pub macro_ccs: [u8; NUM_MACROS],
    pub learn_armed_macro: Option<u8>,
    pub midi_events: Vec<MidiLogEntry>,
    pub seq_steps: [u8; NUM_CHANNELS],
    pub seq_triggers: [u16; NUM_CHANNELS],
    pub seq_learn_armed: Option<u8>,
    /// SEQ ARM switched by MIDI CC: change counter << 16 | armed parts
    pub seq_arm: u32,
    /// KEYBOARD SPLIT: LATCH on per split, learned LATCH CCs, split armed for LATCH learn
    pub split_latch_on: [bool; MAX_SPLITS],
    pub split_ccs: [Option<u8>; MAX_SPLITS],
    pub split_learn_armed: Option<u8>,
    pub dm: DrumTelemetry,
    pub seq_rec_notes: Vec<(u8, u8)>,
    pub rack_asks: Vec<crate::rack_control::Ask>,
    pub rack_rev: u32,
    pub seq_density: f32,
    pub seq_density_cc: Option<u8>,
    pub seq_density_learn: bool,
    pub seq_clock_mode: u8,
    pub ext_clock_active: bool,
}

// ==================== MULTI-BUS & AUX FX CONFIG ====================

fn default_master_gain() -> f32 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BusMatrixConfig {
    #[serde(default = "default_master_gain")]
    pub master_gain: f32,
    pub bus_gains: [f32; NUM_STEREO_BUSES],
    pub bus_mutes: [bool; NUM_STEREO_BUSES],
    /// When true, buses exceeding physical device channel count downmix safely into MAIN 1/2.
    pub downmix_to_main: bool,
    // Settings are named by effect (Master FX 1 = Reverb, Master FX 2 = Chorus / Delay); the
    // aliases read setups saved when the Chorus / Delay was "Aux A" and the Reverb "Aux B".
    /// Master FX 2 (Stereo Chorus + Ping-Pong Delay) return stereo bus index (0..7)
    #[serde(alias = "aux_a_return_bus")]
    pub dly_return_bus: usize,
    #[serde(alias = "aux_a_level")]
    pub dly_level: f32,
    #[serde(alias = "aux_a_time_ms")]
    pub dly_time_ms: f32,
    #[serde(alias = "aux_a_feedback")]
    pub dly_feedback: f32,
    #[serde(alias = "aux_a_chorus_depth")]
    pub dly_chorus_depth: f32,
    /// Master FX 1 (Algorithmic Stereo Reverb) return stereo bus index (0..7)
    #[serde(alias = "aux_b_return_bus")]
    pub rev_return_bus: usize,
    #[serde(alias = "aux_b_level")]
    pub rev_level: f32,
    #[serde(alias = "aux_b_size")]
    pub rev_size: f32,
    #[serde(alias = "aux_b_damp")]
    pub rev_damp: f32,
}

impl Default for BusMatrixConfig {
    fn default() -> Self {
        Self {
            master_gain: 1.0,
            bus_gains: [0.92; NUM_STEREO_BUSES],
            bus_mutes: [false; NUM_STEREO_BUSES],
            downmix_to_main: true,
            dly_return_bus: 0,
            dly_level: 0.72,
            dly_time_ms: 340.0,
            dly_feedback: 0.36,
            dly_chorus_depth: 0.32,
            rev_return_bus: 0,
            rev_level: 0.78,
            rev_size: 0.74,
            rev_damp: 0.36,
        }
    }
}

// ==================== LOCK-FREE AUDIO COMMANDS ====================

/// `SetMacroValue::channels` mask that reaches every part.
pub const ALL_PARTS: u16 = 0xFFFF;

#[derive(Debug)]
pub enum AudioCommand {
    NoteOn { channel: usize, note: u8, velocity: u8 },
    NoteOff { channel: usize, note: u8 },
    PitchBend { channel: usize, value: f32 },
    ModWheel { channel: usize, value: f32 },
    /// MIDI CC 5 Portamento Time, 0..1
    PortamentoTime { channel: usize, value: f32 },
    /// MIDI CC 7 Channel Volume, 0..1
    ChannelVolume { channel: usize, value: f32 },
    /// MIDI CC 65 Portamento On/Off
    PortamentoSwitch { channel: usize, on: bool },
    Aftertouch { channel: usize, value: f32 },
    Sustain { channel: usize, held: bool },
    AllNotesOff { channel: usize },
    Panic,
    SetBpm(f32),
    /// `channels`: bit mask of the parts (0..15) that take the value; `ALL_PARTS` for every part.
    SetMacroValue { index: usize, value: f32, channels: u16 },
    /// Of one part, from its own encoder: the general one stays where it is
    SetPartMacro { part: usize, index: usize, value: f32 },
    SetChannelProgram { channel: usize, program: Arc<ChannelProgram> },
    SetChannelMix { channel: usize, mix: ChannelMix },
    SetChannelFilter { channel: usize, filter: ZPlaneParams },
    SetChannelSynth { channel: usize, synth: SynthConfig },
    SetChannelEnv { channel: usize, env_idx: u8, env: EnvParams },
    SetChannelLfo { channel: usize, lfo_idx: u8, lfo: LfoParams },
    SetChannelModSlot { channel: usize, slot_idx: usize, slot: ModMatrixSlot },
    SetChannelFx { channel: usize, fx: PresetFxConfig },
    SetBusConfig(BusMatrixConfig),
    /// Start (true) / stop (false) a channel's sequencer.
    SeqPlay { channel: usize, play: bool },
    /// Start a stopped sequencer / stop a playing one (MIDI trigger).
    SeqToggle { channel: usize },
    /// Arms / disarms the SEQ of the parts in the mask (learned MIDI CC).
    SeqArmToggle { channels: u16 },
    /// A note played straight on the channel, never taken by its sequencer (step audition).
    AuditionOn { channel: usize, note: u8, velocity: u8 },
    AuditionOff { channel: usize, note: u8 },
    /// One MIDI clock pulse (0xF8, 24 per quarter note).
    ClockTick,
    /// MIDI Start (0xFA): the clock count starts again from the downbeat.
    ClockReset,
    /// MIDI transport Start / Continue (true) or Stop (false): sequencers in Transport mode.
    SeqTransport { play: bool },
    /// PLAY of the performance, its sequences and drums rising from silence in `fade` seconds.
    PerfStart { fade: f32 },
    /// STOP of the performance: after a fade of so many seconds, or (`None`) at the end of
    /// the bar, the current one being the first of `bars`.
    PerfStop { fade: Option<f32>, bars: u8 },
    /// KEYBOARD SPLIT configuration (releases the notes latched under the previous one).
    SetKeyboardSplit(KeyboardSplit),
    /// A note of the keyboard's MIDI channel while the split is on.
    SplitNoteOn { note: u8, velocity: u8 },
    SplitNoteOff { note: u8 },
    /// A split's LATCH on / off; `None` = toggle (MIDI CC).
    SplitLatch { split: usize, on: Option<bool> },
    /// DRUM MACHINE: patterns, tracks and settings (the old box goes to the GC thread).
    SetDrumPlay(Box<DrumPlay>),
    /// Play (from the `selected` pattern; while an ending is armed: calls it off) / stop now.
    DrumTransport { play: bool, selected: u8 },
    /// Toggle play / stop (MIDI Learn).
    DrumToggle,
    /// STOP@END: stop at the next bar, optionally with a fill (NOW: rest of this bar / BAR).
    DrumStopAtEnd { with_fill: bool, now: bool },
    /// FILL: NOW (to the end of this bar) or BAR (armed for the next; again: cancel).
    DrumFill { now: bool },
    /// Pattern tab: at the next bar when `quantized` and playing.
    DrumSelect { pattern: u8, quantized: bool },
    /// REPEAT held from MIDI (Learn).
    DrumRepeatHold(bool),
    /// PERFORMANCE pads and settings; `restore`: the pads take the state given, else those already
    /// there keep theirs.
    SetPerformance { cfg: PerfPlay, restore: bool },
    /// A PERFORMANCE pad pressed.
    PerfToggle { pad: usize },
    /// The stage that is on, or comes at the next change
    PerfStage(Option<u8>),
    /// The takes of the stages, and which ones are new (a bit each)
    SetTakes { takes: Box<PlayTakes>, changed: u8 },
    /// From the next change
    SetTakesLater(Box<PlayTakes>),
    /// REC TAKE on this part; `None`: the recording ends with the bar
    RecTake(Option<u8>),
    /// A preset pad pressed on the part, for the recording
    TakePreset { part: u8, slot: u8 },
    /// Another sequence for a part: from step 1 at the next change when it is playing, else at once.
    /// `once`: slot of a sequence played a single time, after which the part's own comes back.
    PerfSeq { part: usize, seq: Box<SeqPattern>, once: Option<u8> },
    /// Lets a sequence be heard on a part, in loop, until `None`; the part's own then comes back. Not
    /// while the part's sequencer plays.
    SeqAudition { part: usize, seq: Option<Box<SeqPattern>> },
    /// Plays this in the place of the Drum Machine, to let a pattern be heard (`None`: stops).
    DrumAudition(Option<Box<DrumPlay>>),
    /// Calls off the sequence (pattern) waiting on a pad, or ends the one that plays a single time.
    PerfCancel { pad: usize },
    /// Drum Machine pattern, at the next change; `once`: for one bar.
    PerfDrumPattern { pattern: u8, once: bool },
}

// ==================== PRE-ALLOCATED AUX FX PROCESSORS ====================

/// FX A: Stereo Modulated Chorus + Ping-Pong Delay (zero RT allocations).
struct AuxDelayChorus {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write_pos: usize,
    lfo_phase: f32,
    sample_rate: f32,
}

impl AuxDelayChorus {
    fn new(sample_rate: f32) -> Self {
        let max_samples = ((sample_rate * 1.5) as usize).max(4096);
        Self {
            buf_l: vec![0.0; max_samples],
            buf_r: vec![0.0; max_samples],
            write_pos: 0,
            lfo_phase: 0.0,
            sample_rate,
        }
    }

    #[inline]
    fn process(&mut self, in_l: f32, in_r: f32, cfg: &BusMatrixConfig) -> (f32, f32) {
        let len = self.buf_l.len();
        self.lfo_phase = (self.lfo_phase + 0.65 / self.sample_rate).fract();
        let mod_s = (self.lfo_phase * std::f32::consts::TAU).sin()
            * cfg.dly_chorus_depth.clamp(0.0, 1.0)
            * (self.sample_rate * 0.0035);

        // Same base time on both sides: a shorter tap on one side makes its echo arrive first
        // and pulls the whole image that way (precedence effect). Width comes from the chorus
        // modulation in opposite phase and the cross feedback.
        let base = cfg.dly_time_ms.clamp(25.0, 1300.0) * 0.001 * self.sample_rate;
        let delay_l = (base + mod_s).clamp(16.0, (len - 4) as f32);
        let delay_r = (base - mod_s).clamp(16.0, (len - 4) as f32);

        let rd_l = self.read_interp(&self.buf_l, delay_l);
        let rd_r = self.read_interp(&self.buf_r, delay_r);

        let fb = cfg.dly_feedback.clamp(0.0, 0.88);
        self.buf_l[self.write_pos] = (in_l + rd_r * fb).clamp(-2.0, 2.0);
        self.buf_r[self.write_pos] = (in_r + rd_l * fb).clamp(-2.0, 2.0);
        self.write_pos += 1;
        if self.write_pos >= len {
            self.write_pos = 0;
        }
        let lvl = cfg.dly_level.clamp(0.0, 1.5);
        (rd_l * lvl, rd_r * lvl)
    }

    #[inline]
    fn read_interp(&self, buf: &[f32], delay: f32) -> f32 {
        let len = buf.len();
        let d_int = delay as usize;
        let frac = delay - (d_int as f32);
        let i0 = (self.write_pos + len - d_int) % len;
        let i1 = (i0 + len - 1) % len;
        buf[i0] * (1.0 - frac) + buf[i1] * frac
    }
}

/// FX B: Algorithmic Schroeder Stereo Reverb (4 parallel combs + 2 allpass per channel, zero RT allocations).
struct Comb {
    buf: Vec<f32>,
    idx: usize,
    lp: f32,
}

impl Comb {
    fn new(size: usize) -> Self {
        Self {
            buf: vec![0.0; size.max(16)],
            idx: 0,
            lp: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32, fb: f32, damp: f32) -> f32 {
        let out = self.buf[self.idx];
        self.lp = out * (1.0 - damp) + self.lp * damp;
        self.buf[self.idx] = (input + self.lp * fb).clamp(-2.0, 2.0);
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }

    #[inline]
    fn flush_denormals(&mut self) {
        self.lp = 0.0;
    }
}

struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}

impl Allpass {
    fn new(size: usize) -> Self {
        Self {
            buf: vec![0.0; size.max(16)],
            idx: 0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let buf_out = self.buf[self.idx];
        let out = -input + buf_out;
        self.buf[self.idx] = (input + buf_out * 0.5).clamp(-2.0, 2.0);
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }
}

struct AuxReverb {
    combs_l: [Comb; 4],
    combs_r: [Comb; 4],
    ap_l: [Allpass; 2],
    ap_r: [Allpass; 2],
}

impl AuxReverb {
    fn new(sample_rate: f32) -> Self {
        let s = sample_rate / 44100.0;
        let sc = |n: usize| ((n as f32) * s).max(32.0) as usize;
        Self {
            combs_l: [
                Comb::new(sc(1116)),
                Comb::new(sc(1277)),
                Comb::new(sc(1422)),
                Comb::new(sc(1617)),
            ],
            combs_r: [
                Comb::new(sc(1139)),
                Comb::new(sc(1300)),
                Comb::new(sc(1445)),
                Comb::new(sc(1640)),
            ],
            ap_l: [Allpass::new(sc(556)), Allpass::new(sc(441))],
            ap_r: [Allpass::new(sc(579)), Allpass::new(sc(464))],
        }
    }

    #[inline]
    fn flush_denormals(&mut self) {
        for c in &mut self.combs_l {
            c.flush_denormals();
        }
        for c in &mut self.combs_r {
            c.flush_denormals();
        }
    }

    #[inline]
    fn process(&mut self, in_l: f32, in_r: f32, cfg: &BusMatrixConfig) -> (f32, f32) {
        let fb = 0.55 + cfg.rev_size.clamp(0.0, 0.98) * 0.40;
        let damp = cfg.rev_damp.clamp(0.0, 0.95);
        let mono_in = (in_l + in_r) * 0.25;

        let mut sl = 0.0;
        let mut sr = 0.0;
        for c in &mut self.combs_l {
            sl += c.process(mono_in + in_l * 0.12, fb, damp);
        }
        for c in &mut self.combs_r {
            sr += c.process(mono_in + in_r * 0.12, fb, damp);
        }
        for ap in &mut self.ap_l {
            sl = ap.process(sl);
        }
        for ap in &mut self.ap_r {
            sr = ap.process(sr);
        }
        let lvl = cfg.rev_level.clamp(0.0, 1.5) * 0.42;
        (sl * lvl, sr * lvl)
    }
}

// ==================== PER-PRESET INSERT FX PROCESSOR (ZERO RT ALLOC) ====================

/// Stereo-linked compressor of the insert FX and of the preset output: 4:1, soft knee, automatic make-up.
pub(crate) struct Compressor {
    /// Gain reduction now, dB (>= 0)
    gr_db: f32,
    /// Highest gain reduction since the last `take_gr` (meter)
    peak_gr_db: f32,
    /// ATTACK / RELEASE knobs the coefficients below were computed for
    times: (f32, f32),
    attack: f32,
    release: f32,
}

impl Compressor {
    /// Threshold at AMOUNT 100 %
    const MAX_THRESHOLD_DB: f32 = 36.0;
    const KNEE_DB: f32 = 6.0;
    /// 1 - 1 / ratio
    const SLOPE: f32 = 0.75;

    pub(crate) fn new() -> Self {
        Self { gr_db: 0.0, peak_gr_db: 0.0, times: (-1.0, -1.0), attack: 1.0, release: 1.0 }
    }

    /// Gain to apply to a frame whose louder side is `peak`. `amount` lowers the threshold from 0 to
    /// -36 dBFS and gives back half of what a full-scale sound loses, so at 0 nothing changes.
    #[inline]
    pub(crate) fn gain(&mut self, peak: f32, amount: f32, attack: f32, release: f32, sr: f32) -> f32 {
        if self.times != (attack, release) {
            self.times = (attack, release);
            let coef = |ms: f32| 1.0 - (-1000.0 / (ms * sr)).exp();
            self.attack = coef(0.1 * 500.0f32.powf(attack)); // 0.1 .. 50 ms
            self.release = coef(40.0 * 20.0f32.powf(release)); // 40 .. 800 ms
        }
        let depth = amount * Self::MAX_THRESHOLD_DB;
        // the first quarter of AMOUNT fades the compressor in
        let fade = (amount * 4.0).min(1.0);
        let (knee, slope) = (Self::KNEE_DB * fade, Self::SLOPE * fade);
        let level = if peak.is_finite() { 20.0 * peak.max(1e-6).log10() } else { 0.0 };
        let over = level + depth;
        let target = if 2.0 * over <= -knee {
            0.0
        } else if 2.0 * over < knee {
            slope * (over + knee * 0.5).powi(2) / (2.0 * knee)
        } else {
            slope * over
        };
        self.gr_db += (target - self.gr_db) * if target > self.gr_db { self.attack } else { self.release };
        self.peak_gr_db = self.peak_gr_db.max(self.gr_db);
        crate::voice_engine::db_to_gain(0.5 * slope * depth - self.gr_db)
    }

    /// Highest gain reduction since the last call, dB.
    fn take_gr(&mut self) -> f32 {
        std::mem::take(&mut self.peak_gr_db)
    }
}

pub(crate) struct InsertFxProcessor {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write_pos: usize,
    lfo_phase: f32,
    ap_l: [f32; 4],
    ap_r: [f32; 4],
    fb_l: f32,
    fb_r: f32,
    lp_l: f32,
    lp_r: f32,
    hp_l: f32,
    hp_r: f32,
    hold_l: f32,
    hold_r: f32,
    hold_count: f32,
    comp: Compressor,
}

impl InsertFxProcessor {
    pub(crate) fn new(sample_rate: f32) -> Self {
        let max_samples = ((sample_rate * 0.85) as usize).max(4096);
        Self {
            buf_l: vec![0.0; max_samples],
            buf_r: vec![0.0; max_samples],
            write_pos: 0,
            lfo_phase: 0.0,
            ap_l: [0.0; 4],
            ap_r: [0.0; 4],
            fb_l: 0.0,
            fb_r: 0.0,
            lp_l: 0.0,
            lp_r: 0.0,
            hp_l: 0.0,
            hp_r: 0.0,
            hold_l: 0.0,
            hold_r: 0.0,
            hold_count: 0.0,
            comp: Compressor::new(),
        }
    }

    fn take_gr(&mut self) -> f32 {
        self.comp.take_gr()
    }

    #[inline]
    fn flush_filters(&mut self) {
        self.ap_l = [0.0; 4];
        self.ap_r = [0.0; 4];
        self.fb_l = 0.0;
        self.fb_r = 0.0;
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.hp_l = 0.0;
        self.hp_r = 0.0;
        self.hold_l = 0.0;
        self.hold_r = 0.0;
        self.comp.gr_db = 0.0;
    }

    #[inline]
    fn read_delay(&self, buf: &[f32], delay: f32) -> f32 {
        let len = buf.len();
        let d = delay.clamp(1.0, (len - 2) as f32);
        let d_int = d as usize;
        let frac = d - (d_int as f32);
        let i0 = (self.write_pos + len - d_int) % len;
        let i1 = (i0 + len - 1) % len;
        buf[i0] * (1.0 - frac) + buf[i1] * frac
    }

    #[inline]
    pub(crate) fn process(
        &mut self,
        in_l: f32,
        in_r: f32,
        slot: &InsertFxSlot,
        mod_mix: f32,
        mod_p1: f32,
        sr: f32,
    ) -> (f32, f32) {
        self.process_scaled(in_l, in_r, slot, mod_mix, 1.0, mod_p1, sr)
    }

    /// `mix_mul`: FX scale factor (PRESET FX controller), applied to the modulated mix.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn process_scaled(
        &mut self,
        in_l: f32,
        in_r: f32,
        slot: &InsertFxSlot,
        mod_mix: f32,
        mix_mul: f32,
        mod_p1: f32,
        sr: f32,
    ) -> (f32, f32) {
        if !slot.enabled || slot.fx_type == InsertFxType::Off {
            return (in_l, in_r);
        }

        let mix = ((slot.mix + mod_mix).clamp(0.0, 1.0) * mix_mul.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        let p1 = (slot.param1 + mod_p1).clamp(0.0, 1.0);
        let p2 = slot.param2.clamp(0.0, 1.0);
        let p3 = slot.param3.clamp(0.0, 1.0);

        let (wet_l, wet_r) = match slot.fx_type {
            InsertFxType::Off => (in_l, in_r),
            InsertFxType::Chorus => {
                // p1 = Rate (0.1..5Hz), p2 = Depth, p3 = Tone
                let rate = 0.12 + p1 * p1 * 5.0;
                self.lfo_phase = (self.lfo_phase + rate / sr).fract();
                let lfo_l = (self.lfo_phase * std::f32::consts::TAU).sin();
                let lfo_r = ((self.lfo_phase + 0.25) * std::f32::consts::TAU).sin();
                let base_d = sr * 0.014;
                let depth = sr * (0.001 + p2 * 0.0085);
                let dl = self.read_delay(&self.buf_l, base_d + lfo_l * depth);
                let dr = self.read_delay(&self.buf_r, base_d + lfo_r * depth);
                self.buf_l[self.write_pos] = (in_l + dl * 0.18).clamp(-2.0, 2.0);
                self.buf_r[self.write_pos] = (in_r + dr * 0.18).clamp(-2.0, 2.0);
                self.write_pos = (self.write_pos + 1) % self.buf_l.len();
                let tone = 0.12 + p3 * 0.85;
                self.lp_l += tone * (dl - self.lp_l);
                self.lp_r += tone * (dr - self.lp_r);
                (self.lp_l, self.lp_r)
            }
            InsertFxType::Flanger => {
                // p1 = Rate, p2 = Depth, p3 = Feedback
                let rate = 0.08 + p1 * p1 * 4.2;
                self.lfo_phase = (self.lfo_phase + rate / sr).fract();
                let lfo_l = 0.5 + 0.5 * (self.lfo_phase * std::f32::consts::TAU).sin();
                let lfo_r = 0.5 + 0.5 * ((self.lfo_phase + 0.18) * std::f32::consts::TAU).sin();
                let min_d = sr * 0.0005;
                let span = sr * (0.0015 + p2 * 0.0065);
                let dl = self.read_delay(&self.buf_l, min_d + lfo_l * span);
                let dr = self.read_delay(&self.buf_r, min_d + lfo_r * span);
                let fb = -0.05 + p3 * 0.82;
                self.buf_l[self.write_pos] = (in_l + dl * fb).clamp(-2.0, 2.0);
                self.buf_r[self.write_pos] = (in_r + dr * fb).clamp(-2.0, 2.0);
                self.write_pos = (self.write_pos + 1) % self.buf_l.len();
                (0.5 * (in_l + dl), 0.5 * (in_r + dr))
            }
            InsertFxType::Phaser => {
                // 4-stage stereo all-pass phaser: p1 = Rate, p2 = Depth, p3 = Feedback
                let rate = 0.08 + p1 * p1 * 5.0;
                self.lfo_phase = (self.lfo_phase + rate / sr).fract();
                let s_l = 0.5 + 0.5 * (self.lfo_phase * std::f32::consts::TAU).sin();
                let s_r = 0.5 + 0.5 * ((self.lfo_phase + 0.25) * std::f32::consts::TAU).sin();
                let f_l = 240.0 * 2.0f32.powf(s_l * (1.2 + p2 * 3.8));
                let f_r = 240.0 * 2.0f32.powf(s_r * (1.2 + p2 * 3.8));
                let t_l = (std::f32::consts::PI * f_l / sr).tan();
                let t_r = (std::f32::consts::PI * f_r / sr).tan();
                let a_l = (t_l - 1.0) / (t_l + 1.0);
                let a_r = (t_r - 1.0) / (t_r + 1.0);
                let fb = p3 * 0.72;
                let mut xl = (in_l + self.fb_l * fb).clamp(-2.0, 2.0);
                let mut xr = (in_r + self.fb_r * fb).clamp(-2.0, 2.0);
                for st in 0..4 {
                    let yl = -a_l * xl + self.ap_l[st];
                    self.ap_l[st] = xl + a_l * yl;
                    xl = yl;
                    let yr = -a_r * xr + self.ap_r[st];
                    self.ap_r[st] = xr + a_r * yr;
                    xr = yr;
                }
                self.fb_l = xl;
                self.fb_r = xr;
                (0.5 * (in_l + xl), 0.5 * (in_r + xr))
            }
            InsertFxType::Delay => {
                // Stereo ping-pong tape delay: p1 = Time (40..780ms), p2 = Feedback, p3 = Tone
                let time_ms = 40.0 + p1 * 740.0;
                let d_l = (time_ms * 0.001 * sr).clamp(8.0, (self.buf_l.len() - 4) as f32);
                let d_r = (time_ms * 0.00075 * sr).clamp(8.0, (self.buf_r.len() - 4) as f32);
                let rd_l = self.read_delay(&self.buf_l, d_l);
                let rd_r = self.read_delay(&self.buf_r, d_r);
                let tone = 0.14 + p3 * 0.84;
                self.lp_l += tone * (rd_l - self.lp_l);
                self.lp_r += tone * (rd_r - self.lp_r);
                let fb = p2 * 0.84;
                self.buf_l[self.write_pos] = (in_l + self.lp_r * fb).clamp(-2.0, 2.0);
                self.buf_r[self.write_pos] = (in_r + self.lp_l * fb).clamp(-2.0, 2.0);
                self.write_pos = (self.write_pos + 1) % self.buf_l.len();
                (self.lp_l, self.lp_r)
            }
            InsertFxType::Drive => {
                // Warm analog tube/tape overdrive: p1 = Drive, p2 = Tone, p3 = Output Trim
                let gain = 1.0 + p1 * p1 * 14.0;
                let bias = (0.06 * p1).tanh();
                let sat_l = (in_l * gain + 0.06 * p1).tanh() - bias;
                let sat_r = (in_r * gain + 0.06 * p1).tanh() - bias;
                let tone = 0.12 + p2 * 0.86;
                self.lp_l += tone * (sat_l - self.lp_l);
                self.lp_r += tone * (sat_r - self.lp_r);
                let trim = 0.45 + p3 * 0.85;
                (self.lp_l * trim, self.lp_r * trim)
            }
            InsertFxType::EqTilt => {
                // 3-band shelf/tilt EQ: p1 = Low (-9..+9dB), p2 = High (-9..+9dB), p3 = Mid Punch
                let alpha_lo = (TAU_F32 * 240.0 / sr).clamp(0.005, 0.45);
                let alpha_hi = (TAU_F32 * 2600.0 / sr).clamp(0.02, 0.75);
                self.lp_l += alpha_lo * (in_l - self.lp_l);
                self.lp_r += alpha_lo * (in_r - self.lp_r);
                self.hp_l += alpha_hi * (in_l - self.hp_l);
                self.hp_r += alpha_hi * (in_r - self.hp_r);
                let lo_l = self.lp_l;
                let lo_r = self.lp_r;
                let hi_l = in_l - self.hp_l;
                let hi_r = in_r - self.hp_r;
                let mid_l = in_l - lo_l - hi_l;
                let mid_r = in_r - lo_r - hi_r;
                let g_lo = 2.0f32.powf((p1 - 0.5) * 2.4);
                let g_hi = 2.0f32.powf((p2 - 0.5) * 2.4);
                let g_mid = 2.0f32.powf((p3 - 0.5) * 2.0);
                (
                    (lo_l * g_lo + mid_l * g_mid + hi_l * g_hi).clamp(-2.0, 2.0),
                    (lo_r * g_lo + mid_r * g_mid + hi_r * g_hi).clamp(-2.0, 2.0),
                )
            }
            InsertFxType::Tremolo => {
                // Stereo tremolo / auto-pan: p1 = Rate, p2 = Depth, p3 = Stereo Spread
                let rate = 0.25 + p1 * p1 * 14.0;
                self.lfo_phase = (self.lfo_phase + rate / sr).fract();
                let l_mod = 0.5 + 0.5 * (self.lfo_phase * std::f32::consts::TAU).sin();
                let r_mod =
                    0.5 + 0.5 * ((self.lfo_phase + 0.5 * p3) * std::f32::consts::TAU).sin();
                let gl = 1.0 - p2 * (1.0 - l_mod);
                let gr = 1.0 - p2 * (1.0 - r_mod);
                (in_l * gl, in_r * gr)
            }
            InsertFxType::Compressor => {
                // p1 = Amount, p2 = Attack, p3 = Release
                let g = self.comp.gain(in_l.abs().max(in_r.abs()), p1, p2, p3, sr);
                (in_l * g, in_r * g)
            }
            InsertFxType::Bitcrush => {
                // Vintage 12-bit / sample-rate reducer: p1 = Bit Depth, p2 = Downsample, p3 = Tone
                let step = 1.0 + p2 * p2 * 26.0;
                self.hold_count += 1.0;
                if self.hold_count >= step {
                    self.hold_count -= step;
                    let bits = 2.5 + (1.0 - p1) * 13.5; // p1=0 -> 16-bit clean, p1=1 -> crunchy 2.5-bit
                    let levels = 2.0f32.powf(bits);
                    self.hold_l = (in_l * levels).round() / levels;
                    self.hold_r = (in_r * levels).round() / levels;
                }
                let tone = 0.15 + p3 * 0.85;
                self.lp_l += tone * (self.hold_l - self.lp_l);
                self.lp_r += tone * (self.hold_r - self.lp_r);
                (self.lp_l, self.lp_r)
            }
        };

        (
            in_l * (1.0 - mix) + wet_l * mix,
            in_r * (1.0 - mix) + wet_r * mix,
        )
    }
}

const TAU_F32: f32 = std::f32::consts::TAU;

// ==================== PERSISTENT REAL-TIME DSP WORKER POOL (100% SAFE RUST) ====================

struct WorkerJob {
    shard: Box<VoiceShard>,
    programs: [Arc<ChannelProgram>; NUM_CHANNELS],
    ctx: BlockRenderCtx,
}

struct DspWorkerHandle {
    req_tx: Option<Sender<WorkerJob>>,
    res_rx: Receiver<Box<VoiceShard>>,
    join: Option<thread::JoinHandle<()>>,
}

impl DspWorkerHandle {
    fn spawn(worker_idx: usize, thread_init: Option<ThreadInit>) -> Self {
        let (req_tx, req_rx) = bounded::<WorkerJob>(1);
        let (res_tx, res_rx) = bounded::<Box<VoiceShard>>(1);
        let join = thread::Builder::new()
            .name(format!("sycore-dsp-w{}", worker_idx + 1))
            .spawn(move || {
                if let Some(init) = thread_init {
                    init();
                }
                os_thread::boost_current();
                while let Ok(job) = req_rx.recv() {
                    let WorkerJob {
                        mut shard,
                        programs,
                        ctx,
                    } = job;
                    shard.render_chunk(&programs, &ctx);
                    // Drop program Arcs BEFORE sending shard back so audio thread sees refcount == 1
                    drop(programs);
                    if res_tx.send(shard).is_err() {
                        break;
                    }
                }
            })
            .ok();
        Self {
            req_tx: Some(req_tx),
            res_rx,
            join,
        }
    }
}

impl Drop for DspWorkerHandle {
    fn drop(&mut self) {
        // Close request channel first so the worker wakes up and exits cleanly
        self.req_tx.take();
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

// ==================== RT ENGINE KERNEL (ZERO ALLOC / ZERO LOCKS) ====================

/// State a new renderer (device change, DAW bridge) starts from, besides the channels.
struct RtRestore {
    perf: PerfPlay,
    split: KeyboardSplit,
    drum: Box<DrumPlay>,
    dm_gc_tx: Sender<Box<DrumPlay>>,
    seq_gc_tx: Sender<Box<SeqPattern>>,
    takes: takes::Player,
    take_gc_tx: Sender<Box<PlayTakes>>,
}

/// Fade of what the transport plays; the parts played from the keyboard keep their level.
#[derive(Clone, Copy)]
struct PerfFade {
    /// 0..=1; the gain is its square
    x: f32,
    /// Per sample
    step: f32,
    /// The parts it acts on. Stopped, they stay where the fade left them until they have a new note
    parts: u16,
    /// STOP waits for the end of so many bars (0 = no); for the end of the fade
    stop_bars: u8,
    stop_at_end: bool,
}

impl PerfFade {
    const OFF: Self = Self { x: 1.0, step: 0.0, parts: 0, stop_bars: 0, stop_at_end: false };

    fn gain(&self, i: usize) -> f32 {
        let x = (self.x + self.step * i as f32).clamp(0.0, 1.0);
        x * x
    }
}

struct RtDspState {
    programs: [Arc<ChannelProgram>; NUM_CHANNELS],
    ch_ctrl: [ChannelCtrl; NUM_CHANNELS],
    ch_sustain: [bool; NUM_CHANNELS],
    ch_asleep: [bool; NUM_CHANNELS],
    ch_silent_samples: [u32; NUM_CHANNELS],
    ch_mod_counter: [u8; NUM_CHANNELS],
    ch_cached_mod: [ModTotals; NUM_CHANNELS],
    bus_cfg: BusMatrixConfig,
    bpm: f32,
    sample_rate: f32,
    voice_pool: VoicePool,
    workers: Vec<DspWorkerHandle>,
    ch_accum_buf: Vec<(f32, f32)>,
    bus_buf: Vec<(f32, f32)>,
    dly_in_buf: Vec<(f32, f32)>,
    rev_in_buf: Vec<(f32, f32)>,
    insert_fx1: Vec<InsertFxProcessor>,
    insert_fx2: Vec<InsertFxProcessor>,
    /// Preset compressor per channel (after the insert FX)
    comps: Vec<Compressor>,
    /// AMP GAIN (linear) and COMP AMOUNT as they are now, with their modulation: they follow it in about 2 ms
    ch_out: [(f32, f32); NUM_CHANNELS],
    /// Preset AMP + LIMITER per channel (after the insert FX)
    limiters: Vec<crate::voice_engine::PresetLimiter>,
    ch_lfo1: [LfoState; NUM_CHANNELS],
    ch_lfo2: [LfoState; NUM_CHANNELS],
    dly: AuxDelayChorus,
    dly_asleep: bool,
    dly_silent_samples: u32,
    rev: AuxReverb,
    rev_asleep: bool,
    rev_silent_samples: u32,
    cmd_rx: Receiver<AudioCommand>,
    prog_gc_tx: Sender<Arc<ChannelProgram>>,
    telemetry: Arc<SharedTelemetry>,
    seq: [SeqRuntime; NUM_CHANNELS],
    /// Latched notes per channel, oldest first.
    latched: [([u8; 6], usize); NUM_CHANNELS],
    keyboard_split: KeyboardSplit,
    split_rt: SplitRuntime,
    dm: Box<DrumPlay>,
    dm_rt: DrumRuntime,
    /// Pattern tab selected (where PLAY starts)
    dm_selected: u8,
    perf: PerfRuntime,
    fade: PerfFade,
    /// Sequences and drum pattern waiting for the next change
    perf_seq: [Option<(Box<SeqPattern>, Option<u8>)>; NUM_CHANNELS],
    perf_dm: Option<(u8, bool)>,
    /// Played a single time: its slot, and what comes back after it
    perf_once: [Option<u8>; NUM_CHANNELS],
    perf_back: [Option<Box<SeqPattern>>; NUM_CHANNELS],
    perf_dm_back: Option<u8>,
    takes: takes::Player,
    take_gc_tx: Sender<Box<PlayTakes>>,
    /// Sequence being tried out: its part, and what comes back after it
    audition: Option<(usize, Box<SeqPattern>)>,
    /// The Drum Machine as it is, while another pattern is heard in its place
    dm_own: Option<Box<DrumPlay>>,
    /// Parts brought in only for a single time; parts that start again on the next bar
    perf_leave_after: u32,
    perf_resume: u32,
    dm_gc_tx: Sender<Box<DrumPlay>>,
    seq_gc_tx: Sender<Box<SeqPattern>>,
    /// External MIDI clock: pulses since the last reset and samples since the last pulse.
    clock_ticks: u64,
    samples_since_tick: f64,
    hw_channels: usize,
    thread_init: Option<ThreadInit>,
    /// `thread_init` has run on the audio thread (at its first block)
    thread_ready: bool,
}

impl RtDspState {
    #[allow(clippy::too_many_arguments)]
    fn new(
        initial_channels: [ChannelRuntime; NUM_CHANNELS],
        initial_macros: [[f32; NUM_MACROS]; NUM_CHANNELS],
        bus_cfg: BusMatrixConfig,
        bpm: f32,
        cfg: RenderConfig,
        cmd_rx: Receiver<AudioCommand>,
        sample_gc_tx: Sender<Arc<SampleBuffer>>,
        prog_gc_tx: Sender<Arc<ChannelProgram>>,
        telemetry: Arc<SharedTelemetry>,
        restore: RtRestore,
    ) -> Self {
        let RenderConfig { sample_rate, channels: hw_channels, dsp_threads, thread_init } = cfg;
        let mut ch_ctrl_vec = Vec::with_capacity(NUM_CHANNELS);
        let mut ch_sustain_vec = Vec::with_capacity(NUM_CHANNELS);
        let mut prog_vec = Vec::with_capacity(NUM_CHANNELS);
        for (ch, macros) in initial_channels.into_iter().zip(initial_macros) {
            ch_ctrl_vec.push(ChannelCtrl {
                pitch_bend: ch.pitch_bend,
                mod_wheel: ch.mod_wheel,
                aftertouch: ch.aftertouch,
                mix: ch.mix,
                seq_params: [0.0; 8],
                porta_ms: -1.0,
                porta_on: true,
                macros,
            });
            ch_sustain_vec.push(ch.sustain);
            prog_vec.push(Arc::new(ch.program));
        }
        let programs: [Arc<ChannelProgram>; NUM_CHANNELS] = prog_vec
            .try_into()
            .unwrap_or_else(|_| unreachable!("NUM_CHANNELS mismatch"));
        let midi_in: [u8; NUM_CHANNELS] =
            std::array::from_fn(|c| ch_ctrl_vec.get(c).map_or(c as u8, |x| x.mix.midi_in_channel(c)));
        telemetry.set_midi_in_routing(&midi_in);
        for (c, p) in programs.iter().enumerate() {
            telemetry.seq_trigger[c].store(SeqTrigger::encode(p.sequence.trigger), Ordering::Relaxed);
            telemetry.seq_step[c].store(SEQ_STEP_STOPPED, Ordering::Relaxed);
        }
        let ch_ctrl: [ChannelCtrl; NUM_CHANNELS] = ch_ctrl_vec
            .try_into()
            .unwrap_or_else(|_| unreachable!("NUM_CHANNELS mismatch"));
        let ch_sustain: [bool; NUM_CHANNELS] = ch_sustain_vec
            .try_into()
            .unwrap_or_else(|_| unreachable!("NUM_CHANNELS mismatch"));

        let worker_threads = dsp_threads.clamp(1, 16);
        let mut workers = Vec::with_capacity(worker_threads.saturating_sub(1));
        for w in 0..worker_threads.saturating_sub(1) {
            workers.push(DspWorkerHandle::spawn(w, thread_init.clone()));
        }

        Self {
            programs,
            ch_ctrl,
            ch_sustain,
            ch_asleep: [true; NUM_CHANNELS],
            ch_silent_samples: [0; NUM_CHANNELS],
            ch_mod_counter: [0; NUM_CHANNELS],
            ch_cached_mod: std::array::from_fn(|_| ModTotals::default()),
            bus_cfg,
            bpm,
            sample_rate,
            voice_pool: VoicePool::new(sample_gc_tx, worker_threads),
            workers,
            ch_accum_buf: vec![(0.0, 0.0); NUM_CHANNELS * MAX_CHUNK_FRAMES],
            bus_buf: vec![(0.0, 0.0); NUM_STEREO_BUSES * MAX_CHUNK_FRAMES],
            dly_in_buf: vec![(0.0, 0.0); MAX_CHUNK_FRAMES],
            rev_in_buf: vec![(0.0, 0.0); MAX_CHUNK_FRAMES],
            insert_fx1: (0..NUM_CHANNELS)
                .map(|_| InsertFxProcessor::new(sample_rate))
                .collect(),
            insert_fx2: (0..NUM_CHANNELS)
                .map(|_| InsertFxProcessor::new(sample_rate))
                .collect(),
            comps: (0..NUM_CHANNELS).map(|_| Compressor::new()).collect(),
            ch_out: [(1.0, 0.0); NUM_CHANNELS],
            limiters: (0..NUM_CHANNELS)
                .map(|_| crate::voice_engine::PresetLimiter::new(sample_rate))
                .collect(),
            ch_lfo1: std::array::from_fn(|i| LfoState::new(0x1337_0001 + (i as u32) * 17)),
            ch_lfo2: std::array::from_fn(|i| LfoState::new(0x55AA_0003 + (i as u32) * 29)),
            dly: AuxDelayChorus::new(sample_rate),
            dly_asleep: true,
            dly_silent_samples: 0,
            rev: AuxReverb::new(sample_rate),
            rev_asleep: true,
            rev_silent_samples: 0,
            cmd_rx,
            prog_gc_tx,
            telemetry,
            seq: std::array::from_fn(|c| SeqRuntime::new(0x5EC0_0001 ^ (c as u32 + 1).wrapping_mul(0x9E37_79B9))),
            latched: [([0u8; 6], 0usize); NUM_CHANNELS],
            keyboard_split: restore.split,
            split_rt: {
                let mut rt = SplitRuntime::default();
                for i in 0..MAX_SPLITS {
                    rt.latch_on[i] = restore.split.splits[i].latch;
                }
                rt
            },
            dm_rt: {
                let mut rt = DrumRuntime::default();
                rt.set_config(&restore.drum);
                rt
            },
            dm: restore.drum,
            dm_selected: 0,
            perf: PerfRuntime::new(restore.perf),
            fade: PerfFade::OFF,
            perf_seq: std::array::from_fn(|_| None),
            perf_dm: None,
            perf_once: [None; NUM_CHANNELS],
            perf_back: std::array::from_fn(|_| None),
            perf_dm_back: None,
            takes: restore.takes,
            take_gc_tx: restore.take_gc_tx,
            audition: None,
            dm_own: None,
            perf_leave_after: 0,
            perf_resume: 0,
            dm_gc_tx: restore.dm_gc_tx,
            seq_gc_tx: restore.seq_gc_tx,
            clock_ticks: 0,
            samples_since_tick: f64::MAX,
            hw_channels,
            thread_init,
            thread_ready: false,
        }
    }

    #[inline]
    fn soft_limit(x: f32) -> f32 {
        if x.abs() <= 0.85 {
            x
        } else {
            let sign = x.signum();
            let over = x.abs() - 0.85;
            sign * (0.85 + 0.149 * (over / (1.0 + over * 4.5)))
        }
    }

    #[inline]
    fn channel_tail_threshold(&self, fx_cfg: &PresetFxConfig) -> u32 {
        let s1 = fx_cfg.slot1;
        let s2 = fx_cfg.slot2;
        let has_delay = (s1.enabled && s1.fx_type == InsertFxType::Delay)
            || (s2.enabled && s2.fx_type == InsertFxType::Delay);
        if has_delay {
            return (self.sample_rate * 1.65) as u32;
        }
        let has_mod_delay = (s1.enabled
            && matches!(
                s1.fx_type,
                InsertFxType::Chorus | InsertFxType::Flanger | InsertFxType::Phaser
            ))
            || (s2.enabled
                && matches!(
                    s2.fx_type,
                    InsertFxType::Chorus | InsertFxType::Flanger | InsertFxType::Phaser
                ));
        if has_mod_delay {
            return (self.sample_rate * 0.25) as u32;
        }
        64
    }

    fn drain_commands(&mut self) {
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            match cmd {
                AudioCommand::NoteOn {
                    channel,
                    note,
                    velocity,
                } => {
                    if channel < NUM_CHANNELS {
                        self.hand_on(channel, note, velocity);
                    }
                }
                AudioCommand::NoteOff { channel, note } => self.hand_off(channel, note),
                AudioCommand::SetKeyboardSplit(cfg) => {
                    let acts = self.split_rt.release_all(&self.keyboard_split);
                    self.play_split(&acts);
                    self.keyboard_split = cfg;
                    for i in 0..MAX_SPLITS {
                        self.split_rt.latch_on[i] = cfg.splits[i].latch;
                    }
                    self.publish_split_latch();
                }
                AudioCommand::SplitNoteOn { note, velocity } => {
                    let acts = self.split_rt.note_on(&self.keyboard_split, note, velocity);
                    self.play_split(&acts);
                }
                AudioCommand::SplitNoteOff { note } => {
                    let acts = self.split_rt.note_off(&self.keyboard_split, note);
                    self.play_split(&acts);
                }
                AudioCommand::SetDrumPlay(b) if self.dm_own.is_some() => {
                    if let Some(old) = self.dm_own.replace(b) {
                        let _ = self.dm_gc_tx.try_send(old);
                    }
                }
                AudioCommand::SetDrumPlay(b) => {
                    let old = std::mem::replace(&mut self.dm, b);
                    let _ = self.dm_gc_tx.try_send(old);
                    self.dm_rt.set_config(&self.dm);
                }
                AudioCommand::DrumTransport { play, selected } => {
                    self.dm_audition_stop();
                    self.dm_selected = selected.min(7);
                    if play {
                        if self.dm_rt.playing {
                            self.dm_rt.cancel_stop();
                        } else {
                            self.dm_start();
                        }
                    } else if self.dm_rt.playing {
                        self.dm_stop_now();
                    } else {
                        self.dm_rt.select(self.dm_selected, false); // shown as the current one
                    }
                }
                AudioCommand::DrumToggle => {
                    self.dm_audition_stop();
                    if self.dm_rt.playing {
                        self.dm_stop_now();
                    } else {
                        self.dm_start();
                    }
                }
                AudioCommand::DrumStopAtEnd { with_fill, now } => {
                    self.dm_audition_stop();
                    if self.dm_rt.stop_at_end(with_fill, now) {
                        self.dm_stop_now();
                    }
                }
                AudioCommand::DrumFill { now } if self.dm_own.is_none() => self.dm_rt.trigger_fill(now),
                AudioCommand::DrumFill { .. } => {}
                AudioCommand::DrumSelect { pattern, quantized } => {
                    self.dm_selected = pattern.min(7);
                    if self.dm_own.is_none() {
                        self.dm_rt.select(pattern, quantized);
                    }
                }
                AudioCommand::DrumRepeatHold(on) => self.dm_rt.repeat_held = on,
                AudioCommand::SplitLatch { split, on } => {
                    let acts = self.split_rt.set_latch(&self.keyboard_split, split, on);
                    self.play_split(&acts);
                    self.publish_split_latch();
                }
                AudioCommand::ChannelVolume { channel, value } => {
                    if channel < NUM_CHANNELS {
                        // Curva quadratica (value * value) per una risposta naturale del fader MIDI,
                        // oppure usa `value.clamp(0.0, 1.0)` se nel mixer UI `mix.level` è già lineare.
                        let v = value.clamp(0.0, 1.0);
                        self.ch_ctrl[channel].mix.level = v * v;
                    }
                }
                AudioCommand::PitchBend { channel, value } => {
                    if channel < NUM_CHANNELS {
                        self.ch_ctrl[channel].pitch_bend = value.clamp(-1.0, 1.0);
                        self.takes.played(channel, self.perf.ticks(), What::Bend(value));
                    }
                }
                AudioCommand::PortamentoTime { channel, value } => {
                    if channel < NUM_CHANNELS {
                        self.ch_ctrl[channel].porta_ms = crate::voice_engine::slide_ms_from_pos(value);
                    }
                }
                AudioCommand::PortamentoSwitch { channel, on } => {
                    if channel < NUM_CHANNELS {
                        self.ch_ctrl[channel].porta_on = on;
                    }
                }
                AudioCommand::ModWheel { channel, value } => {
                    if channel < NUM_CHANNELS {
                        self.ch_ctrl[channel].mod_wheel = value.clamp(0.0, 1.0);
                        self.takes.played(channel, self.perf.ticks(), What::Wheel(value));
                    }
                }
                AudioCommand::Aftertouch { channel, value } => {
                    if channel < NUM_CHANNELS {
                        self.ch_ctrl[channel].aftertouch = value.clamp(0.0, 1.0);
                        self.takes.played(channel, self.perf.ticks(), What::Pressure(value));
                    }
                }
                AudioCommand::Sustain { channel, held } => {
                    if channel < NUM_CHANNELS {
                        let bit = 1u16 << channel;
                        self.takes.hand_pedal = if held { self.takes.hand_pedal | bit } else { self.takes.hand_pedal & !bit };
                        self.takes.played(channel, self.perf.ticks(), What::Pedal(held));
                        self.pedals(channel);
                    }
                }
                AudioCommand::AllNotesOff { channel } => {
                    if channel < NUM_CHANNELS {
                        self.ch_sustain[channel] = false;
                        self.takes.hand[channel] = 0;
                        self.takes.hand_pedal &= !(1 << channel);
                        self.voice_pool.all_notes_off_channel(channel);
                    }
                }
                AudioCommand::Panic => {
                    for c in 0..NUM_CHANNELS {
                        self.seq_stop(c);
                        self.seq[c].keys = 0;
                        self.latched[c].1 = 0;
                    }
                    // the voices are cut below: just forget the split's latched notes
                    let _ = self.split_rt.release_all(&self.keyboard_split);
                    let _ = self.dm_rt.stop();
                    for s in &mut self.ch_sustain {
                        *s = false;
                    }
                    (self.takes.held, self.takes.pedal, self.takes.hand, self.takes.hand_pedal) = (0, false, [0; NUM_CHANNELS], 0);
                    self.voice_pool.panic_all();
                }
                AudioCommand::SetBpm(bpm) => {
                    self.bpm = bpm.clamp(30.0, 300.0);
                    self.telemetry
                        .bpm_hundredths
                        .store((self.bpm * 100.0) as u32, Ordering::Relaxed);
                }
                AudioCommand::SetMacroValue { index, value, channels } => {
                    if index < NUM_MACROS {
                        let v = value.clamp(0.0, 1.0);
                        for c in 0..NUM_CHANNELS {
                            if channels & (1 << c) != 0 {
                                self.ch_ctrl[c].macros[index] = v;
                                self.telemetry.set_part_macro(c, index, v);
                            }
                        }
                        self.telemetry.macro_values[index]
                            .store((v * 10000.0) as u32, Ordering::Relaxed);
                        self.telemetry.macro_activity[index].store(10000, Ordering::Relaxed);
                    }
                }
                AudioCommand::SetPartMacro { part, index, value } => {
                    if part < NUM_CHANNELS && index < NUM_MACROS {
                        self.ch_ctrl[part].macros[index] = value.clamp(0.0, 1.0);
                        self.telemetry.set_part_macro(part, index, value);
                    }
                }
                AudioCommand::SetChannelProgram { channel, program } => {
                    if channel < NUM_CHANNELS {
                        self.ch_ctrl[channel].mix.aux_a_send =
                            program.fx.master_fx1_send.clamp(0.0, 1.0);
                        self.ch_ctrl[channel].mix.aux_b_send =
                            program.fx.master_fx2_send.clamp(0.0, 1.0);
                        self.telemetry.seq_trigger[channel].store(
                            SeqTrigger::encode(program.sequence.trigger),
                            Ordering::Relaxed,
                        );
                        // the new program brings its own sequence: nothing waits or comes back
                        if self.audition.as_ref().is_some_and(|(part, _)| *part == channel) {
                            self.seq_stop(channel);
                            let own = self.audition.take().map(|(_, q)| q);
                            self.perf_free(own);
                        }
                        self.perf_drop_seq(channel);
                        let back = self.perf_back[channel].take();
                        self.perf_free(back);
                        self.perf_once[channel] = None;
                        let old = std::mem::replace(&mut self.programs[channel], program);
                        // Drop old program (and its Vec<KeyZone>) on the non-RT GC thread!
                        let _ = self.prog_gc_tx.try_send(old);
                    }
                }
                AudioCommand::SetChannelMix { channel, mix } => self.rt_set_channel_mix(channel, mix),
                AudioCommand::SeqArmToggle { channels } => self.rt_seq_arm_toggle(channels),
                AudioCommand::SetChannelFilter { channel, filter } => {
                    if channel < NUM_CHANNELS {
                        if let Some(prog) = Arc::get_mut(&mut self.programs[channel]) {
                            prog.filter = filter;
                        }
                    }
                }
                AudioCommand::SetChannelSynth { channel, synth } => {
                    if channel < NUM_CHANNELS {
                        if let Some(prog) = Arc::get_mut(&mut self.programs[channel]) {
                            prog.synth = synth;
                        }
                    }
                }
                AudioCommand::SetChannelEnv {
                    channel,
                    env_idx,
                    env,
                } => {
                    if channel < NUM_CHANNELS {
                        if let Some(prog) = Arc::get_mut(&mut self.programs[channel]) {
                            match env_idx {
                                0 => prog.env1 = env,
                                1 => prog.env2 = env,
                                _ => prog.env3 = env,
                            }
                        }
                    }
                }
                AudioCommand::SetChannelLfo {
                    channel,
                    lfo_idx,
                    lfo,
                } => {
                    if channel < NUM_CHANNELS {
                        if let Some(prog) = Arc::get_mut(&mut self.programs[channel]) {
                            if lfo_idx == 0 {
                                prog.lfo1 = lfo;
                            } else {
                                prog.lfo2 = lfo;
                            }
                        }
                    }
                }
                AudioCommand::SetChannelModSlot {
                    channel,
                    slot_idx,
                    slot,
                } => {
                    if channel < NUM_CHANNELS && slot_idx < crate::modulation_matrix::MOD_SLOTS {
                        if let Some(prog) = Arc::get_mut(&mut self.programs[channel]) {
                            prog.mod_matrix[slot_idx] = slot;
                        }
                    }
                }
                AudioCommand::SetChannelFx { channel, fx } => {
                    if channel < NUM_CHANNELS {
                        if let Some(prog) = Arc::get_mut(&mut self.programs[channel]) {
                            prog.fx = fx;
                        }
                        self.ch_ctrl[channel].mix.aux_a_send = fx.master_fx1_send.clamp(0.0, 1.0);
                        self.ch_ctrl[channel].mix.aux_b_send = fx.master_fx2_send.clamp(0.0, 1.0);
                    }
                }
                AudioCommand::SetBusConfig(cfg) => {
                    self.bus_cfg = cfg;
                }
                AudioCommand::SeqPlay { channel, play } => {
                    if channel < NUM_CHANNELS {
                        if play {
                            self.seq_release(channel);
                            self.seq[channel].start();
                        } else {
                            self.seq_stop(channel);
                        }
                    }
                }
                AudioCommand::ClockTick => {
                    self.clock_ticks += 1;
                    self.samples_since_tick = 0.0;
                }
                AudioCommand::ClockReset => {
                    self.clock_ticks = 0;
                    self.samples_since_tick = 0.0;
                    for c in 0..NUM_CHANNELS {
                        self.seq[c].start_tick = 0.0;
                    }
                    self.dm_rt.clock_reset();
                    self.perf.clock_reset();
                    if self.perf.playing {
                        self.take_rest(None);
                        self.takes.restart(0.0);
                    }
                }
                AudioCommand::AuditionOn { channel, note, velocity } => {
                    if channel < NUM_CHANNELS {
                        self.rt_note_on(channel, note, velocity);
                    }
                }
                AudioCommand::AuditionOff { channel, note } => {
                    if channel < NUM_CHANNELS {
                        let sus = self.ch_sustain[channel];
                        self.voice_pool.note_off(channel, note, sus);
                    }
                }
                AudioCommand::SeqTransport { play } => {
                    self.transport(play);
                }
                AudioCommand::PerfStart { fade } => {
                    if !self.perf.playing {
                        self.transport(true);
                        if fade > 0.0 {
                            (self.fade.x, self.fade.step) = (0.0, 1.0 / (fade * self.sample_rate));
                        }
                    }
                }
                AudioCommand::PerfStop { fade, bars } => match fade {
                    _ if !self.perf.playing => {}
                    None => self.fade.stop_bars = bars.max(1),
                    Some(s) if s < 0.01 => self.transport(false),
                    Some(s) => (self.fade.step, self.fade.stop_at_end) = (-1.0 / (s * self.sample_rate), true),
                },
                AudioCommand::SetPerformance { cfg, restore } => self.perf_configure(cfg, restore),
                AudioCommand::PerfSeq { part, seq, once } => {
                    self.audition_stop();
                    if part < NUM_CHANNELS {
                        self.perf_drop_seq(part);
                        self.perf_seq[part] = Some((seq, once));
                        if !(self.perf.waits() && self.seq[part].playing) {
                            self.perf_take_seq(part);
                        }
                        self.perf_bring_in(part, once.is_some());
                    }
                }
                AudioCommand::PerfCancel { pad } => self.perf_cancel(pad),
                AudioCommand::DrumAudition(play) => {
                    self.dm_audition_stop();
                    match play {
                        Some(b) if !self.dm_rt.playing => {
                            self.dm_own = Some(std::mem::replace(&mut self.dm, b));
                            self.dm_rt.set_config(&self.dm);
                            self.dm_rt.start(&self.dm, 0);
                        }
                        Some(b) => drop(self.dm_gc_tx.try_send(b)),
                        None => {}
                    }
                }
                AudioCommand::SeqAudition { part, seq } => {
                    self.audition_stop();
                    match (seq, part < NUM_CHANNELS && !self.seq[part.min(NUM_CHANNELS - 1)].playing) {
                        (Some(mut q), true) => {
                            if let Some(prog) = Arc::get_mut(&mut self.programs[part]) {
                                std::mem::swap(&mut prog.sequence, &mut *q);
                                self.audition = Some((part, q));
                                self.seq[part].start();
                            } else {
                                self.perf_free(Some(q));
                            }
                        }
                        (seq, _) => self.perf_free(seq),
                    }
                }
                AudioCommand::PerfDrumPattern { pattern, once } => {
                    let p = pattern.min(7);
                    if self.perf.waits() {
                        self.perf_dm = Some((p, once));
                    } else {
                        self.dm_selected = p;
                        self.dm_rt.select(p, self.dm_rt.playing && self.perf.cfg.quant != PerfQuant::Now);
                    }
                    self.perf_bring_in(PERF_DRUMS as usize, once && self.perf.waits());
                }
                AudioCommand::PerfToggle { pad } => {
                    if pad <= PERF_DRUMS as usize && self.perf.toggle(pad) {
                        self.perf_apply(true);
                    }
                }
                AudioCommand::PerfStage(stage) => {
                    let at = if self.perf.waits() && stage.is_some() { None } else { Some(if self.perf.playing { self.perf.ticks() } else { 0.0 }) };
                    let was = self.takes.part();
                    if self.takes.choose(stage, at, self.perf.playing) {
                        self.take_rest(was);
                    }
                }
                AudioCommand::SetTakes { takes, changed } => {
                    self.takes_settle(); // these have also what was waiting
                    let was = self.takes.part();
                    let (old, rest) = self.takes.set(takes, changed, self.perf.ticks());
                    if rest {
                        self.take_rest(was);
                    }
                    let _ = self.take_gc_tx.try_send(old);
                }
                AudioCommand::SetTakesLater(takes) => {
                    if let Some(old) = self.takes.set_later(takes) {
                        let _ = self.take_gc_tx.try_send(old);
                    }
                    if !self.perf.waits() {
                        self.takes_settle();
                    }
                }
                AudioCommand::RecTake(part) => self.takes.arm(part),
                AudioCommand::TakePreset { part, slot } => {
                    self.takes.played(part as usize, self.perf.ticks(), What::Preset(slot));
                }
                AudioCommand::SeqToggle { channel } => {
                    if channel < NUM_CHANNELS {
                        if self.seq[channel].playing {
                            self.seq_stop(channel);
                        } else {
                            self.seq[channel].start();
                        }
                    }
                }
            }
        }
    }

    fn rt_set_channel_mix(&mut self, channel: usize, mix: ChannelMix) {
        if channel < NUM_CHANNELS {
            let was_enabled = self.ch_ctrl[channel].mix.seq_enabled;
            let routing_changed = self.ch_ctrl[channel].mix.midi_in != mix.midi_in;
            self.ch_ctrl[channel].mix = mix;
            if routing_changed {
                let midi_in: [u8; NUM_CHANNELS] =
                    std::array::from_fn(|c| self.ch_ctrl[c].mix.midi_in_channel(c));
                self.telemetry.set_midi_in_routing(&midi_in);
                // notes held through the old routing would never get their note off
                self.ch_sustain[channel] = false;
                self.voice_pool.all_notes_off_channel(channel);
            }
            if was_enabled && !mix.seq_enabled {
                // SEQ off: stop, forget held keys (their notes went to the sequencer)
                self.seq_stop(channel);
                self.seq[channel].keys = 0;
            } else if !was_enabled
                && mix.seq_enabled
                && self.trigger_mode(channel) == SeqTriggerMode::Manual
                && !self.seq[channel].playing
            {
                self.seq[channel].start();
            }
            if !mix.latch {
                self.latch_release(channel, 0);
            } else {
                self.latch_release(channel, mix.latch_hold.clamp(1, 6) as usize);
            }
            if let Some(prog) = Arc::get_mut(&mut self.programs[channel]) {
                prog.fx.master_fx1_send = mix.aux_a_send.clamp(0.0, 1.0);
                prog.fx.master_fx2_send = mix.aux_b_send.clamp(0.0, 1.0);
            }
        }
    }

    /// SEQ ARM (MIDI CC): any of the parts armed -> all off, else all on. Published for the UI.
    fn rt_seq_arm_toggle(&mut self, channels: u16) {
        let on = !(0..NUM_CHANNELS).any(|c| channels & (1 << c) != 0 && self.ch_ctrl[c].mix.seq_enabled);
        for c in (0..NUM_CHANNELS).filter(|c| channels & (1 << c) != 0) {
            let mut mix = self.ch_ctrl[c].mix;
            mix.seq_enabled = on;
            self.rt_set_channel_mix(c, mix);
        }
        let mask = (0..NUM_CHANNELS).filter(|&c| self.ch_ctrl[c].mix.seq_enabled).fold(0u32, |m, c| m | 1 << c);
        let rev = (self.telemetry.seq_arm.load(Ordering::Relaxed) >> 16).wrapping_add(1) & 0xFFFF;
        self.telemetry.seq_arm.store(rev << 16 | mask, Ordering::Relaxed);
    }

    fn rt_note_on(&mut self, channel: usize, note: u8, velocity: u8) {
        if !self.perf.playing {
            self.fade.parts &= !(1 << channel);
        }
        self.voice_pool.note_on(
            channel,
            note,
            velocity,
            &self.programs[channel],
            &self.ch_ctrl[channel],
            self.ch_sustain[channel],
            &self.ch_ctrl[channel].macros,
            self.sample_rate,
        );
        self.ch_asleep[channel] = false;
        self.ch_silent_samples[channel] = 0;
        self.telemetry.ch_activity[channel].store(10000, Ordering::Relaxed);
    }

    // ==================== DRUM MACHINE (sample-accurate, audio thread) ====================

    fn dm_clock(&self) -> DmClock {
        DmClock {
            bpm: self.bpm,
            sample_rate: self.sample_rate,
            ext: if self.ext_clock_on() { Some((self.clock_pos_ticks(), self.samples_per_tick())) } else { None },
        }
    }

    /// Drum hits go straight to the parts' voices (not through their LATCH / sequencer).
    fn dm_play(&mut self, out: &DmOut) {
        for e in out.iter() {
            let p = e.part as usize;
            if p >= NUM_CHANNELS {
                continue;
            }
            if e.vel > 0 {
                self.rt_note_on(p, e.note, e.vel);
            } else {
                let sus = self.ch_sustain[p];
                self.voice_pool.note_off(p, e.note, sus);
            }
        }
    }

    /// What starts the part's sequence: the parts of the PERFORMANCE follow the transport.
    fn trigger_mode(&self, ch: usize) -> SeqTriggerMode {
        if self.perf.has(ch) { SeqTriggerMode::Transport } else { self.programs[ch].sequence.trigger_mode }
    }

    /// The parts that the transport plays now: sequences and drums.
    fn fade_parts(&self) -> u16 {
        let take = self.takes.part().filter(|_| self.perf.cfg.enabled).map_or(0, |p| 1u16 << p);
        let seqs = take | (0..NUM_CHANNELS)
            .filter(|&c| self.ch_ctrl[c].mix.seq_enabled && self.trigger_mode(c) == SeqTriggerMode::Transport)
            .fold(0, |m, c| m | 1u16 << c);
        if self.perf.has(PERF_DRUMS as usize) || self.dm.follow_transport {
            self.dm.tracks.iter().fold(seqs, |m, t| m | 1 << t.part.min(15))
        } else {
            seqs
        }
    }

    /// After a chunk: the fade goes on; at its end the performance stops, if that is what it is for.
    fn fade_advance(&mut self, frames: usize) {
        if self.fade.step == 0.0 {
            return;
        }
        self.fade.x = (self.fade.x + self.fade.step * frames as f32).clamp(0.0, 1.0);
        if self.fade.x >= 1.0 {
            self.fade.step = 0.0;
        } else if self.fade.x <= 0.0 && self.fade.stop_at_end {
            let parts = self.fade.parts;
            self.transport(false);
            // or their releases would be heard with the next note
            for c in (0..NUM_CHANNELS).filter(|c| parts & (1 << c) != 0) {
                self.voice_pool.cut_channel(c);
            }
        }
    }

    /// Transport of the app, of the DAW or of a MIDI clock: Drum Machine and sequencers together.
    fn transport(&mut self, play: bool) {
        self.audition_stop();
        let pad = PERF_DRUMS as usize;
        if play && !self.perf.playing {
            self.fade = PerfFade::OFF;
            self.perf.start();
            self.takes.start();
        } else if !play {
            self.perf_halt();
        }
        let drums = if self.perf.has(pad) { !play || self.perf.is_on(pad) } else { self.dm.follow_transport };
        if drums && play && !self.dm_rt.playing {
            self.dm_rt.start(&self.dm, self.dm_selected);
        } else if drums && !play {
            self.dm_silence();
        }
        self.transport_seqs(play);
        if !play {
            for c in 0..NUM_CHANNELS {
                if self.perf.has(c) {
                    self.latch_release(c, 0);
                }
            }
        }
    }

    /// Stops the Drum Machine alone.
    fn dm_silence(&mut self) {
        if self.dm_rt.playing {
            let out = self.dm_rt.stop();
            self.dm_play(&out);
        }
    }

    /// A pad has gone off (or its part has just joined with the pad off): the sequence stops and the
    /// latched notes are released; what sounds ends with its own release and effects.
    fn perf_leave(&mut self, pad: usize) {
        if pad == PERF_DRUMS as usize {
            self.dm_silence();
        } else {
            if self.seq[pad].playing {
                self.seq_stop(pad);
            }
            if self.takes.part() == Some(pad as u8) {
                self.take_rest(None);
            }
            self.latch_release(pad, 0);
        }
    }

    /// Brings the performance's parts to the state of their pads. `enter`: those on may start now.
    fn perf_apply(&mut self, enter: bool) {
        for pad in 0..=PERF_DRUMS as usize {
            if self.audition.as_ref().is_some_and(|(part, _)| *part == pad) || (pad == PERF_DRUMS as usize && self.dm_own.is_some()) {
                continue;
            }
            if self.perf.silences(pad) {
                self.perf_leave(pad);
            } else if enter && self.perf.playing && self.perf.has(pad) {
                if pad == PERF_DRUMS as usize {
                    if !self.dm_rt.playing {
                        let p = if self.perf_dm_back.is_some() { self.dm_rt.pattern } else { self.dm_selected };
                        self.dm_rt.start(&self.dm, p);
                    }
                } else if self.ch_ctrl[pad].mix.seq_enabled && !self.seq[pad].playing {
                    self.seq[pad].start();
                }
            }
        }
    }

    fn perf_configure(&mut self, cfg: PerfPlay, restore: bool) {
        let before: [SeqTriggerMode; NUM_CHANNELS] = std::array::from_fn(|c| self.trigger_mode(c));
        self.perf.configure(cfg, restore);
        if !self.perf.cfg.enabled {
            self.take_rest(None);
            self.takes.stop(self.perf.ticks());
            self.takes_settle();
        }
        for c in 0..NUM_CHANNELS {
            let now = self.trigger_mode(c);
            // joined with the transport stopped, or left while its own trigger is a key nobody holds
            let orphan = match now {
                SeqTriggerMode::Transport => !self.perf.playing,
                SeqTriggerMode::Key => self.seq[c].keys == 0,
                SeqTriggerMode::Manual => false,
            };
            if now != before[c] && orphan && self.seq[c].playing {
                self.seq_stop(c);
            }
        }
        self.perf_apply(false);
    }

    fn audition_stop(&mut self) {
        self.dm_audition_stop();
        let Some((part, mut own)) = self.audition.take() else { return };
        self.seq_stop(part);
        if let Some(prog) = Arc::get_mut(&mut self.programs[part]) {
            std::mem::swap(&mut prog.sequence, &mut *own);
            self.perf_free(Some(own));
        } else {
            self.audition = Some((part, own)); // at the next chance
        }
    }

    /// Ends the drum pattern that is being heard: the Drum Machine is as it was, stopped.
    fn dm_audition_stop(&mut self) {
        if let Some(own) = self.dm_own.take() {
            self.dm_silence();
            let heard = std::mem::replace(&mut self.dm, own);
            let _ = self.dm_gc_tx.try_send(heard);
            self.dm_rt.set_config(&self.dm);
            self.dm_rt.select(self.dm_selected, false);
        }
    }

    /// Frees a sequence off the audio thread.
    fn perf_free(&self, seq: Option<Box<SeqPattern>>) {
        if let Some(q) = seq {
            let _ = self.seq_gc_tx.try_send(q);
        }
    }

    fn perf_drop_seq(&mut self, part: usize) {
        let old = self.perf_seq[part].take().map(|(q, _)| q);
        self.perf_free(old);
    }

    /// The waiting sequence takes the place of the part's, from step 1.
    fn perf_take_seq(&mut self, part: usize) {
        let Some(prog) = Arc::get_mut(&mut self.programs[part]) else { return };
        let Some((mut seq, once)) = self.perf_seq[part].take() else { return };
        std::mem::swap(&mut prog.sequence, &mut *seq);
        if once.is_some() && self.perf_once[part].is_none() {
            self.perf_back[part] = Some(seq);
        } else {
            self.perf_free(Some(seq)); // the one before it, or a single time cut short
        }
        if once.is_none() {
            let back = self.perf_back[part].take();
            self.perf_free(back);
            self.perf_leave_after &= !(1 << part);
        }
        self.perf_once[part] = once;
        self.perf_resume &= !(1 << part);
        if self.seq[part].playing {
            self.seq_release(part);
            self.seq[part].start();
        }
    }

    /// The single time is over: the part's own sequence comes back, on the next bar if `resume`.
    fn perf_end_once(&mut self, part: usize, resume: bool) {
        if self.perf_once[part].is_none() {
            return;
        }
        let Some(prog) = Arc::get_mut(&mut self.programs[part]) else { return };
        let mut back = self.perf_back[part].take();
        if let Some(b) = &mut back {
            std::mem::swap(&mut prog.sequence, &mut **b);
        }
        self.perf_free(back);
        self.perf_once[part] = None;
        let bit = 1u32 << part;
        let leaves = self.perf_leave_after & bit != 0;
        self.perf_leave_after &= !bit;
        if leaves {
            self.perf.cfg.on &= !bit;
        }
        if self.seq[part].playing {
            self.seq_stop(part);
            if resume && !leaves {
                if self.perf.playing {
                    self.perf_resume |= bit;
                } else {
                    self.seq[part].start();
                }
            }
        }
    }

    /// A sequence launched on a pad that is off (or going off) brings it in; `once`: for that time only.
    fn perf_bring_in(&mut self, pad: usize, once: bool) {
        let bit = 1u32 << pad;
        if !once {
            self.perf_leave_after &= !bit;
        }
        let on = self.perf.is_on(pad);
        if !self.perf.has(pad) || on != (self.perf.pending & bit != 0) {
            return; // not in the performance, or on at the next change already
        }
        if once && !on {
            self.perf_leave_after |= bit;
        }
        if self.perf.waits() {
            self.perf.pending ^= bit;
        } else {
            self.perf.cfg.on |= bit;
            self.perf.pending &= !bit;
            self.perf_apply(true);
        }
    }

    fn perf_cancel(&mut self, pad: usize) {
        let bit = 1u32 << pad;
        let entering = self.perf_leave_after & bit != 0 && !self.perf.is_on(pad);
        if pad == PERF_DRUMS as usize {
            self.perf_dm = None;
        } else if pad < NUM_CHANNELS {
            if self.perf_seq[pad].is_some() {
                self.perf_drop_seq(pad);
            } else {
                self.perf_end_once(pad, true);
            }
        }
        if entering {
            self.perf.pending &= !bit;
            self.perf_leave_after &= !bit;
        }
    }

    /// Everything that was waiting for the change, but the pads.
    fn perf_take_waiting(&mut self) {
        for part in 0..NUM_CHANNELS {
            if self.perf_seq[part].is_some() {
                self.perf_take_seq(part);
            }
        }
        if let Some((p, once)) = self.perf_dm.take() {
            if once {
                self.perf_dm_back.get_or_insert(self.dm_selected);
            } else {
                self.dm_selected = p;
                self.perf_dm_back = None;
            }
            self.dm_rt.select(p, false);
        }
    }

    /// The transport stops: what was waiting is taken for the next start, single times are over.
    fn perf_halt(&mut self) {
        if self.perf.playing {
            self.take_rest(None);
            self.takes.stop(self.perf.ticks());
        }
        self.takes_settle();
        self.perf.stop();
        (self.fade.step, self.fade.stop_bars, self.fade.stop_at_end) = (0.0, 0, false);
        for part in 0..NUM_CHANNELS {
            self.perf_end_once(part, false);
            if matches!(self.perf_seq[part], Some((_, Some(_)))) {
                self.perf_drop_seq(part);
            }
        }
        (self.perf_resume, self.perf_leave_after) = (0, 0);
        self.perf_dm = self.perf_dm.filter(|(_, once)| !once);
        if let Some(p) = self.perf_dm_back.take() {
            self.dm_rt.select(p, false);
        }
        self.perf_take_waiting();
    }

    fn perf_process_due(&mut self) {
        // a sequence played a single time, now at the step after its last
        for c in 0..NUM_CHANNELS {
            if self.perf_once[c].is_some() && self.seq[c].playing && self.seq[c].to_next < 0.5 {
                let q = &self.programs[c].sequence;
                let len = q.length.max(1) as u64;
                let pass = if q.direction == SeqDirection::PingPong { (2 * len).saturating_sub(2).max(1) } else { len };
                if self.seq[c].count >= pass {
                    self.perf_end_once(c, true);
                }
            }
        }
        if !self.perf.playing {
            return;
        }
        let change = self.perf.process_due(&self.dm_clock());
        if self.perf.on_bar && self.fade.stop_bars > 0 {
            self.fade.stop_bars -= 1;
            if self.fade.stop_bars == 0 {
                self.transport(false);
                return;
            }
        }
        if self.perf.on_bar {
            if let Some(p) = self.perf_dm_back.take() {
                self.dm_rt.select(p, false);
                let bit = 1u32 << PERF_DRUMS;
                if self.perf_leave_after & bit != 0 {
                    self.perf_leave_after &= !bit;
                    self.perf.cfg.on &= !bit;
                    self.dm_silence();
                }
            }
            let again = std::mem::take(&mut self.perf_resume);
            for c in (0..NUM_CHANNELS).filter(|c| again & (1 << c) != 0) {
                if !self.perf.silences(c) && self.ch_ctrl[c].mix.seq_enabled && !self.seq[c].playing {
                    self.seq[c].start();
                }
            }
        }
        if change {
            self.perf_take_waiting();
            self.perf_apply(true);
        }
        if self.perf.stepped && self.perf.cfg.enabled {
            if change {
                self.takes_settle();
            }
            let now = self.perf.ticks();
            let was = self.takes.part();
            if (change && self.takes.change(now)) | self.takes.sixteenth(now, self.perf.on_bar) {
                self.take_rest(was);
            }
        }
    }

    /// The takes that were waiting for the change are on.
    fn takes_settle(&mut self) {
        let was = self.takes.part();
        if let Some((old, rest)) = self.takes.settle(self.perf.ticks()) {
            if rest {
                self.take_rest(was);
            }
            let _ = self.take_gc_tx.try_send(old);
        }
    }

    fn takes_process_due(&mut self) {
        if !self.perf.playing || !self.perf.cfg.enabled {
            return;
        }
        let now = self.perf.ticks() + 0.5 / self.perf.frames_per_tick();
        while let Some(what) = self.takes.due(now) {
            match what {
                Do::Rest(part) => self.take_rest(Some(part)),
                Do::Event(part, what) => self.take_play(part as usize, what),
            }
        }
    }

    fn take_frames_to_event(&self) -> usize {
        if !self.perf.playing || !self.perf.cfg.enabled {
            return usize::MAX;
        }
        // further than the 16th now playing it is asked again there, with its tempo
        self.takes.next_at().map_or(usize::MAX, |at| ((at - self.perf.ticks()) * self.perf.frames_per_tick()).ceil().max(1.0) as usize)
    }

    fn take_play(&mut self, part: usize, what: What) {
        let ctrl = &mut self.ch_ctrl[part];
        match what {
            What::On(note, vel) => {
                self.takes.held |= 1u128 << note;
                self.latch_note_on(part, note, vel);
            }
            What::Off(note) => self.take_note_off(part, note),
            What::Bend(v) => (ctrl.pitch_bend, self.takes.moved[0]) = (v, Some(v)),
            What::Wheel(v) => (ctrl.mod_wheel, self.takes.moved[1]) = (v, Some(v)),
            What::Pressure(v) => (ctrl.aftertouch, self.takes.moved[2]) = (v, Some(v)),
            What::Pedal(down) => {
                self.takes.pedal = down;
                self.pedals(part);
            }
            What::Preset(_) => {} // the control thread has been told
        }
    }

    /// The end of a note of the take: not if a hand holds it too.
    fn take_note_off(&mut self, part: usize, note: u8) {
        let bit = 1u128 << note;
        if self.takes.held & bit != 0 {
            self.takes.held &= !bit;
            if self.takes.hand[part] & bit == 0 {
                self.note_off_in(part, note);
            }
        }
    }

    /// Nothing of the take goes on sounding. `part`: the one it played, `None` = the one it plays.
    fn take_rest(&mut self, part: Option<u8>) {
        let Some(part) = part.or(self.takes.part()).map(|p| p as usize) else { return };
        while self.takes.held != 0 {
            self.take_note_off(part, self.takes.held.trailing_zeros() as u8);
        }
        if std::mem::take(&mut self.takes.pedal) {
            self.pedals(part);
        }
        // back at rest, unless a hand has moved them since
        let moved = std::mem::take(&mut self.takes.moved);
        let ctrl = &mut self.ch_ctrl[part];
        for (now, left) in [&mut ctrl.pitch_bend, &mut ctrl.mod_wheel, &mut ctrl.aftertouch].into_iter().zip(moved) {
            if left == Some(*now) {
                *now = 0.0;
            }
        }
    }

    /// The pedal is down if the hands or the take have it down.
    fn pedals(&mut self, ch: usize) {
        let down = self.takes.hand_pedal & (1 << ch) != 0 || (self.takes.pedal && self.takes.part() == Some(ch as u8));
        self.ch_sustain[ch] = down;
        if !down {
            self.voice_pool.release_sustain(ch);
        }
    }

    fn hand_on(&mut self, ch: usize, note: u8, velocity: u8) {
        let note = note.min(127);
        self.takes.hand[ch] |= 1u128 << note;
        let was = self.takes.part();
        if self.takes.played(ch, self.perf.ticks(), What::On(note, velocity)) {
            self.take_rest(was);
        }
        self.latch_note_on(ch, note, velocity);
    }

    /// A key let go: its sound ends, if the take doesn't hold the same note.
    fn hand_off(&mut self, ch: usize, note: u8) {
        if ch >= NUM_CHANNELS {
            return;
        }
        let note = note.min(127);
        self.takes.hand[ch] &= !(1u128 << note);
        self.takes.played(ch, self.perf.ticks(), What::Off(note));
        if self.takes.part() != Some(ch as u8) || self.takes.held & (1u128 << note) == 0 {
            self.note_off_in(ch, note);
        }
    }

    /// Sequencers in Transport trigger mode (SEQ armed) start / stop with the transport.
    fn transport_seqs(&mut self, play: bool) {
        for c in 0..NUM_CHANNELS {
            if self.trigger_mode(c) != SeqTriggerMode::Transport || !self.ch_ctrl[c].mix.seq_enabled {
                continue;
            }
            if play && self.perf.silences(c) {
                continue;
            }
            if play {
                if !self.seq[c].playing {
                    self.seq[c].start();
                }
            } else {
                self.seq_stop(c);
            }
        }
    }

    /// PLAY and STOP of the Drum Machine are those of the sequencers too.
    fn dm_leads(&self) -> bool {
        self.dm.follow_transport && (self.dm.lead_seqs || self.perf.cfg.enabled)
    }

    /// Drum PLAY: with TRANSPORT and +SEQ on it is the transport, the Transport sequencers start with it
    /// on the same downbeat.
    fn dm_start(&mut self) {
        self.audition_stop();
        self.dm_rt.start(&self.dm, self.dm_selected);
        self.perf.cfg.on |= 1 << PERF_DRUMS; // started from its own page: its pad is on
        if self.dm_leads() {
            self.fade = PerfFade::OFF;
            self.perf.start();
            self.takes.start();
            for c in 0..NUM_CHANNELS {
                if self.seq[c].playing && self.trigger_mode(c) == SeqTriggerMode::Transport {
                    self.seq_stop(c); // restart from step 1 with the drums
                }
            }
            self.transport_seqs(true);
        }
    }

    /// Drum STOP (also the end of a STOP@END): with TRANSPORT and +SEQ on the Transport sequencers stop.
    fn dm_stop_now(&mut self) {
        let out = self.dm_rt.stop();
        self.dm_play(&out);
        if self.dm_leads() {
            self.perf_halt();
            self.transport_seqs(false);
        }
    }

    fn dm_process_due(&mut self) {
        if !self.dm_rt.playing && self.dm_rt.frames_to_event() == usize::MAX {
            return;
        }
        let was_playing = self.dm_rt.playing;
        self.dm_rt.density = if self.perf.has(PERF_DRUMS as usize) {
            self.telemetry.perf_drum_density.load(Ordering::Relaxed) as f32 / 1000.0
        } else {
            1.0
        };
        self.dm_rt.fills = if self.perf.has(PERF_DRUMS as usize) { self.perf.cfg.fills } else { Default::default() };
        let clk = self.dm_clock();
        let out = self.dm_rt.process_due(&self.dm, &clk);
        if !out.is_empty() {
            self.dm_play(&out);
        }
        // STOP@END reached the bar end: the transport stops with it
        if was_playing && !self.dm_rt.playing && self.dm_leads() {
            self.perf_halt();
            self.transport_seqs(false);
        }
    }

    fn dm_publish(&self) {
        let t = &self.telemetry;
        let rt = &self.dm_rt;
        t.dm_playing.store(rt.playing && self.dm_own.is_none(), Ordering::Relaxed);
        t.dm_step.store(rt.bar_step(), Ordering::Relaxed);
        t.dm_pattern.store(rt.pattern, Ordering::Relaxed);
        t.dm_pending.store(rt.pending.unwrap_or(255), Ordering::Relaxed);
        t.dm_fill.store(
            match rt.fill {
                FillState::Off => 0,
                FillState::Armed => 1,
                FillState::Active => 2,
            },
            Ordering::Relaxed,
        );
        t.dm_stop_pending.store(rt.stop_pending, Ordering::Relaxed);
        t.dm_chain_pos.store(rt.chain_pos, Ordering::Relaxed);
        t.dm_bars.store(rt.bars as u32, Ordering::Relaxed);
        for i in 0..DM_TRACKS {
            t.dm_track_step[i].store(rt.track_step(&self.dm, i), Ordering::Relaxed);
        }
    }

    // ==================== STEP SEQUENCER (sample-accurate, audio thread) ====================

    /// MIDI clock drives the sequencers: SEQ CLOCK on AUTO and pulses seen in the last 1/4 s.
    fn ext_clock_on(&self) -> bool {
        self.telemetry.seq_clock_mode.load(Ordering::Relaxed) == 0
            && self.samples_since_tick < self.sample_rate as f64 * 0.25
    }

    fn samples_per_tick(&self) -> f64 {
        60.0 / (self.bpm.clamp(20.0, 400.0) as f64 * 24.0) * self.sample_rate as f64
    }

    /// Clock position now, in ticks (the pulses counted plus the part of the next one elapsed).
    fn clock_pos_ticks(&self) -> f64 {
        self.clock_ticks as f64 + (self.samples_since_tick / self.samples_per_tick()).min(1.0)
    }

    /// Ends the notes a channel's sequencer is holding.
    fn seq_release(&mut self, ch: usize) {
        let rt = self.seq[ch];
        let sus = self.ch_sustain[ch];
        for &n in &rt.held[..rt.held_n] {
            self.voice_pool.note_off(ch, n, sus);
        }
        self.seq[ch].held_n = 0;
        self.seq[ch].off_in = -1.0;
        self.seq[ch].tie_left = 0;
    }

    fn seq_stop(&mut self, ch: usize) {
        self.seq_release(ch);
        self.seq[ch].playing = false;
        self.telemetry.seq_step[ch].store(SEQ_STEP_STOPPED, Ordering::Relaxed);
    }

    /// A note off from MIDI: held by the part's LATCH, to the sequencer or to the voices.
    fn note_off_in(&mut self, channel: usize, note: u8) {
        if channel < NUM_CHANNELS && self.ch_ctrl[channel].mix.latch {
            // latched: the key release is ignored (released by FIFO / LATCH off)
            if !self.latched[channel].0[..self.latched[channel].1].contains(&note) {
                self.route_note_off(channel, note);
            }
        } else if channel < NUM_CHANNELS && self.seq[channel].keys & (1u128 << note.min(127)) != 0 {
            // its note on went to the sequencer
            self.seq_key_off(channel, note);
        } else if channel < NUM_CHANNELS {
            let sus = self.ch_sustain[channel];
            self.voice_pool.note_off(channel, note, sus);
        }
    }

    /// Plays KEYBOARD SPLIT results on their parts, through the parts' own LATCH / sequencer.
    fn play_split(&mut self, acts: &SplitActions) {
        for &(parts, note, vel) in acts.iter() {
            for p in 0..NUM_CHANNELS {
                if parts & (1 << p) == 0 {
                    continue;
                }
                if vel > 0 {
                    self.hand_on(p, note, vel);
                } else {
                    self.hand_off(p, note);
                }
            }
        }
    }

    fn publish_split_latch(&self) {
        for i in 0..MAX_SPLITS {
            self.telemetry.split_latch_on[i].store(self.split_rt.latch_on[i], Ordering::Relaxed);
        }
    }

    /// Note on, through LATCH when it is on.
    fn latch_note_on(&mut self, ch: usize, note: u8, velocity: u8) {
        if self.perf.silences(ch) && self.telemetry.perf_solo_played.load(Ordering::Relaxed) & (1 << ch) == 0 {
            return;
        }
        let mix = self.ch_ctrl[ch].mix;
        if !mix.latch {
            self.route_note_on(ch, note, velocity);
            return;
        }
        let hold = mix.latch_hold.clamp(1, 6) as usize;
        let (mut list, mut n) = self.latched[ch];
        if let Some(pos) = list[..n].iter().position(|&x| x == note) {
            // played again: retrigger, now the newest
            list.copy_within(pos + 1..n, pos);
            n -= 1;
            self.route_note_off(ch, note);
        } else if n >= hold {
            if mix.latch_mode == crate::voice_engine::LatchMode::Block {
                return;
            }
            let oldest = list[0];
            list.copy_within(1..n, 0);
            n -= 1;
            self.route_note_off(ch, oldest);
        }
        list[n] = note;
        n += 1;
        self.latched[ch] = (list, n);
        self.route_note_on(ch, note, velocity);
    }

    /// Releases latched notes, oldest first, until `keep` remain.
    fn latch_release(&mut self, ch: usize, keep: usize) {
        let (mut list, mut n) = self.latched[ch];
        while n > keep {
            let oldest = list[0];
            list.copy_within(1..n, 0);
            n -= 1;
            self.route_note_off(ch, oldest);
        }
        self.latched[ch] = (list, n);
    }

    /// A note on / off as received: to the sequencer when it takes the notes, else to the voices.
    fn route_note_on(&mut self, ch: usize, note: u8, velocity: u8) {
        if self.seq_takes_notes(ch) {
            self.seq_key_on(ch, note);
        } else {
            self.rt_note_on(ch, note, velocity);
        }
    }

    fn route_note_off(&mut self, ch: usize, note: u8) {
        if self.seq[ch].keys & (1u128 << note.min(127)) != 0 {
            self.seq_key_off(ch, note);
        } else {
            let sus = self.ch_sustain[ch];
            self.voice_pool.note_off(ch, note, sus);
        }
    }

    /// Notes go to the sequencer (not to the voices) when: TRIGGER KEY and the sequencer is
    /// enabled (SEQ button), or KEY FOLLOW while the sequence is playing. Otherwise they play.
    fn seq_takes_notes(&self, ch: usize) -> bool {
        let s = &self.programs[ch].sequence;
        (self.trigger_mode(ch) == SeqTriggerMode::Key && self.ch_ctrl[ch].mix.seq_enabled)
            || (s.key_mode == SeqKeyMode::Follow && self.seq[ch].playing)
    }

    /// A note received on a channel whose sequence takes notes (Key trigger / Follow).
    fn seq_key_on(&mut self, ch: usize, note: u8) {
        let note = note.min(127);
        let (mode, key_mode, root) = {
            let s = &self.programs[ch].sequence;
            (self.trigger_mode(ch), s.key_mode, s.root_note)
        };
        let rt = &mut self.seq[ch];
        rt.keys |= 1u128 << note;
        if key_mode == SeqKeyMode::Follow {
            rt.key_transpose = note as i32 - root as i32;
        }
        if mode == SeqTriggerMode::Key && !rt.playing {
            rt.start();
        }
    }

    fn seq_key_off(&mut self, ch: usize, note: u8) {
        let note = note.min(127);
        let mode = self.trigger_mode(ch);
        self.seq[ch].keys &= !(1u128 << note);
        if mode == SeqTriggerMode::Key && self.seq[ch].keys == 0 {
            self.seq_stop(ch);
        }
    }

    /// Frames until the next sequencer event (a step or a note end) on any playing channel.
    fn seq_frames_to_event(&self) -> usize {
        let mut best = usize::MAX;
        for rt in &self.seq {
            if !rt.playing {
                continue;
            }
            best = best.min(rt.to_next.max(0.0).ceil() as usize);
            if rt.off_in >= 0.0 {
                best = best.min(rt.off_in.ceil() as usize);
            }
        }
        best
    }

    /// Plays the events that are due now (called at the start of every rendered chunk).
    fn seq_process_due(&mut self) {
        for ch in 0..NUM_CHANNELS {
            if !self.seq[ch].playing {
                continue;
            }
            if self.seq[ch].off_in >= 0.0 && self.seq[ch].off_in < 0.5 {
                self.seq_release(ch);
            }
            if self.seq[ch].to_next < 0.5 {
                self.seq_play_step(ch);
            }
        }
    }

    fn seq_play_step(&mut self, ch: usize) {
        let prog = Arc::clone(&self.programs[ch]);
        let pat = &prog.sequence;
        let len = (pat.length as usize).clamp(1, SEQ_MAX_STEPS);
        let idx = self.seq[ch].advance(pat.direction, len);
        let mut dur = pat.step_samples(self.bpm, self.sample_rate, self.seq[ch].count);
        if self.seq[ch].count == 0 {
            self.seq[ch].start_tick = self.clock_pos_ticks();
        }
        self.seq[ch].count += 1;
        if self.ext_clock_on() {
            // locked to MIDI clock: the next step starts where the clock grid puts it
            let next_at = self.seq[ch].start_tick + pat.step_start_ticks(self.seq[ch].count);
            let to_next = ((next_at - self.clock_pos_ticks()) * self.samples_per_tick()).max(1.0);
            dur = to_next;
            self.seq[ch].to_next = to_next;
        } else {
            self.seq[ch].to_next += dur;
        }
        self.telemetry.seq_step[ch].store(idx as u8, Ordering::Relaxed);

        // A step covered by a tie: the tied notes go on, this step doesn't play
        if self.seq[ch].tie_left > 0 {
            self.seq[ch].tie_left -= 1;
            return;
        }

        // Notes still held come from a tied step: the same pitch carries on, others end after
        // the new notes start (legato).
        let prev = self.seq[ch];
        let mut held = [0u8; SEQ_MAX_NOTES];
        let mut held_n = 0usize;
        let mut off_in = -1.0;
        let mut tie_left = 0u8;
        if let Some(step) = pat.steps.get(idx) {
            let mut density = self.telemetry.seq_density.load(Ordering::Relaxed) as f32 / 1000.0;
            if self.perf.has(ch) {
                density *= self.ch_ctrl[ch].mix.seq_density.clamp(0.0, 1.0);
            }
            let plays = step.active
                && pat.density_keeps(idx, density)
                && (step.probability >= 100
                    || self.seq[ch].rand() * 100.0 < step.probability as f32);
            if plays {
                for (k, v) in step.params.iter().enumerate() {
                    self.ch_ctrl[ch].seq_params[k] = *v as f32 / 127.0;
                }
                let vel = if step.accent {
                    step.velocity.saturating_add(20).min(127)
                } else {
                    step.velocity
                }
                .max(1);
                let key_shift = if pat.key_mode == SeqKeyMode::Follow {
                    self.seq[ch].key_transpose
                } else {
                    0
                };
                for &n in step.notes.iter().take(SEQ_MAX_NOTES) {
                    let note = (n as i32 + pat.transpose as i32 + key_shift).clamp(0, 127) as u8;
                    if held[..held_n].contains(&note) {
                        continue;
                    }
                    if !prev.held[..prev.held_n].contains(&note) {
                        self.rt_note_on(ch, note, vel);
                    }
                    held[held_n] = note;
                    held_n += 1;
                }
                let tie_len = step.tie_len();
                tie_left = tie_len.saturating_sub(1);
                off_in = if tie_len > 0 {
                    -1.0
                } else {
                    (dur * step.gate.clamp(1, 100) as f64 / 100.0)
                        .max(self.sample_rate as f64 * 0.004)
                };
            }
        }
        let sus = self.ch_sustain[ch];
        for &n in &prev.held[..prev.held_n] {
            if !held[..held_n].contains(&n) {
                self.voice_pool.note_off(ch, n, sus);
            }
        }
        self.seq[ch].held = held;
        self.seq[ch].held_n = held_n;
        self.seq[ch].off_in = off_in;
        self.seq[ch].tie_left = tie_left;
    }

    /// Moves every playing sequencer's clock forward by `frames`.
    fn seq_advance(&mut self, frames: usize) {
        let f = frames as f64;
        if self.samples_since_tick < f64::MAX / 2.0 {
            self.samples_since_tick += f;
        }
        for rt in &mut self.seq {
            if !rt.playing {
                continue;
            }
            rt.to_next -= f;
            if rt.off_in >= 0.0 {
                rt.off_in = (rt.off_in - f).max(0.0);
            }
        }
    }

    /// The parts that SOLO lets through: that of the PERFORMANCE page, else the mixer's.
    fn heard(&self) -> u16 {
        let solo = self.telemetry.perf_solo_parts.load(Ordering::Relaxed);
        if solo & (1 << PERF_DRUMS) != 0 {
            return self.dm.tracks.iter().fold(solo as u16, |m, t| m | 1 << t.part.min(15));
        }
        if solo != 0 {
            return solo as u16;
        }
        match self.ch_ctrl.iter().enumerate().filter(|(_, c)| c.mix.solo).fold(0, |m, (i, _)| m | 1u16 << i) {
            0 => u16::MAX,
            m => m,
        }
    }

    /// Renders up to `MAX_CHUNK_FRAMES` frames using multi-core voice shards + idle-sleeping FX/channels.
    fn render_chunk(
        &mut self,
        out_chunk: &mut [f32],
        frames: usize,
        num_hw: usize,
        heard: u16,
        idle_sleep: bool,
        ch_peaks: &mut [f32; NUM_CHANNELS],
        bus_peaks_l: &mut [f32; NUM_STEREO_BUSES],
        bus_peaks_r: &mut [f32; NUM_STEREO_BUSES],
        over: &mut [f32],
    ) -> u8 {
        // 1. MULTI-CORE VOICE RENDERING
        let shard_count = self.voice_pool.shard_count();
        let mut active_shards_mask: u16 = 0;
        let mut active_shard_count: usize = 0;
        for s in 0..shard_count {
            if self.voice_pool.shard_has_active(s) {
                active_shards_mask |= 1u16 << s;
                active_shard_count += 1;
            }
        }

        let mut voice_ch_mask: u16 = 0;
        if active_shard_count > 0 {
            let ctx = BlockRenderCtx {
                frames,
                bpm: self.bpm,
                sample_rate: self.sample_rate,
                ch_ctrl: self.ch_ctrl,
            };

            if active_shard_count == 1 || self.workers.is_empty() {
                // Single active shard (or 1-core mode): render inline with zero thread wake-up overhead
                for s in 0..shard_count {
                    if (active_shards_mask & (1u16 << s)) != 0 {
                        if let Some(shard) = self.voice_pool.shard_mut(s) {
                            shard.render_chunk(&self.programs, &ctx);
                            voice_ch_mask |= shard.active_ch_mask;
                        }
                    }
                }
            } else {
                // Parallel dispatch across persistent real-time worker threads!
                let mut dispatched = [false; 16];
                for s in 1..shard_count {
                    if (active_shards_mask & (1u16 << s)) != 0 {
                        if let Some(shard) = self.voice_pool.take_shard(s) {
                            if let Some(ref tx) = self.workers[s - 1].req_tx {
                                let job = WorkerJob {
                                    shard,
                                    programs: self.programs.clone(),
                                    ctx,
                                };
                                match tx.send(job) {
                                    Ok(()) => {
                                        dispatched[s] = true;
                                    }
                                    Err(send_err) => {
                                        // Unlikely fallback if worker exited
                                        self.voice_pool.put_shard(s, send_err.0.shard);
                                    }
                                }
                            } else {
                                self.voice_pool.put_shard(s, shard);
                            }
                        }
                    }
                }

                // Render shard 0 concurrently on the audio callback thread
                if (active_shards_mask & 1u16) != 0 {
                    if let Some(shard0) = self.voice_pool.shard_mut(0) {
                        shard0.render_chunk(&self.programs, &ctx);
                        voice_ch_mask |= shard0.active_ch_mask;
                    }
                }

                // Collect parallel worker shards back
                for s in 1..shard_count {
                    if dispatched[s] {
                        if let Ok(shard) = self.workers[s - 1].res_rx.recv() {
                            voice_ch_mask |= shard.active_ch_mask;
                            self.voice_pool.put_shard(s, shard);
                        }
                    }
                }
            }

            // Sum active channels from all active shards into self.ch_accum_buf
            if voice_ch_mask != 0 {
                for c in 0..NUM_CHANNELS {
                    if (voice_ch_mask & (1u16 << c)) != 0 {
                        let base = c * MAX_CHUNK_FRAMES;
                        self.ch_accum_buf[base..base + frames].fill((0.0, 0.0));
                    }
                }
                for s in 0..shard_count {
                    if (active_shards_mask & (1u16 << s)) != 0 {
                        if let Some(shard) = self.voice_pool.shard_ref(s) {
                            let smask = shard.active_ch_mask;
                            for c in 0..NUM_CHANNELS {
                                if (smask & (1u16 << c)) != 0 {
                                    let base = c * MAX_CHUNK_FRAMES;
                                    let dst = &mut self.ch_accum_buf[base..base + frames];
                                    let src = &shard.ch_buf[base..base + frames];
                                    for i in 0..frames {
                                        dst[i].0 += src[i].0;
                                        dst[i].1 += src[i].1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. PER-CHANNEL INSERT FX, CONTROL-RATE MOD MATRIX, PAN & BUS ROUTING (WITH IDLE SLEEP)
        let mut bus_active_mask: u8 = 0;
        let mut any_dly_in = false;
        let mut any_rev_in = false;
        let mut awake_ch_count: u8 = 0;

        let sr = self.sample_rate;
        let dt_ctrl = 32.0 / sr;
        let fading = self.fade.x < 1.0 || self.fade.step != 0.0;
        if fading && self.perf.playing {
            self.fade.parts = self.fade_parts();
        }
        let fade = self.fade;

        for c in 0..NUM_CHANNELS {
            let has_voice = (voice_ch_mask & (1u16 << c)) != 0;
            if has_voice {
                self.ch_asleep[c] = false;
                self.ch_silent_samples[c] = 0;
            }
            let lim_was_running = std::mem::replace(&mut self.limiters[c].running, false);

            let mix = self.ch_ctrl[c].mix;
            if mix.mute || heard & (1 << c) == 0 {
                continue;
            }

            let fx_cfg = self.programs[c].fx;
            let fx1_on = fx_cfg.slot1.enabled && fx_cfg.slot1.fx_type != InsertFxType::Off;
            let fx2_on = fx_cfg.slot2.enabled && fx_cfg.slot2.fx_type != InsertFxType::Off;

            if !has_voice {
                if !fx1_on && !fx2_on {
                    self.ch_asleep[c] = true;
                    continue;
                }
                if idle_sleep && self.ch_asleep[c] {
                    continue;
                }
            }

            awake_ch_count += 1;

            // Preset AMP + LIMITER (a channel that skipped a chunk starts with a clean delay line)
            let amp_db = fx_cfg.amp_gain_db.clamp(-24.0, 12.0);
            let amp_gain = crate::voice_engine::db_to_gain(amp_db);
            let lim_on = fx_cfg.limiter;
            let lim_ceiling = crate::voice_engine::db_to_gain(fx_cfg.limiter_ceiling_db.clamp(-24.0, 0.0));
            if !lim_was_running {
                self.limiters[c].reset();
                self.comps[c].gr_db = 0.0;
            }
            let (mut out_to, mut out_known) = ((amp_gain, 0.0), lim_was_running);
            let glide = (500.0 / sr).min(1.0);
            let [comp_amount, comp_attack, comp_release] =
                [fx_cfg.comp_amount, fx_cfg.comp_attack, fx_cfg.comp_release].map(|v| v.clamp(0.0, 1.0));
            self.limiters[c].running = true;
            let faded = fading && fade.parts & (1 << c) != 0;

            // Precompute equal-power pan ONCE per chunk
            let angle = (mix.pan.clamp(-1.0, 1.0) + 1.0) * 0.25 * std::f32::consts::PI;
            let pl = angle.cos() * 1.4142 * mix.level;
            let pr = angle.sin() * 1.4142 * mix.level;

            let (bus_idx, mono_sub) = mix.output_bus.routing_info();
            let bus_bit = 1u8 << bus_idx;
            if (bus_active_mask & bus_bit) == 0 {
                let b_base = bus_idx * MAX_CHUNK_FRAMES;
                self.bus_buf[b_base..b_base + frames].fill((0.0, 0.0));
                bus_active_mask |= bus_bit;
            }

            let ch_base = c * MAX_CHUNK_FRAMES;
            let bus_base = bus_idx * MAX_CHUNK_FRAMES;
            let mut ch_chunk_peak = 0.0f32;
            let mod_wheel = self.ch_ctrl[c].mod_wheel;
            let aftertouch = self.ch_ctrl[c].aftertouch;

            for i in 0..frames {
                // Control-rate channel LFO + ModMatrix (every 32 samples, 32x faster!)
                if self.ch_mod_counter[c] == 0 {
                    let lfo1_val = self.ch_lfo1[c].advance(
                        &self.programs[c].lfo1,
                        0.0,
                        self.ch_cached_mod[c].lfo1_rate_mul(),
                        self.bpm,
                        dt_ctrl,
                    );
                    let lfo2_val = self.ch_lfo2[c].advance(
                        &self.programs[c].lfo2,
                        0.0,
                        self.ch_cached_mod[c].lfo2_rate_mul(),
                        self.bpm,
                        dt_ctrl,
                    );
                    self.ch_cached_mod[c] = evaluate_mod_matrix(
                        &self.programs[c].mod_matrix,
                        &ModInputs {
                            velocity: 0.0,
                            key_track: 0.0,
                            mod_wheel,
                            aftertouch,
                            env1: 0.0,
                            env2: 0.0,
                            env3: 0.0,
                            lfo1: lfo1_val,
                            lfo2: lfo2_val,
                            macros: &self.ch_ctrl[c].macros,
                            seq: &self.ch_ctrl[c].seq_params,
                            seq_routes: &self.programs[c].sequence.p_routes,
                        },
                    );
                }
                self.ch_mod_counter[c] = (self.ch_mod_counter[c] + 1) & 31;
                let ch_mod = self.ch_cached_mod[c];
                if i == 0 || self.ch_mod_counter[c] == 1 {
                    out_to.0 = if ch_mod.amp_gain_db == 0.0 { amp_gain } else { crate::voice_engine::db_to_gain((amp_db + ch_mod.amp_gain_db).clamp(-48.0, 12.0)) };
                    out_to.1 = (comp_amount + ch_mod.comp_amount).clamp(0.0, 1.0);
                    if !std::mem::replace(&mut out_known, true) {
                        self.ch_out[c] = out_to;
                    }
                }
                let out = &mut self.ch_out[c];
                let toward = |now: f32, to: f32| if (to - now).abs() < 1e-4 { to } else { now + (to - now) * glide };
                *out = (toward(out.0, out_to.0), toward(out.1, out_to.1));
                let (gain_now, comp_now) = *out;

                let (mut fx_l, mut fx_r) = if has_voice {
                    self.ch_accum_buf[ch_base + i]
                } else {
                    (0.0, 0.0)
                };

                if fx1_on {
                    (fx_l, fx_r) = self.insert_fx1[c].process_scaled(
                        fx_l,
                        fx_r,
                        &fx_cfg.slot1,
                        ch_mod.insert_fx1_mix,
                        ch_mod.fx_scale_mul(2),
                        ch_mod.insert_fx1_param,
                        sr,
                    );
                }
                if fx2_on {
                    (fx_l, fx_r) = self.insert_fx2[c].process_scaled(
                        fx_l,
                        fx_r,
                        &fx_cfg.slot2,
                        ch_mod.insert_fx2_mix,
                        ch_mod.fx_scale_mul(3),
                        ch_mod.insert_fx2_param,
                        sr,
                    );
                }

                if comp_now > 0.0 || self.comps[c].gr_db > 1e-3 {
                    let g = self.comps[c].gain(fx_l.abs().max(fx_r.abs()), comp_now, comp_attack, comp_release, sr);
                    fx_l *= g;
                    fx_r *= g;
                }
                fx_l *= gain_now;
                fx_r *= gain_now;
                if lim_on {
                    (fx_l, fx_r) = self.limiters[c].process(fx_l, fx_r, lim_ceiling);
                }

                if faded {
                    let g = fade.gain(i);
                    fx_l *= g;
                    fx_r *= g;
                }
                let l = fx_l * pl;
                let r = fx_r * pr;
                let pk = l.abs().max(r.abs());
                if pk > ch_chunk_peak {
                    ch_chunk_peak = pk;
                }

                match mono_sub {
                    None => {
                        self.bus_buf[bus_base + i].0 += l;
                        self.bus_buf[bus_base + i].1 += r;
                    }
                    Some(0) => {
                        self.bus_buf[bus_base + i].0 += (l + r) * 0.7071;
                    }
                    Some(_) => {
                        self.bus_buf[bus_base + i].1 += (l + r) * 0.7071;
                    }
                }

                // Master FX 1 = Reverb (send A), Master FX 2 = Chorus + Delay (send B)
                let eff_fx1 = (mix.aux_a_send + ch_mod.aux_a_send).clamp(0.0, 1.0) * ch_mod.fx_scale_mul(0);
                if eff_fx1 > 0.001 && pk > 1e-7 {
                    if !any_rev_in {
                        self.rev_in_buf[..frames].fill((0.0, 0.0));
                        any_rev_in = true;
                    }
                    self.rev_in_buf[i].0 += l * eff_fx1;
                    self.rev_in_buf[i].1 += r * eff_fx1;
                }

                let eff_fx2 = (mix.aux_b_send + ch_mod.aux_b_send).clamp(0.0, 1.0) * ch_mod.fx_scale_mul(1);
                if eff_fx2 > 0.001 && pk > 1e-7 {
                    if !any_dly_in {
                        self.dly_in_buf[..frames].fill((0.0, 0.0));
                        any_dly_in = true;
                    }
                    self.dly_in_buf[i].0 += l * eff_fx2;
                    self.dly_in_buf[i].1 += r * eff_fx2;
                }
            }

            if ch_chunk_peak > ch_peaks[c] {
                ch_peaks[c] = ch_chunk_peak;
            }

            // Idle Channel Auto-Sleep after FX tail decays below -120 dBFS
            if !has_voice && idle_sleep {
                if ch_chunk_peak < 1e-6 {
                    self.ch_silent_samples[c] =
                        self.ch_silent_samples[c].saturating_add(frames as u32);
                    let threshold = self.channel_tail_threshold(&fx_cfg);
                    if self.ch_silent_samples[c] >= threshold {
                        self.insert_fx1[c].flush_filters();
                        self.insert_fx2[c].flush_filters();
                        self.ch_asleep[c] = true;
                    }
                } else {
                    self.ch_silent_samples[c] = 0;
                }
            }
        }

        // 3. MASTER FX 2 (Chorus + Delay) & MASTER FX 1 (Reverb) WITH IDLE AUTO-SLEEP
        if any_dly_in {
            self.dly_asleep = false;
            self.dly_silent_samples = 0;
        }
        if !idle_sleep || !self.dly_asleep {
            let ret_dly = self.bus_cfg.dly_return_bus.min(NUM_STEREO_BUSES - 1);
            let bus_bit = 1u8 << ret_dly;
            if (bus_active_mask & bus_bit) == 0 {
                let b_base = ret_dly * MAX_CHUNK_FRAMES;
                self.bus_buf[b_base..b_base + frames].fill((0.0, 0.0));
                bus_active_mask |= bus_bit;
            }
            let b_base = ret_dly * MAX_CHUNK_FRAMES;
            let mut dly_pk = 0.0f32;
            for i in 0..frames {
                let (in_l, in_r) = if any_dly_in {
                    self.dly_in_buf[i]
                } else {
                    (0.0, 0.0)
                };
                let (ol, or) = self.dly.process(in_l, in_r, &self.bus_cfg);
                let pk = ol.abs().max(or.abs());
                if pk > dly_pk {
                    dly_pk = pk;
                }
                self.bus_buf[b_base + i].0 += ol;
                self.bus_buf[b_base + i].1 += or;
            }
            if !any_dly_in && idle_sleep {
                if dly_pk < 1e-6 {
                    self.dly_silent_samples =
                        self.dly_silent_samples.saturating_add(frames as u32);
                    if self.dly_silent_samples >= (sr * 2.0) as u32 {
                        self.dly_asleep = true;
                    }
                } else {
                    self.dly_silent_samples = 0;
                }
            }
        }

        if any_rev_in {
            self.rev_asleep = false;
            self.rev_silent_samples = 0;
        }
        if !idle_sleep || !self.rev_asleep {
            let ret_rev = self.bus_cfg.rev_return_bus.min(NUM_STEREO_BUSES - 1);
            let bus_bit = 1u8 << ret_rev;
            if (bus_active_mask & bus_bit) == 0 {
                let b_base = ret_rev * MAX_CHUNK_FRAMES;
                self.bus_buf[b_base..b_base + frames].fill((0.0, 0.0));
                bus_active_mask |= bus_bit;
            }
            let b_base = ret_rev * MAX_CHUNK_FRAMES;
            let mut rev_pk = 0.0f32;
            for i in 0..frames {
                let (in_l, in_r) = if any_rev_in {
                    self.rev_in_buf[i]
                } else {
                    (0.0, 0.0)
                };
                let (ol, or) = self.rev.process(in_l, in_r, &self.bus_cfg);
                let pk = ol.abs().max(or.abs());
                if pk > rev_pk {
                    rev_pk = pk;
                }
                self.bus_buf[b_base + i].0 += ol;
                self.bus_buf[b_base + i].1 += or;
            }
            if !any_rev_in && idle_sleep {
                if rev_pk < 1e-6 {
                    self.rev_silent_samples =
                        self.rev_silent_samples.saturating_add(frames as u32);
                    if self.rev_silent_samples >= (sr * 3.5) as u32 {
                        self.rev.flush_denormals();
                        self.rev_asleep = true;
                    }
                } else {
                    self.rev_silent_samples = 0;
                }
            }
        }

        // 4. FAST SILENCE EXIT OR MULTI-OUT BUS DOWNMIX + SOFT LIMITER
        if bus_active_mask == 0 {
            out_chunk.fill(0.0);
            return awake_ch_count;
        }

        if self.bus_cfg.downmix_to_main {
            for b in 1..NUM_STEREO_BUSES {
                if (bus_active_mask & (1u8 << b)) != 0
                    && b * 2 >= num_hw
                    && !self.bus_cfg.bus_mutes[b]
                {
                    if (bus_active_mask & 1u8) == 0 {
                        self.bus_buf[..frames].fill((0.0, 0.0));
                        bus_active_mask |= 1u8;
                    }
                    let g = self.bus_cfg.bus_gains[b];
                    let src_base = b * MAX_CHUNK_FRAMES;
                    for i in 0..frames {
                        let (sl, sr_v) = self.bus_buf[src_base + i];
                        self.bus_buf[i].0 += sl * g;
                        self.bus_buf[i].1 += sr_v * g;
                    }
                }
            }
        }

        out_chunk.fill(0.0);
        let master = self.bus_cfg.master_gain.clamp(0.0, 1.5);
        for b in 0..NUM_STEREO_BUSES {
            if (bus_active_mask & (1u8 << b)) == 0 || self.bus_cfg.bus_mutes[b] {
                continue;
            }
            let g = self.bus_cfg.bus_gains[b].clamp(0.0, 1.5) * master;
            let b_base = b * MAX_CHUNK_FRAMES;
            let out_l = b * 2;
            let out_r = b * 2 + 1;

            let mut pk_l = bus_peaks_l[b];
            let mut pk_r = bus_peaks_r[b];

            for i in 0..frames {
                let (sl, sr_v) = self.bus_buf[b_base + i];
                let bl = Self::soft_limit(sl * g);
                let br = Self::soft_limit(sr_v * g);
                if let Some([ol, or]) = over.get_mut(i * 2..i * 2 + 2) {
                    if out_r < num_hw {
                        *ol += sl * g - bl;
                        *or += sr_v * g - br;
                    } else if out_l < num_hw {
                        let m = (sl * g - bl + sr_v * g - br) * 0.5;
                        *ol += m;
                        *or += m;
                    }
                }
                let al = bl.abs();
                let ar = br.abs();
                if al > pk_l {
                    pk_l = al;
                }
                if ar > pk_r {
                    pk_r = ar;
                }
                let base = i * num_hw;
                if out_l < num_hw {
                    if out_r < num_hw {
                        out_chunk[base + out_l] = bl;
                        out_chunk[base + out_r] = br;
                    } else {
                        out_chunk[base + out_l] = (bl + br) * 0.5;
                    }
                }
            }
            bus_peaks_l[b] = pk_l;
            bus_peaks_r[b] = pk_r;
        }

        awake_ch_count
    }

    /// Renders an interleaved multi-channel f32 block with strict bounds-checked Multi-Out bus routing.
    /// `over`: see [`EngineRenderer::render_over`].
    fn render_block_f32(&mut self, output: &mut [f32], over: &mut [f32]) {
        over.fill(0.0);
        if !self.thread_ready {
            self.thread_ready = true;
            if let Some(init) = &self.thread_init {
                init();
            }
        }

        let t0 = Instant::now();
        self.drain_commands();

        let num_hw = self.hw_channels.max(1);
        let total_frames = output.len() / num_hw;
        if total_frames == 0 {
            return;
        }

        let heard = self.heard();
        let idle_sleep = self.telemetry.idle_sleep_enabled.load(Ordering::Relaxed);
        let mut ch_peaks = [0.0f32; NUM_CHANNELS];
        let mut bus_peaks_l = [0.0f32; NUM_STEREO_BUSES];
        let mut bus_peaks_r = [0.0f32; NUM_STEREO_BUSES];
        let mut max_awake_ch = 0u8;

        let mut frame_offset = 0usize;
        while frame_offset < total_frames {
            // Sequencer events land on the exact sample: the chunk ends where the next one is due.
            self.perf_process_due();
            self.seq_process_due();
            self.dm_process_due();
            self.takes_process_due();
            let mut chunk_frames = (total_frames - frame_offset).min(MAX_CHUNK_FRAMES);
            let to_event = self.seq_frames_to_event().min(self.dm_rt.frames_to_event()).min(self.perf.frames_to_event()).min(self.take_frames_to_event());
            if to_event > 0 && to_event < chunk_frames {
                chunk_frames = to_event;
            }
            let sample_start = frame_offset * num_hw;
            let sample_end = (frame_offset + chunk_frames) * num_hw;
            let awake = self.render_chunk(
                &mut output[sample_start..sample_end],
                chunk_frames,
                num_hw,
                heard,
                idle_sleep,
                &mut ch_peaks,
                &mut bus_peaks_l,
                &mut bus_peaks_r,
                over.get_mut(frame_offset * 2..).unwrap_or_default(),
            );
            if awake > max_awake_ch {
                max_awake_ch = awake;
            }
            self.seq_advance(chunk_frames);
            self.dm_rt.advance(chunk_frames);
            self.perf.advance(chunk_frames);
            self.fade_advance(chunk_frames);
            frame_offset += chunk_frames;
        }
        self.dm_publish();
        self.telemetry.perf_on.store(self.perf.cfg.on, Ordering::Relaxed);
        self.telemetry.perf_pending.store(self.perf.pending, Ordering::Relaxed);
        self.telemetry.perf_playing.store(self.perf.playing, Ordering::Relaxed);
        self.telemetry.take_state.store(self.takes.state(), Ordering::Relaxed);
        let take_pos = if self.perf.playing && self.perf.cfg.enabled { self.takes.position(self.perf.ticks()) } else { None };
        self.telemetry.take_pos.store(take_pos.unwrap_or(u32::MAX), Ordering::Relaxed);
        self.telemetry.take_waits.store(self.takes.waits(), Ordering::Relaxed);
        self.telemetry.perf_stopping.store(self.fade.stop_bars > 0 || self.fade.stop_at_end, Ordering::Relaxed);
        self.telemetry.perf_pos.store(self.perf.position(), Ordering::Relaxed);
        let waiting = self.perf_seq.iter().enumerate().fold(0u32, |m, (c, s)| m | (s.is_some() as u32) << c);
        self.telemetry.perf_seq_pending.store(waiting, Ordering::Relaxed);
        self.telemetry.perf_drum_next.store(self.perf_dm.map_or(255, |d| d.0), Ordering::Relaxed);
        for c in 0..NUM_CHANNELS {
            let once = match &self.perf_seq[c] {
                Some((_, once)) => *once,
                None => self.perf_once[c],
            };
            self.telemetry.perf_once[c].store(once.unwrap_or(255), Ordering::Relaxed);
        }
        let dm_once = match self.perf_dm {
            Some((p, once)) => once.then_some(p),
            None => self.perf_dm_back.map(|_| self.dm_rt.pattern),
        };
        self.telemetry.perf_once[NUM_CHANNELS].store(dm_once.unwrap_or(255), Ordering::Relaxed);

        // Lock-free telemetry publish
        self.telemetry.ext_clock_active.store(self.ext_clock_on(), Ordering::Relaxed);
        let elapsed_us = t0.elapsed().as_micros() as f32;
        let budget_us = ((total_frames as f32) / self.sample_rate) * 1_000_000.0;
        let cpu_pct = ((elapsed_us / budget_us.max(1.0)) * 100.0).clamp(0.0, 100.0);
        self.telemetry
            .cpu_tenths
            .store((cpu_pct * 10.0) as u32, Ordering::Relaxed);
        self.telemetry
            .active_voices
            .store(self.voice_pool.active_count(), Ordering::Relaxed);
        self.telemetry
            .awake_channels
            .store(max_awake_ch, Ordering::Relaxed);

        for c in 0..NUM_CHANNELS {
            // limiter gain reduction: fast up, slow fall (readable meter)
            let gr_now = (-20.0 * self.limiters[c].take_min_gain().max(1e-6).log10() * 100.0) as u32;
            let gr_prev = self.telemetry.ch_gr[c].load(Ordering::Relaxed);
            self.telemetry.ch_gr[c].store(gr_now.max((gr_prev * 8) / 10), Ordering::Relaxed);
            let grs = [self.insert_fx1[c].take_gr(), self.insert_fx2[c].take_gr(), self.comps[c].take_gr()];
            for (k, gr) in grs.into_iter().enumerate() {
                let slot = &self.telemetry.ch_comp_gr[c][k];
                slot.store(((gr * 100.0) as u32).max(slot.load(Ordering::Relaxed) * 8 / 10), Ordering::Relaxed);
            }
            let prev = self.telemetry.ch_peaks[c].load(Ordering::Relaxed);
            let cur = (ch_peaks[c].min(1.0) * 10000.0) as u32;
            let smoothed = cur.max((prev * 7) / 10);
            self.telemetry.ch_peaks[c].store(smoothed, Ordering::Relaxed);
        }
        for b in 0..NUM_STEREO_BUSES {
            let prev_l = self.telemetry.bus_peaks_l[b].load(Ordering::Relaxed);
            let prev_r = self.telemetry.bus_peaks_r[b].load(Ordering::Relaxed);
            let cl = (bus_peaks_l[b].min(1.0) * 10000.0) as u32;
            let cr = (bus_peaks_r[b].min(1.0) * 10000.0) as u32;
            self.telemetry.bus_peaks_l[b].store(cl.max((prev_l * 7) / 10), Ordering::Relaxed);
            self.telemetry.bus_peaks_r[b].store(cr.max((prev_r * 7) / 10), Ordering::Relaxed);
        }
    }
}

// ==================== ENGINE CORE (CONTROL PLANE) & RENDERER ====================

/// The engine without an audio device: command queue, telemetry and the control-plane copy of the
/// state. [`EngineCore::renderer`] gives what an audio thread needs to render it.
pub struct EngineCore {
    pub cmd_tx: Sender<AudioCommand>,
    pub telemetry: Arc<SharedTelemetry>,
    /// Every renderer reads this queue: only one may be alive at a time.
    cmd_rx: Receiver<AudioCommand>,
    sample_gc_tx: Sender<Arc<SampleBuffer>>,
    prog_gc_tx: Sender<Arc<ChannelProgram>>,
    /// Control-plane shadow mirror of all 16 channels & bus config for UI reads and stream restarts.
    pub shadow_channels: Mutex<[ChannelRuntime; NUM_CHANNELS]>,
    /// Each part's filter as its preset was loaded / last saved (UNDO of the OLED filter)
    pub filter_origin: Mutex<[ZPlaneParams; NUM_CHANNELS]>,
    pub shadow_bus_cfg: Mutex<BusMatrixConfig>,
    /// Last KEYBOARD SPLIT / DRUM MACHINE sent, for a new renderer
    shadow_split: Mutex<KeyboardSplit>,
    shadow_drum: Mutex<DrumPlay>,
    pub(crate) shadow_perf: Mutex<PerfConfig>,
    dm_gc_tx: Sender<Box<DrumPlay>>,
    seq_gc_tx: Sender<Box<SeqPattern>>,
    /// What a part played before the sequence now waiting, with its slot (to call it off)
    /// Sounds of the presets on the pads (`PerfPad::presets`)
    pub(crate) perf_presets: Mutex<Vec<crate::bank_manager::PerfPresetSound>>,
    /// What EDIT replaced on those pads, the last at the end
    pub(crate) perf_undo: Mutex<Vec<crate::session::PadSoundUndo>>,
    /// A stage recalled: its sounds and encoders wait for the change
    pub(crate) perf_wait: Mutex<Option<crate::session::StageWait>>,
    /// The controls as the last stage left them
    pub(crate) perf_base: Mutex<Option<crate::perf_controls::Base>>,
    /// Sounds of the parts as their preset pads put them on
    pub(crate) pad_sounds: Mutex<Vec<crate::session::PadSoundNow>>,
    pub(crate) takes: Mutex<takes::Shelf>,
    pub(crate) take_news: (Sender<takes::News>, Receiver<takes::News>),
    take_gc_tx: Sender<Box<PlayTakes>>,
    pub(crate) perf_before: Mutex<[Option<(Option<u8>, SeqPattern)>; NUM_CHANNELS]>,
    /// Last pad pressed, when, and what it did (two quick presses = a single time)
    pub(crate) perf_last: Mutex<Option<(u8, Instant, crate::session::Pressed)>>,
    /// Turns the PERFORMANCE on and off, if the host has more to do than that (`two_sides`)
    pub perf_switch: std::sync::OnceLock<Box<dyn Fn(bool) + Send + Sync>>,
    /// Dropping it ends the garbage collector thread
    gc_stop: Option<Sender<()>>,
    gc_thread: Option<thread::JoinHandle<()>>,
}

impl Drop for EngineCore {
    /// Waits for the garbage collector thread: a plugin's code can be unloaded right after.
    fn drop(&mut self) {
        self.gc_stop = None;
        if let Some(t) = self.gc_thread.take() {
            let _ = t.join();
        }
    }
}

impl EngineCore {
    pub fn new(initial_channels: [ChannelRuntime; NUM_CHANNELS], idle_sleep: bool) -> Self {
        let (cmd_tx, cmd_rx) = bounded::<AudioCommand>(2048);
        let (sample_gc_tx, sample_gc_rx) = bounded::<Arc<SampleBuffer>>(512);
        let (prog_gc_tx, prog_gc_rx) = bounded::<Arc<ChannelProgram>>(128);
        let (dm_gc_tx, dm_gc_rx) = bounded::<Box<DrumPlay>>(64);
        let (seq_gc_tx, seq_gc_rx) = bounded::<Box<SeqPattern>>(64);
        let (take_gc_tx, take_gc_rx) = bounded::<Box<PlayTakes>>(64);

        // Non-RT garbage collector thread: ensures SampleBuffer/ChannelProgram heap drops NEVER occur on the audio thread!
        let (gc_stop, gc_stop_rx) = bounded::<()>(0);
        let gc_thread = thread::spawn(move || loop {
            crossbeam_channel::select! {
                recv(gc_stop_rx) -> _ => break,
                recv(sample_gc_rx) -> msg => {
                    if msg.is_err() { break; }
                }
                recv(prog_gc_rx) -> msg => {
                    if msg.is_err() { break; }
                }
                recv(dm_gc_rx) -> msg => {
                    if msg.is_err() { break; }
                }
                recv(seq_gc_rx) -> msg => {
                    if msg.is_err() { break; }
                }
                recv(take_gc_rx) -> msg => {
                    if msg.is_err() { break; }
                }
            }
        });

        Self {
            cmd_tx,
            telemetry: Arc::new(SharedTelemetry::new(idle_sleep)),
            cmd_rx,
            sample_gc_tx,
            prog_gc_tx,
            filter_origin: Mutex::new(std::array::from_fn(|c| initial_channels[c].program.filter)),
            shadow_channels: Mutex::new(initial_channels),
            shadow_bus_cfg: Mutex::new(BusMatrixConfig::default()),
            shadow_split: Mutex::new(KeyboardSplit::default()),
            shadow_drum: Mutex::new(DrumPlay::default()),
            shadow_perf: Mutex::new(PerfConfig::default()),
            dm_gc_tx,
            seq_gc_tx,
            perf_presets: Mutex::default(),
            pad_sounds: Mutex::default(),
            takes: Mutex::default(),
            take_news: bounded(4096),
            take_gc_tx,
            perf_undo: Mutex::default(),
            perf_wait: Mutex::default(),
            perf_base: Mutex::default(),
            perf_before: Mutex::new(std::array::from_fn(|_| None)),
            perf_last: Mutex::new(None),
            perf_switch: Default::default(),
            gc_stop: Some(gc_stop),
            gc_thread: Some(gc_thread),
        }
    }

    pub fn send(&self, cmd: AudioCommand) {
        match &cmd {
            AudioCommand::SetKeyboardSplit(c) => {
                if let Ok(mut g) = self.shadow_split.lock() {
                    *g = *c;
                }
            }
            AudioCommand::SetDrumPlay(b) => {
                if let Ok(mut g) = self.shadow_drum.lock() {
                    *g = **b;
                }
            }
            _ => {}
        }
        let _ = self.cmd_tx.try_send(cmd);
    }

    /// Part the Drum Machine plays (its first track).
    pub fn performance_on(&self) -> bool {
        crate::lock_unpoisoned(&self.shadow_perf).enabled
    }

    /// The Drum Machine as the engine plays it.
    pub fn drum_play(&self) -> DrumPlay {
        *crate::lock_unpoisoned(&self.shadow_drum)
    }

    pub fn drum_part(&self) -> usize {
        (crate::lock_unpoisoned(&self.shadow_drum).tracks[0].part as usize).min(NUM_CHANNELS - 1)
    }

    /// PERFORMANCE as it is now, live state of the pads included.
    pub fn performance(&self) -> PerfConfig {
        let drum_density = self.telemetry.perf_drum_density.load(Ordering::Relaxed) as f32 / 1000.0;
        let cfg = crate::lock_unpoisoned(&self.shadow_perf).clone().with_on(self.telemetry.perf_on.load(Ordering::Relaxed));
        PerfConfig { drum_density, ..cfg }
    }

    /// `restore`: the pads take the state in `cfg` (a file opened); else only the new ones do.
    pub fn set_performance(&self, cfg: PerfConfig, restore: bool) {
        let cfg = cfg.sanitize();
        let old = self.performance().play();
        let new = cfg.play();
        let kept = if restore { 0 } else { old.members & new.members };
        if restore {
            self.telemetry.perf_drum_density.store((cfg.drum_density * 1000.0).round() as u32, Ordering::Relaxed);
        }
        // published by the renderer too, but it may not be running yet when the state is read back
        self.telemetry.perf_on.store((old.on & kept) | (new.on & !kept), Ordering::Relaxed);
        self.telemetry.rack.performance.store(cfg.enabled, Ordering::Relaxed);
        if restore || !cfg.enabled {
            self.telemetry.perf_solo.store(false, Ordering::Relaxed); // another performance, or the rack
        }
        *crate::lock_unpoisoned(&self.shadow_perf) = cfg;
        self.solo_selected();
        self.send(AudioCommand::SetPerformance { cfg: new, restore });
    }

    /// Changes what the engine doesn't need to know (the pad selected, the sequence chosen).
    pub(crate) fn edit_performance(&self, edit: impl FnOnce(&mut PerfConfig)) {
        edit(&mut crate::lock_unpoisoned(&self.shadow_perf));
        self.solo_selected();
    }

    /// SOLO goes with the pad selected. The part played from the keyboard is always heard: one plays over the other.
    pub(crate) fn solo_selected(&self) {
        let cfg = crate::lock_unpoisoned(&self.shadow_perf);
        let part = cfg.pads.get(cfg.selected as usize).and_then(|p| p.as_ref()).filter(|_| cfg.enabled && self.telemetry.perf_solo.load(Ordering::Relaxed)).map(|p| p.part);
        // not from `shadow_channels`: who calls may hold it
        let keys = self.telemetry.midi_in_parts[0].load(Ordering::Relaxed) as u32;
        let played = cfg.pads.iter().flatten().filter(|p| p.is_played(keys)).fold(0u32, |m, p| m | 1 << p.part);
        self.telemetry.perf_solo_parts.store(part.map_or(0, |p| 1 << p | played), Ordering::Relaxed);
        self.telemetry.perf_solo_played.store(part.map_or(0, |_| played), Ordering::Relaxed);
    }

    fn rt_restore(&self) -> RtRestore {
        let perf = PerfPlay { on: self.telemetry.perf_on.load(Ordering::Relaxed), ..self.performance().play() };
        RtRestore {
            perf,
            split: self.shadow_split.lock().map(|g| *g).unwrap_or_default(),
            drum: Box::new(self.shadow_drum.lock().map(|g| *g).unwrap_or_default()),
            dm_gc_tx: self.dm_gc_tx.clone(),
            seq_gc_tx: self.seq_gc_tx.clone(),
            takes: takes::Player::new(takes::to_play(&crate::lock_unpoisoned(&self.takes).takes), Some(self.telemetry.perf_stage.load(Ordering::Relaxed)).filter(|s| *s < 8), self.take_news.0.clone()),
            take_gc_tx: self.take_gc_tx.clone(),
        }
    }

    /// A renderer starting from the current state. Drop the previous one first.
    pub fn renderer(&self, cfg: RenderConfig) -> EngineRenderer {
        let initial_macros = std::array::from_fn(|c| self.telemetry.macros_of(c));
        let bpm = (self.telemetry.bpm_hundredths.load(Ordering::Relaxed) as f32) / 100.0;
        EngineRenderer {
            rt: RtDspState::new(
                self.shadow_channels.lock().unwrap().clone(),
                initial_macros,
                self.shadow_bus_cfg.lock().unwrap().clone(),
                bpm,
                cfg,
                self.cmd_rx.clone(),
                self.sample_gc_tx.clone(),
                self.prog_gc_tx.clone(),
                Arc::clone(&self.telemetry),
                self.rt_restore(),
            ),
        }
    }
}

/// The real-time side: owned by the audio thread, no allocation or lock while rendering.
pub struct EngineRenderer {
    rt: RtDspState,
}

impl EngineRenderer {
    /// Applies the pending commands and renders one interleaved block (`RenderConfig::channels`).
    pub fn render(&mut self, output: &mut [f32]) {
        self.rt.render_block_f32(output, &mut []);
    }

    /// The same, and in `over` (stereo, a pair per frame; empty: not wanted) what the soft limiter
    /// of the outputs took away, all of them together: output + `over` is the mix as it was before.
    pub fn render_over(&mut self, output: &mut [f32], over: &mut [f32]) {
        self.rt.render_block_f32(output, over);
    }
}

#[cfg(test)]
mod aux_balance_tests {
    use super::*;

    /// A centered (L = R) burst must come back centered from both master FX: same energy and
    /// the first echo at the same time on both sides (an earlier side pulls the image).
    #[test]
    fn master_fx_keep_a_centered_sound_centered() {
        let sr = 48000.0;
        let cfg = BusMatrixConfig::default();
        let mut a = AuxDelayChorus::new(sr);
        let mut b = AuxReverb::new(sr);
        let n = (sr * 3.0) as usize;
        let (mut al, mut ar, mut bl, mut br) = (0f64, 0f64, 0f64, 0f64);
        let (mut fa_l, mut fa_r) = (None, None);
        let mut seed = 1u32;
        for i in 0..n {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let x = if i < 4800 { ((seed >> 9) as f32 / 4194304.0 - 1.0) * 0.5 } else { 0.0 };
            let (l, r) = a.process(x, x, &cfg);
            al += (l * l) as f64;
            ar += (r * r) as f64;
            if fa_l.is_none() && l.abs() > 1e-3 { fa_l = Some(i); }
            if fa_r.is_none() && r.abs() > 1e-3 { fa_r = Some(i); }
            let (l, r) = b.process(x, x, &cfg);
            bl += (l * l) as f64;
            br += (r * r) as f64;
        }
        let db_a = 10.0 * (al / ar).log10();
        let db_b = 10.0 * (bl / br).log10();
        assert!(db_a.abs() < 0.15, "FX A L/R energy {db_a:.2} dB");
        assert!(db_b.abs() < 0.15, "FX B L/R energy {db_b:.2} dB");
        let gap_ms = (fa_l.unwrap() as f32 - fa_r.unwrap() as f32).abs() / sr * 1000.0;
        assert!(gap_ms < 5.0, "FX A first echo L/R gap {gap_ms:.1} ms");
    }
}

/// DRUM MACHINE playback state for the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DrumTelemetry {
    pub playing: bool,
    pub step: u8,
    pub pattern: u8,
    pub pending: Option<u8>,
    /// 0 off, 1 armed, 2 playing
    pub fill: u8,
    pub stop_pending: bool,
    pub chain_pos: u8,
    pub bars: u32,
    pub track_step: [u8; DM_TRACKS],
    /// MIDI Learn armed for this action
    pub learn_armed: Option<u8>,
}

#[cfg(test)]
mod fingerprint_tests {
    use super::*;

    fn core(name: &str) -> EngineCore {
        let dir = std::env::temp_dir().join(format!("sycore_fp_{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        let chans = crate::bank_manager::BankManager::new(dir.clone()).build_initial_channels();
        let _ = std::fs::remove_dir_all(&dir);
        let core = EngineCore::new(chans, true);
        let mut drum = crate::drum_machine::DrumConfig::default();
        drum.patterns[0].steps[0][0].on = true;
        core.send(AudioCommand::SetDrumPlay(Box::new(drum.to_play())));
        core
    }

    /// Notes on every part, bend, macros, a filter change and the drum machine.
    fn play(tx: &Sender<AudioCommand>, render: &mut dyn FnMut(&mut [f32])) -> (u64, f32) {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mut peak = 0f32;
        let mut buf = vec![0f32; 256 * 16];
        for b in 0..600usize {
            if b % 20 == 0 {
                let c = (b / 20) % 16;
                let _ = tx.send(AudioCommand::NoteOn { channel: c, note: 40 + (b / 20) as u8, velocity: 100 });
                let _ = tx.send(AudioCommand::NoteOff { channel: (c + 13) % 16, note: 37 + (b / 20) as u8 });
            }
            match b {
                100 => { let _ = tx.send(AudioCommand::SetMacroValue { index: 0, value: 0.7, channels: ALL_PARTS }); }
                150 => { let _ = tx.send(AudioCommand::PitchBend { channel: 2, value: 0.5 }); }
                200 => { let _ = tx.send(AudioCommand::DrumToggle); }
                250 => { let _ = tx.send(AudioCommand::SetChannelFilter { channel: 1, filter: ZPlaneParams::default() }); }
                500 => { let _ = tx.send(AudioCommand::DrumToggle); }
                _ => {}
            }
            buf.fill(0.0);
            render(&mut buf);
            for s in &buf {
                peak = peak.max(s.abs());
                h = (h ^ s.to_bits() as u64).wrapping_mul(0x100_0000_01b3);
            }
        }
        (h, peak)
    }

    /// The same performance gives the same samples, with one DSP thread or more. The printed
    /// value lets a refactoring be compared with the code before it (`--nocapture`).
    #[test]
    fn render_is_deterministic() {
        let run = |name: &str, dsp_threads| {
            let core = core(name);
            let cfg = RenderConfig { sample_rate: 48000.0, channels: 16, dsp_threads, thread_init: None };
            let mut r = core.renderer(cfg);
            play(&core.cmd_tx, &mut |b| r.render(b))
        };
        let (one, three) = (run("one", 1), run("three", 3));
        println!("render fingerprint: {:x}", one.0);
        assert!(one.1 > 0.01, "silent");
        assert_eq!(one, three);
    }
}

#[cfg(test)]
mod compressor_tests {
    use super::*;

    const SR: f32 = 48000.0;

    fn slot(amount: f32, attack: f32, release: f32, mix: f32) -> InsertFxSlot {
        InsertFxSlot { fx_type: InsertFxType::Compressor, enabled: true, mix, param1: amount, param2: attack, param3: release }
    }

    /// Peak of the output's last 100 ms for a second of a 220 Hz sine at `db`.
    fn level_out(s: &InsertFxSlot, db: f32) -> f32 {
        let mut fx = InsertFxProcessor::new(SR);
        let a = crate::voice_engine::db_to_gain(db);
        let mut peak = 0.0f32;
        for i in 0..48000 {
            let x = a * (i as f32 * 220.0 * TAU_F32 / SR).sin();
            let (l, r) = fx.process(x, x * 0.5, s, 0.0, 0.0, SR);
            assert!(l.is_finite() && (r - l * 0.5).abs() < 1e-6, "the stereo image moved");
            if i > 43200 {
                peak = peak.max(l.abs());
            }
        }
        20.0 * peak.log10()
    }

    #[test]
    fn it_narrows_the_dynamics() {
        for db in [6.0, -1.0, -12.0, -40.0] {
            assert!((level_out(&slot(0.0, 0.3, 0.5, 1.0), db) - db).abs() < 0.05, "amount 0 changes {db} dB");
        }
        let s = slot(0.7, 0.3, 0.5, 1.0);
        let (loud, soft) = (level_out(&s, -3.0), level_out(&s, -23.0));
        assert!(loud - soft > 4.0 && loud - soft < 9.0, "20 dB became {} dB", loud - soft); // 4:1
        assert!(level_out(&s, -50.0) > -45.0, "no make-up");
        let parallel = slot(0.7, 0.3, 0.5, 0.5);
        assert!(level_out(&parallel, -3.0) - level_out(&parallel, -23.0) > loud - soft + 2.0);
    }

    #[test]
    fn attack_and_release_follow_the_knobs() {
        // gain reduction after 5 ms of a loud sound, and 100 ms after it stops
        let run = |attack: f32, release: f32| {
            let (s, mut fx) = (slot(0.6, attack, release, 1.0), InsertFxProcessor::new(SR));
            for _ in 0..240 {
                fx.process(0.9, 0.9, &s, 0.0, 0.0, SR);
            }
            let early = fx.comp.gr_db;
            for _ in 0..24000 {
                fx.process(0.9, 0.9, &s, 0.0, 0.0, SR);
            }
            let full = fx.take_gr();
            for _ in 0..4800 {
                fx.process(0.0, 0.0, &s, 0.0, 0.0, SR);
            }
            (early / full, fx.comp.gr_db / full)
        };
        assert!(run(0.0, 0.5).0 > 0.95 && run(1.0, 0.5).0 < 0.2);
        assert!(run(0.3, 0.0).1 < 0.15 && run(0.3, 1.0).1 > 0.8);
        let mut fx = InsertFxProcessor::new(SR);
        fx.process(f32::NAN, 0.0, &slot(1.0, 0.0, 0.0, 1.0), 0.0, 0.0, SR);
        assert!(fx.process(0.5, 0.5, &slot(1.0, 0.0, 0.0, 1.0), 0.0, 0.0, SR).0.is_finite());
    }
}
