//! The engine driven by a host's clock (a DAW, through the plugin or the Universal Bridge):
//! rendering split at every MIDI event, host tempo / transport for the sequencers, and
//! [`HostInstance`], the complete engine a plugin instance owns with its saveable state.

use crate::audio_engine::{AudioCommand, EngineCore, EngineRenderer, RenderConfig};
use crate::bank_manager::{BankManager, MultiSetup};
use crate::drum_machine::{DmLearn, DrumConfig};
use crate::e4b_importer::ParsedE4bBank;
use crate::factory;
use crate::keyboard_split::KeyboardSplit;
use crate::lock_unpoisoned;
use crate::midi_parser::MidiParser;
use crate::session;
use crate::shared_file::SharedLists;
use crossbeam_channel::{bounded, RecvTimeoutError, Sender};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

// ==================== RENDERING ON THE HOST'S CLOCK ====================

/// An [`EngineRenderer`] with its interleaved output buffer.
pub struct HostRenderer {
    rt: EngineRenderer,
    channels: usize,
    scratch: Vec<f32>,
}

impl HostRenderer {
    /// `max_frames`: the longest block [`HostRenderer::render`] will be asked for.
    pub fn new(core: &EngineCore, cfg: RenderConfig, max_frames: usize) -> Self {
        let channels = cfg.channels;
        Self { rt: core.renderer(cfg), channels, scratch: vec![0.0; max_frames.max(1) * channels] }
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Renders `frames` (pending commands applied first) and returns them interleaved.
    pub fn render(&mut self, frames: usize) -> &[f32] {
        let n = (frames * self.channels).min(self.scratch.len());
        let out = &mut self.scratch[..n];
        out.fill(0.0);
        self.rt.render(out);
        out
    }
}

/// One block as the host asks for it.
#[derive(Debug, Clone, Copy)]
pub struct HostBlock {
    pub frames: usize,
    pub sample_rate: f64,
    pub playing: bool,
    pub tempo: Option<f64>,
    /// Song position at the start of the block, in quarter notes
    pub pos_beats: Option<f64>,
}

/// Follows the host's tempo and transport from block to block.
pub struct HostClock {
    last_tempo: f64,
    playing: bool,
    /// Index of the last MIDI Clock pulse sent (24 per quarter note).
    last_tick: i64,
}

impl Default for HostClock {
    fn default() -> Self {
        Self { last_tempo: 0.0, playing: false, last_tick: i64::MIN }
    }
}

/// Frame of the next MIDI Clock pulse after `last_tick`, if it falls inside the block.
fn next_tick(pos_beats: f64, tempo: f64, sr: f64, last_tick: i64, frames: usize) -> Option<(i64, usize)> {
    // a position a hair past a pulse is that pulse (host rounding): else, when it falls between two
    // blocks, neither would send it
    let k = ((pos_beats * 24.0 - 1e-6).ceil() as i64).max(last_tick.saturating_add(1));
    let beats_ahead = k as f64 / 24.0 - pos_beats;
    let frame = (beats_ahead * 60.0 / tempo * sr).round().max(0.0) as usize;
    (frame < frames).then_some((k, frame))
}

impl HostClock {
    /// Stops the sequencers if the host was playing (the host is going away).
    pub fn stop(&mut self, core: &EngineCore) {
        if self.playing {
            core.send(AudioCommand::SeqTransport { play: false });
        }
        *self = Self::default();
    }

    /// Renders one block, sample accurate: it is split at every MIDI event and clock pulse.
    /// `event(i)` gives the i-th of `num_events` events, sorted by frame, as `(frame, bytes)`;
    /// `out` receives each rendered range as interleaved samples.
    pub fn process<'e>(
        &mut self,
        core: &EngineCore,
        parser: &mut MidiParser,
        renderer: &mut HostRenderer,
        b: &HostBlock,
        num_events: usize,
        event: impl Fn(usize) -> (usize, &'e [u8]),
        mut out: impl FnMut(Range<usize>, &[f32]),
    ) {
        if let Some(tempo) = b.tempo {
            if (tempo - self.last_tempo).abs() > 0.005 {
                self.last_tempo = tempo;
                core.send(AudioCommand::SetBpm(tempo as f32));
            }
        }
        if b.playing && !self.playing {
            core.send(AudioCommand::ClockReset);
            core.send(AudioCommand::SeqTransport { play: true });
            self.last_tick = i64::MIN;
        } else if !b.playing && self.playing {
            core.send(AudioCommand::SeqTransport { play: false });
        }
        self.playing = b.playing;

        // MIDI Clock from the host position: only while playing with a known tempo and position
        let clock = match (b.playing, b.tempo, b.pos_beats) {
            (true, Some(tempo), Some(pos)) if tempo > 1.0 => Some((tempo, pos)),
            _ => None,
        };
        if let Some((_, pos)) = clock {
            // loop / locate backwards: pulses start again from the new position
            if ((pos * 24.0).floor() as i64).saturating_add(1) < self.last_tick {
                self.last_tick = i64::MIN;
            }
        }

        let frames = b.frames;
        let mut cursor = 0usize;
        let mut ev = 0usize;
        loop {
            let next_ev = if ev < num_events { event(ev).0.min(frames) } else { frames };
            let tick = clock.and_then(|(tempo, pos)| next_tick(pos, tempo, b.sample_rate, self.last_tick, frames));
            let next = next_ev.min(tick.map_or(frames, |(_, f)| f)).max(cursor);
            if next > cursor {
                out(cursor..next, renderer.render(next - cursor));
                cursor = next;
            }
            if cursor >= frames {
                break;
            }
            while ev < num_events && event(ev).0 <= cursor {
                parser.handle(event(ev).1);
                ev += 1;
            }
            if let Some((k, f)) = tick {
                if f <= cursor {
                    self.last_tick = k;
                    core.send(AudioCommand::ClockTick);
                }
            }
        }
        // events stamped past the end (bad host data) still count
        for i in ev..num_events {
            parser.handle(event(i).1);
        }
    }
}

// ==================== PLUGIN INSTANCE ====================

pub const HOST_STATE_VERSION: u32 = 1;

fn full_density() -> f32 {
    1.0
}

/// Everything a DAW project keeps of a plugin instance. Samples are stored as file paths.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostState {
    pub version: u32,
    pub multi: MultiSetup,
    #[serde(default)]
    pub split: KeyboardSplit,
    #[serde(default)]
    pub drum: DrumConfig,
    #[serde(default)]
    pub drum_learn: Vec<DmLearn>,
    #[serde(default = "full_density")]
    pub seq_density: f32,
    #[serde(default)]
    pub seq_density_cc: Option<u8>,
    #[serde(default)]
    pub seq_internal_clock: bool,
    /// Bank the Program Changes pick from
    #[serde(default)]
    pub bank_id: String,
}

/// A whole Z-16 without audio device, MIDI ports or UI. Several can live in one process; each has
/// its own parts and state, and they only read the shared banks.
pub struct HostInstance {
    pub core: Arc<EngineCore>,
    pub(crate) bank: Arc<Mutex<BankManager>>,
    /// The standalone app's folder
    pub(crate) app_dir: PathBuf,
    pub(crate) split: Mutex<KeyboardSplit>,
    pub(crate) drum: Mutex<DrumConfig>,
    /// Lists shared with the app and the other instances
    pub(crate) templates: SharedLists,
    pub(crate) seq_session: SharedLists,
    pub(crate) drum_patterns: SharedLists,
    /// The .e4b / .sf2 open in the import browser
    pub(crate) loaded_e4b: Mutex<Option<ParsedE4bBank>>,
    pc_tx: Sender<session::Control>,
    /// Last `SharedTelemetry::seq_arm` copied to the control-plane parts
    seq_arm: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl HostInstance {
    /// Factory presets on the parts, banks from the standalone app's data folder.
    pub fn new(app_dir: &Path) -> Self {
        let mut bank = factory::open_banks(app_dir);
        bank.remember_bank = false;
        let core = Arc::new(EngineCore::new(bank.build_initial_channels(), true));
        let bank = Arc::new(Mutex::new(bank));
        let (pc_tx, pc_rx) = bounded::<session::Control>(64);
        let stop = Arc::new(AtomicBool::new(false));
        let seq_arm = Arc::new(AtomicU32::new(0));
        let worker = {
            let (core, bank, stop, seq_arm) = (Arc::clone(&core), Arc::clone(&bank), Arc::clone(&stop), Arc::clone(&seq_arm));
            std::thread::Builder::new()
                .name("z16-host".into())
                .spawn(move || {
                    while !stop.load(Ordering::Acquire) {
                        match pc_rx.recv_timeout(Duration::from_millis(20)) {
                            Ok(c) => session::handle_control(&core, &bank, c),
                            Err(RecvTimeoutError::Timeout) => {}
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                        session::sync_seq_arm(&core, &seq_arm);
                        session::perf_tick(&core);
                    }
                })
                .ok()
        };
        let inst = Self {
            core,
            bank,
            app_dir: app_dir.to_path_buf(),
            split: Mutex::new(KeyboardSplit::default()),
            drum: Mutex::new(DrumConfig::default()),
            templates: session::shared_templates(app_dir),
            seq_session: session::shared_seq_session(app_dir),
            drum_patterns: session::shared_drum_patterns(app_dir),
            loaded_e4b: Mutex::new(None),
            pc_tx,
            seq_arm,
            stop,
            worker,
        };
        factory::load_default_kit(&inst.core, app_dir);
        factory::install_demo(app_dir);
        // the starter pattern must not play by itself as soon as the DAW does
        inst.set_drum(DrumConfig { follow_transport: false, ..DrumConfig::default() });
        inst
    }

    /// Starts from what the standalone app had when it last saved its session (nothing is written).
    pub fn load_app_session(&self, app_dir: &Path) {
        let read = |file: &str| std::fs::read_to_string(app_dir.join(file)).ok();
        let multi = app_dir.join(session::LAST_SESSION_FILE);
        if multi.is_file() {
            let setup = lock_unpoisoned(&self.bank).load_multi_setup(&multi);
            if let Ok(setup) = setup {
                session::apply_multi_setup(&self.core, setup);
            }
        }
        if let Some(cfg) = read(session::KEYBOARD_SPLIT_FILE).and_then(|t| serde_json::from_str(&t).ok()) {
            self.set_split(cfg);
        }
        if let Some(cfg) = read(session::DRUM_FILE).and_then(|t| serde_json::from_str(&t).ok()) {
            self.set_drum(cfg);
        }
        if let Some(map) = read(session::DRUM_LEARN_FILE).and_then(|t| serde_json::from_str(&t).ok()) {
            session::apply_drum_learn(&self.core, map);
        }
    }

    pub(crate) fn set_split(&self, cfg: KeyboardSplit) {
        let cfg = session::sanitize_split(cfg);
        *lock_unpoisoned(&self.split) = cfg;
        session::apply_keyboard_split(&self.core, &cfg);
    }

    pub(crate) fn set_drum(&self, cfg: DrumConfig) {
        let cfg = cfg.sanitize();
        session::apply_drum(&self.core, &cfg);
        *lock_unpoisoned(&self.drum) = cfg;
    }

    /// One parser per MIDI source.
    pub fn parser(&self) -> MidiParser {
        MidiParser::new(self.core.cmd_tx.clone(), self.pc_tx.clone(), Arc::clone(&self.core.telemetry))
    }

    pub fn state(&self) -> HostState {
        session::sync_seq_arm(&self.core, &self.seq_arm);
        let t = &self.core.telemetry;
        HostState {
            version: HOST_STATE_VERSION,
            multi: session::current_setup(&self.core, "Plugin"),
            split: session::live_split(&self.core, *lock_unpoisoned(&self.split)),
            drum: lock_unpoisoned(&self.drum).clone(),
            drum_learn: lock_unpoisoned(&t.dm_learn).clone(),
            seq_density: t.seq_density.load(Ordering::Relaxed) as f32 / 1000.0,
            seq_density_cc: Some(t.seq_density_cc.load(Ordering::Relaxed)).filter(|c| *c < 128),
            seq_internal_clock: t.seq_clock_mode.load(Ordering::Relaxed) == 1,
            bank_id: lock_unpoisoned(&self.bank).active_bank_id.clone(),
        }
    }

    /// Restores a saved state; reads the samples from disk (never call it on the audio thread).
    pub fn set_state(&self, s: HostState) {
        let setup = {
            let mut bank = lock_unpoisoned(&self.bank);
            if bank.resolve_bank_path(&s.bank_id).is_some() {
                bank.active_bank_id = s.bank_id;
            }
            let base = bank.base_dir.clone();
            bank.hydrate_multi_setup(s.multi, &base)
        };
        session::restore_multi_setup(&self.core, setup);
        self.set_split(s.split);
        session::cue_drums(&self.core, &s.drum);
        self.set_drum(s.drum);
        session::apply_drum_learn(&self.core, s.drum_learn);
        let t = &self.core.telemetry;
        t.seq_density.store((s.seq_density.clamp(0.0, 1.0) * 1000.0).round() as u32, Ordering::Relaxed);
        t.seq_density_cc.store(s.seq_density_cc.filter(|c| *c < 128).unwrap_or(255), Ordering::Relaxed);
        t.seq_clock_mode.store(s.seq_internal_clock as u8, Ordering::Relaxed);
    }
}

impl Drop for HostInstance {
    fn drop(&mut self) {
        // the host may unload the plugin's code right after: no thread can outlive the instance
        self.stop.store(true, Ordering::Release);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_engine::ALL_PARTS;
    use crate::perf_controls::{self, PerfParam, CTL_MASTER, PAD_CTLS};
    use crate::performance::{PerfConfig, PerfPad, PerfSeq, PA_NEXT, PA_PAD, PERF_DRUMS, PERF_PADS};
    use crate::sequencer::SeqTriggerMode;

    #[test]
    fn clock_pulses_land_on_24ths_of_a_beat() {
        // 120 BPM @ 48 kHz: one pulse every 1000 frames
        let (k, f) = next_tick(0.0, 120.0, 48000.0, i64::MIN, 512).unwrap();
        assert_eq!((k, f), (0, 0));
        assert!(next_tick(0.0, 120.0, 48000.0, 0, 512).is_none());
        let (k, f) = next_tick(0.0, 120.0, 48000.0, 0, 2048).unwrap();
        assert_eq!((k, f), (1, 1000));
        // mid-pulse position: the next pulse is the next 24th
        let (k, f) = next_tick(1.0 / 48.0, 120.0, 48000.0, 0, 2048).unwrap();
        assert_eq!((k, f), (1, 500));
        // positions with rounding errors, pulses on the block edges: none is lost
        for err in [-1e-9, 0.0, 1e-9] {
            let (mut last, mut n) = (i64::MIN, 0);
            for block in 0..96 {
                let pos = block as f64 * 500.0 / 24_000.0 + err;
                if let Some((k, _)) = next_tick(pos, 120.0, 48000.0, last, 500) {
                    (last, n) = (k, n + 1);
                }
            }
            assert_eq!(n, 48, "error {err}");
        }
    }

    struct Rig {
        inst: HostInstance,
        parser: MidiParser,
        renderer: HostRenderer,
        clock: HostClock,
    }

    impl Rig {
        fn new(dir: &Path) -> Self {
            let inst = HostInstance::new(dir);
            let cfg = RenderConfig { sample_rate: 48000.0, channels: 2, dsp_threads: 1, thread_init: None };
            Self { parser: inst.parser(), renderer: HostRenderer::new(&inst.core, cfg, 512), clock: HostClock::default(), inst }
        }

        fn run(&mut self, blocks: usize, events: &[(usize, [u8; 3])]) -> Vec<f32> {
            let mut all = Vec::new();
            for i in 0..blocks {
                let ev = if i == 0 { events } else { &[] };
                let b = HostBlock { frames: 512, sample_rate: 48000.0, playing: false, tempo: Some(100.0), pos_beats: None };
                self.clock.process(&self.inst.core, &mut self.parser, &mut self.renderer, &b, ev.len(), |i| (ev[i].0, &ev[i].1[..]), |_, d| all.extend_from_slice(d));
            }
            all
        }
    }

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("sycore_host_{name}"));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_note_starts_on_its_frame() {
        let dir = temp("frame");
        let mut rig = Rig::new(&dir);
        let out = rig.run(8, &[(300, [0x90, 60, 110])]);
        let first = out.iter().position(|s| *s != 0.0).expect("silent") / 2;
        assert!((300..400).contains(&first), "first sample at {first}");
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A rig with part 1 and 2 playing one short note per bar on their sequencer (120 BPM: a bar is
    /// 96000 frames), with the given triggers, and a performance made of `pads`.
    fn perf_rig(dir: &Path, triggers: [SeqTriggerMode; 2], pads: &[(u8, bool)]) -> Rig {
        let mut rig = Rig::new(dir);
        rig.inst.core.send(AudioCommand::SetBpm(120.0));
        for (ch, trigger) in triggers.into_iter().enumerate() {
            let mut p = crate::voice_engine::ChannelProgram::default();
            p.fx.slot1.enabled = false;
            p.fx.slot2.enabled = false;
            (p.fx.master_fx1_send, p.fx.master_fx2_send) = (0.0, 0.0);
            p.env1 = crate::modulation_matrix::EnvParams { delay_ms: 0.0, attack_ms: 0.0, hold_ms: 0.0, decay_ms: 50.0, sustain: 1.0, release_ms: 5.0 };
            p.sequence.normalize();
            p.sequence.trigger_mode = trigger;
            p.sequence.steps[0].active = true;
            session::apply_channel_program(&rig.inst.core, ch, p);
            let mix = {
                let mut chs = lock_unpoisoned(&rig.inst.core.shadow_channels);
                chs[ch].mix.seq_enabled = trigger != SeqTriggerMode::Manual;
                chs[ch].mix
            };
            rig.inst.core.send(AudioCommand::SetChannelMix { channel: ch, mix });
        }
        let pads = pads.iter().map(|&(part, on)| Some(PerfPad { part, on, slot: None, seqs: Vec::new(), presets: Vec::new(), params: PerfParam::DEFAULTS })).collect();
        rig.inst.core.set_performance(PerfConfig { enabled: true, pads, ..PerfConfig::default() }, true);
        rig.frames(64);
        rig
    }

    impl Rig {
        /// Renders exactly `n` frames; returns the first that sounds.
        fn frames(&mut self, n: usize) -> Option<usize> {
            let (mut done, mut first) = (0, None);
            while done < n {
                let k = (n - done).min(512);
                let out = self.renderer.render(k);
                if first.is_none() {
                    first = out.iter().position(|s| s.abs() > 1e-4).map(|i| done + i / 2);
                }
                done += k;
            }
            first
        }

        fn voices(&self) -> usize {
            self.inst.core.telemetry.active_voices.load(Ordering::Relaxed) as usize
        }

        fn arm(&self, ch: usize) {
            let mut mix = lock_unpoisoned(&self.inst.core.shadow_channels)[ch].mix;
            mix.seq_enabled = true;
            self.inst.core.send(AudioCommand::SetChannelMix { channel: ch, mix });
        }
    }

    const PLAY: AudioCommand = AudioCommand::SeqTransport { play: true };

    #[test]
    fn solo_follows_the_selected_pad() {
        use crate::performance::PA_SOLO;
        let dir = temp("perf_solo");
        let mut rig = perf_rig(&dir, [SeqTriggerMode::Transport; 2], &[(0, true), (1, true), (PERF_DRUMS, false)]);
        let core = Arc::clone(&rig.inst.core);
        let mut cfg = core.performance();
        let some = |c: usize| vec![Some(PerfSeq { name: "A".into(), sequence: lock_unpoisoned(&core.shadow_channels)[c].program.sequence.clone() })];
        cfg.pads[0].as_mut().unwrap().seqs = some(0);
        cfg.pads[1].as_mut().unwrap().seqs = some(1);
        core.set_performance(cfg, false);
        core.send(PLAY);
        // peaks of the two parts in a bar
        let heard = |rig: &mut Rig| {
            rig.frames(20_000); // the meters fall slowly
            let mut on = [false; 2];
            for _ in 0..200 {
                rig.frames(512);
                (0..2).for_each(|c| on[c] |= core.telemetry.ch_peaks[c].load(Ordering::Relaxed) > 0);
            }
            on
        };
        let mixes = || lock_unpoisoned(&core.shadow_channels).iter().map(|c| c.mix.solo || c.mix.mute).collect::<Vec<_>>();
        let was = mixes();
        assert_eq!(heard(&mut rig), [true, true]);
        session::perf_press(&core, PA_SOLO);
        assert_eq!(heard(&mut rig), [true, false]);
        session::perf_press(&core, PA_PAD + 1);
        assert_eq!(heard(&mut rig), [false, true]);
        session::perf_select(&core, 2); // the drums
        assert_eq!(heard(&mut rig), [false, false]);
        session::perf_press(&core, PA_SOLO);
        assert_eq!((heard(&mut rig), mixes()), ([true, true], was));
        // the part played from the keyboard is always heard, and alone when it is the one selected
        let mut cfg = core.performance();
        cfg.pads[0].as_mut().unwrap().seqs.clear();
        core.set_performance(cfg, false);
        session::perf_press(&core, PA_SOLO);
        core.send(AudioCommand::NoteOn { channel: 0, note: 60, velocity: 100 });
        assert_eq!(heard(&mut rig), [true, false], "the drums are selected: they, and the keyboard");
        session::perf_press(&core, PA_PAD + 1);
        assert_eq!(heard(&mut rig), [true, true]);
        session::perf_select(&core, 0);
        assert_eq!(heard(&mut rig), [true, false]);
        // also with its pad off, as long as SOLO is on
        core.send(AudioCommand::NoteOff { channel: 0, note: 60 });
        let mut cfg = core.performance();
        cfg.pads[0] = None;
        core.set_performance(cfg.clone(), false);
        cfg.pads[0] = Some(PerfPad { part: 0, on: false, slot: None, seqs: Vec::new(), presets: Vec::new(), params: PerfParam::DEFAULTS });
        cfg.selected = 1;
        core.set_performance(cfg, false);
        assert_eq!(heard(&mut rig), [false, true]);
        let key = |on| core.send(if on { AudioCommand::NoteOn { channel: 0, note: 60, velocity: 100 } } else { AudioCommand::NoteOff { channel: 0, note: 60 } });
        key(true);
        assert_eq!(heard(&mut rig), [true, true]);
        key(false);
        session::perf_press(&core, PA_SOLO);
        key(true);
        assert_eq!(heard(&mut rig), [false, true], "SOLO off: the pad is off again");
        session::perf_press(&core, PA_SOLO);
        // it goes with the PERFORMANCE
        core.set_performance(PerfConfig { enabled: false, ..core.performance() }, false);
        assert!(!core.telemetry.perf_solo.load(Ordering::Relaxed));
        session::perf_press(&core, PA_SOLO);
        assert!(!core.telemetry.perf_solo.load(Ordering::Relaxed), "off: no SOLO to forget on");
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn performance_play_starts_every_armed_part_together() {
        let dir = temp("perf_play");
        let mut rig = perf_rig(&dir, [SeqTriggerMode::Key, SeqTriggerMode::Manual], &[(0, true), (1, true)]);
        rig.arm(1); // MANUAL would start at once: in the performance it waits for PLAY
        assert_eq!(rig.frames(9600), None);
        rig.inst.core.send(PLAY);
        assert!(rig.frames(2000).unwrap() < 70); // the limiter looks 64 frames ahead
        assert_eq!(rig.voices(), 2, "not together");
        let mode = lock_unpoisoned(&rig.inst.core.shadow_channels)[0].program.sequence.trigger_mode;
        assert_eq!(mode, SeqTriggerMode::Key, "the preset changed");
        rig.inst.core.send(AudioCommand::SeqTransport { play: false });
        rig.frames(4000);
        assert_eq!((rig.voices(), rig.frames(100_000)), (0, None));
        // out of the performance a KEY sequence answers to its key again
        rig.inst.core.set_performance(PerfConfig::default(), false);
        rig.inst.core.send(AudioCommand::NoteOn { channel: 0, note: 60, velocity: 100 });
        assert!(rig.frames(100).is_some());
        assert_ne!(rig.inst.core.telemetry.seq_step[0].load(Ordering::Relaxed), crate::sequencer::SEQ_STEP_STOPPED);
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn performance_pads_change_on_the_bar() {
        let dir = temp("perf_bar");
        let mut rig = perf_rig(&dir, [SeqTriggerMode::Transport; 2], &[(0, false), (1, false)]);
        let tap = |rig: &Rig, pad| rig.inst.core.send(AudioCommand::PerfToggle { pad });
        rig.inst.core.send(PLAY);
        assert_eq!(rig.frames(30_000), None, "a part with its pad off plays");
        tap(&rig, 0);
        tap(&rig, 1);
        rig.frames(10);
        assert_eq!(rig.inst.core.telemetry.perf_pending.load(Ordering::Relaxed), 0b11);
        tap(&rig, 1); // called off
        let at = 30_010 + rig.frames(80_000).expect("never entered");
        assert!((96_000..96_070).contains(&at), "entered at {at}");
        // out: nothing on the next bar, and no note left behind
        tap(&rig, 0);
        rig.frames(192_000 - 110_010);
        assert_eq!((rig.frames(100_000), rig.voices()), (None, 0));
        assert_eq!(rig.inst.core.performance().pads.iter().flatten().map(|p| p.on).collect::<Vec<_>>(), [false, false]);
        // armed while its pad is already on: enters on the next bar by itself (now at 292000)
        tap(&rig, 0);
        rig.frames(388_000 - 292_000);
        assert!(rig.voices() <= 1);
        rig.inst.core.send(AudioCommand::SeqTransport { play: false });
        rig.frames(4000);
        assert_eq!(rig.voices(), 0);
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What the soft limiter of the outputs takes away, given back, is the same sound at a level it doesn't touch.
    #[test]
    fn output_and_what_was_limited_are_the_whole_mix() {
        let dir = temp("over");
        let take = |master: f32| {
            let rig = perf_rig(&dir, [SeqTriggerMode::Manual; 2], &[]);
            let core = &rig.inst.core;
            let mut cfg = lock_unpoisoned(&core.shadow_bus_cfg).clone();
            cfg.master_gain = master;
            core.send(AudioCommand::SetBusConfig(cfg));
            for (channel, note) in [(0, 48), (0, 55), (0, 60), (0, 64), (1, 36), (1, 48), (1, 52), (1, 60)] {
                core.send(AudioCommand::NoteOn { channel, note, velocity: 127 });
            }
            let mut rt = core.renderer(RenderConfig { sample_rate: 48_000.0, channels: 2, dsp_threads: 1, thread_init: None });
            let (mut out, mut over) = (vec![0.0; 9600], vec![9.0; 9600]);
            rt.render_over(&mut out, &mut over);
            (out, over)
        };
        let (out, over) = take(1.5);
        let (low, none) = take(0.15);
        assert!(over.iter().any(|x| x.abs() > 0.05) && none.iter().all(|x| *x == 0.0));
        assert!(out.iter().zip(&over).zip(&low).all(|((o, v), l)| (o + v - l * 10.0).abs() < 1e-3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_drum_pattern_is_heard_and_the_drum_machine_stays_as_it_is() {
        let dir = temp("dm_hear");
        let mut rig = Rig::new(&dir);
        let mut cfg = DrumConfig::default();
        cfg.patterns.iter_mut().for_each(|p| p.steps = Default::default()); // silent
        rig.inst.set_drum(cfg.clone());
        let hear = |rig: &Rig, on: bool| {
            let p = crate::drum_library::Packed { hits: vec![[0, 0, 120, 0, 1, 0], [0, 8, 120, 0, 1, 0]], lengths: [16; crate::drum_machine::DM_TRACKS] };
            session::audition_drums(&rig.inst.core, &lock_unpoisoned(&rig.inst.drum), on.then_some(p));
        };
        // most voices at once in two bars (the reverb goes on longer than the notes)
        let voices = |rig: &mut Rig| {
            rig.frames(48_000);
            (0..200).map(|_| (rig.frames(960), rig.voices()).1).max().unwrap()
        };
        let playing = |rig: &Rig| rig.inst.core.telemetry.dm_playing.load(Ordering::Relaxed);
        hear(&rig, true);
        assert!(rig.frames(2000).is_some() && !playing(&rig), "the page doesn't see it as PLAY");
        // a change of the settings meanwhile is for the Drum Machine, not for what is heard
        rig.inst.set_drum(DrumConfig { swing: 0.25, ..cfg });
        assert!(voices(&mut rig) > 0, "it goes on in loop");
        hear(&rig, false);
        assert_eq!(voices(&mut rig), 0);
        // PLAY: its own patterns, that are silent, and nothing else is heard over them
        rig.inst.core.send(AudioCommand::DrumTransport { play: true, selected: 0 });
        assert_eq!((voices(&mut rig), playing(&rig)), (0, true));
        hear(&rig, true);
        assert_eq!((voices(&mut rig), playing(&rig)), (0, true));
        rig.inst.core.send(AudioCommand::DrumTransport { play: false, selected: 0 });
        // PLAY while a pattern is heard ends it
        hear(&rig, true);
        rig.frames(1000);
        rig.inst.core.send(AudioCommand::DrumTransport { play: true, selected: 0 });
        assert_eq!((voices(&mut rig), playing(&rig)), (0, true));
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_drums_play_alone_when_they_dont_lead_the_sequencers() {
        let dir = temp("lead");
        let mut rig = perf_rig(&dir, [SeqTriggerMode::Transport, SeqTriggerMode::Manual], &[(0, true), (PERF_DRUMS, true)]);
        // (sequencer, drums) playing
        let state = |rig: &mut Rig| {
            rig.frames(1000);
            let t = &rig.inst.core.telemetry;
            (t.seq_step[0].load(Ordering::Relaxed) != crate::sequencer::SEQ_STEP_STOPPED, t.dm_playing.load(Ordering::Relaxed))
        };
        let drums = |rig: &Rig, play| rig.inst.core.send(AudioCommand::DrumTransport { play, selected: 0 });
        for (performance, lead_seqs, with) in [(false, true, true), (false, false, false), (true, false, true)] {
            let cfg = PerfConfig { enabled: performance, ..rig.inst.core.performance() };
            rig.inst.core.set_performance(cfg, true);
            rig.inst.set_drum(DrumConfig { lead_seqs, ..DrumConfig::default() });
            drums(&rig, true);
            assert_eq!(state(&mut rig), (with, true), "{performance} {lead_seqs}");
            drums(&rig, false);
            assert_eq!(state(&mut rig), (false, false));
            // the general transport takes the drums with it all the same
            rig.inst.core.send(AudioCommand::SeqTransport { play: true });
            assert_eq!(state(&mut rig), (true, true));
            drums(&rig, false);
            assert_eq!(state(&mut rig), (!with, false), "its STOP is for what its PLAY is for");
            rig.inst.core.send(AudioCommand::SeqTransport { play: false });
            assert_eq!(state(&mut rig), (false, false));
        }
        // saved before there was the choice: as it was
        let old: serde_json::Value = serde_json::to_value(DrumConfig::default()).unwrap();
        let mut old = old.as_object().unwrap().clone();
        old.remove("lead_seqs");
        assert!(serde_json::from_value::<DrumConfig>(old.into()).unwrap().lead_seqs);
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn performance_fades_in_and_stops_at_the_bar_or_fading() {
        use crate::performance::{PerfStop, PerfTransport, PA_PLAY};
        let dir = temp("perf_fade");
        // part 1 with a sequence of notes that never end, part 2 played from the keyboard
        let mut rig = perf_rig(&dir, [SeqTriggerMode::Transport, SeqTriggerMode::Manual], &[(0, true), (1, true)]);
        let mut q = lock_unpoisoned(&rig.inst.core.shadow_channels)[0].program.clone();
        q.sequence.steps.iter_mut().for_each(|s| (s.active, s.gate) = (true, 100));
        q.env1.release_ms = 3000.0;
        session::apply_channel_program(&rig.inst.core, 0, q);
        let set = |rig: &Rig, transport| rig.inst.core.edit_performance(|p| p.transport = transport);
        let press = |rig: &Rig| session::perf_press(&rig.inst.core, PA_PLAY);
        let peak = |rig: &mut Rig, n: usize| {
            let mut m = 0.0f32;
            for _ in 0..n / 500 {
                m = rig.renderer.render(500).iter().fold(m, |m, s| m.max(s.abs()));
            }
            m
        };
        let playing = |rig: &Rig| rig.inst.core.telemetry.perf_playing.load(Ordering::Relaxed);

        set(&rig, PerfTransport { fade_in_on: true, fade_in: 1.0, stop: PerfStop::BarEnd, stop_bars: 1, fade_out: 1.0 });
        press(&rig);
        let rise = [peak(&mut rig, 6000), peak(&mut rig, 18_000), peak(&mut rig, 24_000), peak(&mut rig, 24_000)];
        assert!(rise[0] < rise[3] * 0.06 && rise[1] < rise[3] * 0.4 && rise[2] > rise[1] * 1.5, "{rise:?}");
        // stop: the bar (96000) is played to its end and no note of the next one
        press(&rig);
        rig.frames(23_500);
        assert!(playing(&rig) && rig.inst.core.telemetry.perf_stopping.load(Ordering::Relaxed));
        rig.frames(1000);
        assert!(!playing(&rig) && !rig.inst.core.telemetry.perf_stopping.load(Ordering::Relaxed));
        assert_eq!(rig.inst.core.telemetry.seq_step[0].load(Ordering::Relaxed), crate::sequencer::SEQ_STEP_STOPPED);

        // three bars: the one of the STOP and two more
        set(&rig, PerfTransport { stop: PerfStop::BarEnd, stop_bars: 3, ..Default::default() });
        press(&rig);
        rig.frames(50_000);
        press(&rig);
        rig.frames(3 * 96_000 - 50_500);
        assert!(playing(&rig));
        rig.frames(1000);
        assert!(!playing(&rig));

        // fade out: the sequence goes down, the note held on the other part stays
        rig.inst.core.send(AudioCommand::Panic);
        set(&rig, PerfTransport { stop: PerfStop::FadeOut, fade_out: 1.0, ..Default::default() });
        press(&rig);
        let full = peak(&mut rig, 24_000);
        press(&rig);
        let fall = [peak(&mut rig, 12_000), peak(&mut rig, 24_000), peak(&mut rig, 11_500)];
        assert!(playing(&rig) && fall[0] > full * 0.6 && fall[2] < full * 0.1, "{full} {fall:?}");
        rig.frames(2000);
        assert_eq!((playing(&rig), rig.voices()), (false, 0));
        assert!(peak(&mut rig, 24_000) < 1e-4, "a release came back");
        // the part is heard again when played by hand, and at the next PLAY
        rig.inst.core.send(AudioCommand::AuditionOn { channel: 0, note: 60, velocity: 100 });
        assert!(peak(&mut rig, 12_000) > full * 0.5);
        rig.inst.core.send(AudioCommand::AuditionOff { channel: 0, note: 60 });
        rig.inst.core.send(AudioCommand::Panic);
        rig.frames(500);
        press(&rig);
        assert!(peak(&mut rig, 12_000) > full * 0.5);
        rig.inst.core.send(AudioCommand::NoteOn { channel: 1, note: 60, velocity: 100 });
        rig.frames(500);
        press(&rig);
        rig.frames(49_000);
        assert!(!playing(&rig) && peak(&mut rig, 12_000) > 0.01, "the part played by hand was faded");

        // STOP twice: at once
        press(&rig);
        rig.frames(5000);
        press(&rig);
        rig.frames(5000);
        assert!(playing(&rig));
        press(&rig);
        rig.frames(500);
        assert!(!playing(&rig));
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_live_part_with_its_pad_off_ignores_the_keyboard() {
        let dir = temp("perf_live");
        let mut rig = perf_rig(&dir, [SeqTriggerMode::Manual; 2], &[(0, true)]);
        let note = |rig: &Rig, on| rig.inst.core.send(if on { AudioCommand::NoteOn { channel: 0, note: 60, velocity: 100 } } else { AudioCommand::NoteOff { channel: 0, note: 60 } });
        note(&rig, true);
        assert!(rig.frames(500).is_some());
        rig.inst.core.send(AudioCommand::PerfToggle { pad: 0 }); // stopped: at once
        rig.frames(500);
        assert_eq!(rig.voices(), 1, "the held note was cut");
        note(&rig, false);
        rig.frames(4000);
        note(&rig, true);
        assert_eq!((rig.voices(), rig.frames(2000)), (0, None));
        // it has no sequences: its pad, already selected, switches it; from another one it only selects
        let is_on = |rig: &mut Rig| {
            rig.frames(500);
            rig.inst.core.telemetry.perf_on.load(Ordering::Relaxed) & 1 != 0
        };
        note(&rig, false);
        session::perf_press(&rig.inst.core, PA_PAD);
        assert!(is_on(&mut rig));
        session::perf_select(&rig.inst.core, 3);
        session::perf_press(&rig.inst.core, PA_PAD);
        assert!(is_on(&mut rig) && rig.inst.core.performance().selected == 0);
        session::perf_press(&rig.inst.core, PA_PAD);
        assert!(!is_on(&mut rig));
        // switched off, the performance silences nobody
        let cfg = PerfConfig { enabled: false, ..rig.inst.core.performance() };
        rig.inst.core.set_performance(cfg, false);
        note(&rig, true);
        assert!(rig.frames(500).is_some());
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn performance_drums_and_daw_bars() {
        let dir = temp("perf_daw");
        let mut rig = perf_rig(&dir, [SeqTriggerMode::Transport; 2], &[(PERF_DRUMS, false), (0, false)]);
        let t = Arc::clone(&rig.inst.core.telemetry);
        let mut pos = 0.0f64;
        let mut daw = |rig: &mut Rig, blocks: usize, playing: bool| {
            for _ in 0..blocks {
                let b = HostBlock { frames: 500, sample_rate: 48000.0, playing, tempo: Some(120.0), pos_beats: Some(pos) };
                rig.clock.process(&rig.inst.core, &mut rig.parser, &mut rig.renderer, &b, 0, |_| (0, &[][..]), |_, _| {});
                pos += 500.0 / 24_000.0;
            }
        };
        daw(&mut rig, 60, true); // 30000 frames
        assert!(t.perf_playing.load(Ordering::Relaxed) && !t.dm_playing.load(Ordering::Relaxed));
        rig.inst.core.send(AudioCommand::PerfToggle { pad: PERF_DRUMS as usize });
        rig.inst.core.send(AudioCommand::PerfToggle { pad: 0 });
        daw(&mut rig, 131, true); // 95500
        assert!(!t.dm_playing.load(Ordering::Relaxed), "the drums didn't wait");
        daw(&mut rig, 3, true); // 97000
        assert!(t.dm_playing.load(Ordering::Relaxed));
        assert_eq!(t.seq_step[0].load(Ordering::Relaxed), 0);
        assert_eq!((t.perf_pos.load(Ordering::Relaxed), t.dm_step.load(Ordering::Relaxed)), (16, 0));
        daw(&mut rig, 1, false);
        assert!(!t.dm_playing.load(Ordering::Relaxed) && !t.perf_playing.load(Ordering::Relaxed));
        // saved with the project
        let json = serde_json::to_string(&rig.inst.state()).unwrap();
        let b = HostInstance::new(&dir);
        b.set_state(serde_json::from_str(&json).unwrap());
        assert_eq!(b.core.performance(), rig.inst.core.performance());
        assert!(b.core.performance().pads.iter().flatten().all(|p| p.on));
        drop((rig, b));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Part 1 plays on step 1 of its own sequence; its slot 1 has one that plays on step 5.
    fn slot_rig(dir: &Path, on: bool) -> Rig {
        let rig = perf_rig(dir, [SeqTriggerMode::Transport; 2], &[(0, on), (PERF_DRUMS, true)]);
        rig.inst.core.send(AudioCommand::SeqArmToggle { channels: 0b10 }); // part 2 stays silent
        let mut cfg = rig.inst.core.performance();
        let mut seq = crate::sequencer::SeqPattern::default();
        seq.normalize();
        seq.steps[4].active = true;
        cfg.pads[0].as_mut().unwrap().seqs = vec![Some(PerfSeq { name: "B".into(), sequence: seq })];
        rig.inst.core.set_performance(cfg, false);
        let mut drum = DrumConfig::default();
        drum.master = 0.0;
        drum.tracks.iter_mut().for_each(|t| t.mute = true);
        rig.inst.set_drum(drum);
        rig
    }

    const SLOT_1: u8 = PA_PAD + PERF_PADS as u8;

    /// First sound of the part in the next bar, counted from its beginning. The drums are silent.
    fn next_bar(rig: &mut Rig, at: &mut usize) -> Option<usize> {
        let bar = (*at / 96_000 + 1) * 96_000;
        rig.frames(bar - 2_000 - *at);
        let heard = rig.frames(2_000 + 60_000);
        *at = bar + 60_000;
        heard.map(|f| f - 2_000)
    }

    #[test]
    fn a_sequence_slot_plays_a_single_time_or_in_loop() {
        let dir = temp("perf_slots");
        let mut rig = slot_rig(&dir, true);
        let core = Arc::clone(&rig.inst.core);
        let own = lock_unpoisoned(&core.shadow_channels)[0].program.sequence.clone();
        let first = 64..70;
        let fifth = 24_064..24_070;
        core.send(PLAY);
        let mut at = 30_000;
        rig.frames(at);
        // two quick presses: a single time, then the part's own again
        for _ in 0..2 {
            session::perf_press(&core, SLOT_1);
            rig.frames(500);
            at += 500;
        }
        assert_eq!(core.telemetry.perf_once[0].load(Ordering::Relaxed), 0);
        assert!(fifth.contains(&next_bar(&mut rig, &mut at).unwrap()));
        assert_eq!(core.telemetry.seq_step[0].load(Ordering::Relaxed), 9);
        for _ in 0..2 {
            assert!(first.contains(&next_bar(&mut rig, &mut at).unwrap()), "its own sequence didn't come back");
        }
        assert_eq!((core.telemetry.perf_once[0].load(Ordering::Relaxed), &lock_unpoisoned(&core.shadow_channels)[0].program.sequence), (255, &own));
        // one press: in loop
        let press = |rig: &mut Rig, at: &mut usize, times: usize| {
            std::thread::sleep(Duration::from_millis(400));
            for _ in 0..times {
                session::perf_press(&core, SLOT_1);
                rig.frames(500);
                *at += 500;
            }
        };
        press(&mut rig, &mut at, 1);
        assert_eq!(core.telemetry.perf_once[0].load(Ordering::Relaxed), 255);
        for _ in 0..2 {
            assert!(fifth.contains(&next_bar(&mut rig, &mut at).unwrap()));
        }
        assert!(lock_unpoisoned(&core.shadow_channels)[0].program.sequence.steps[4].active);
        assert_eq!(core.performance().pads[0].as_ref().unwrap().slot, Some(0));
        // two presses on the one in loop leave it there, one switches it off, one more on again
        press(&mut rig, &mut at, 2);
        assert!(fifth.contains(&next_bar(&mut rig, &mut at).unwrap()));
        std::thread::sleep(Duration::from_millis(400));
        session::perf_press(&core, SLOT_1);
        assert_eq!(next_bar(&mut rig, &mut at), None);
        assert!(!core.performance().pads[0].as_ref().unwrap().on);
        press(&mut rig, &mut at, 1);
        for _ in 0..2 {
            assert!(fifth.contains(&next_bar(&mut rig, &mut at).unwrap()), "it didn't come in again");
        }
        core.send(AudioCommand::SeqTransport { play: false });
        rig.frames(4000);
        assert_eq!(rig.voices(), 0);
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_preset_loaded_on_a_part_leaves_the_sequence_of_its_pads() {
        let dir = temp("perf_sound");
        let mut rig = slot_rig(&dir, true);
        let core = Arc::clone(&rig.inst.core);
        session::perf_press(&core, SLOT_1);
        rig.frames(500);
        let now = |c: usize| {
            let chs = lock_unpoisoned(&core.shadow_channels);
            (chs[c].program.name.clone(), chs[c].program.sequence.clone(), chs[c].mix.seq_enabled)
        };
        let (_, playing, armed) = now(0);
        let mut preset = crate::voice_engine::ChannelProgram { name: "Other".into(), seq_armed: !armed, ..Default::default() };
        preset.sequence.normalize();
        preset.sequence.steps[12].active = true;
        session::apply_loaded_preset(&core, 0, preset.clone());
        assert_eq!(now(0), ("Other".into(), playing, armed));
        // a part without pads, and any part with the PERFORMANCE off: the preset's own
        session::apply_loaded_preset(&core, 5, preset.clone());
        assert_eq!(now(5), ("Other".into(), preset.sequence.clone(), !armed));
        core.set_performance(PerfConfig { enabled: false, ..core.performance() }, false);
        session::apply_loaded_preset(&core, 0, preset.clone());
        assert_eq!(now(0), ("Other".into(), preset.sequence.clone(), !armed));
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_slot_can_be_called_off_and_a_silent_part_plays_it_once() {
        let dir = temp("perf_slots2");
        let mut rig = slot_rig(&dir, true);
        let core = Arc::clone(&rig.inst.core);
        core.send(PLAY);
        let mut at = 30_000;
        rig.frames(at);
        session::perf_press(&core, SLOT_1);
        rig.frames(500);
        std::thread::sleep(Duration::from_millis(400));
        session::perf_press(&core, SLOT_1);
        rig.frames(500);
        at += 1000;
        assert_eq!((core.telemetry.perf_seq_pending.load(Ordering::Relaxed), core.performance().pads[0].as_ref().unwrap().slot), (0, None));
        assert!(lock_unpoisoned(&core.shadow_channels)[0].program.sequence.steps[0].active);
        // off, then a single time: in for one pass, then off as it was
        session::perf_press(&core, PA_PAD); // its pad only selects
        rig.frames(500);
        assert_eq!(core.telemetry.perf_pending.load(Ordering::Relaxed), 0, "the pad switched a part with sequences");
        core.send(AudioCommand::PerfToggle { pad: 0 });
        rig.frames(199_500 - at);
        assert_eq!(core.telemetry.seq_step[0].load(Ordering::Relaxed), crate::sequencer::SEQ_STEP_STOPPED);
        std::thread::sleep(Duration::from_millis(400));
        for _ in 0..2 {
            session::perf_press(&core, SLOT_1);
            rig.frames(500);
        }
        rig.frames(288_000 + 50_000 - 201_000);
        assert_eq!(core.telemetry.seq_step[0].load(Ordering::Relaxed), 8);
        rig.frames(384_000 + 50_000 - 338_000);
        assert_eq!(core.telemetry.seq_step[0].load(Ordering::Relaxed), crate::sequencer::SEQ_STEP_STOPPED);
        assert!(!core.performance().pads[0].as_ref().unwrap().on);
        // drums: pattern D for one bar, then A again; and in loop
        session::perf_press(&core, PA_NEXT);
        assert_eq!(core.performance().selected, 1);
        let pattern = |rig: &mut Rig, frames| {
            rig.frames(frames);
            core.telemetry.dm_pattern.load(Ordering::Relaxed)
        };
        for _ in 0..2 {
            session::perf_press(&core, SLOT_1 + 3);
            rig.frames(500);
        }
        assert_eq!(core.telemetry.perf_once[16].load(Ordering::Relaxed), 3);
        assert_eq!([pattern(&mut rig, 480_000 + 1_000 - 435_000), pattern(&mut rig, 96_000), pattern(&mut rig, 96_000)], [3, 0, 0]);
        session::perf_press(&core, SLOT_1 + 4);
        rig.frames(1000);
        assert_eq!([pattern(&mut rig, 95_000), pattern(&mut rig, 96_000)], [4, 4]);
        // off; then a pattern for one bar brings the drums in and out by itself
        let playing = |rig: &mut Rig| {
            rig.frames(96_000);
            (core.telemetry.dm_playing.load(Ordering::Relaxed), core.telemetry.dm_pattern.load(Ordering::Relaxed))
        };
        std::thread::sleep(Duration::from_millis(400));
        session::perf_press(&core, SLOT_1 + 4);
        assert!(!playing(&mut rig).0);
        for _ in 0..2 {
            session::perf_press(&core, SLOT_1 + 1);
            rig.frames(500);
        }
        assert_eq!(playing(&mut rig), (true, 1));
        assert!(!playing(&mut rig).0 && !playing(&mut rig).0);
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_drum_patterns_have_their_autofill_in_the_performance() {
        let dir = temp("perf_fill");
        let mut rig = slot_rig(&dir, true);
        let core = Arc::clone(&rig.inst.core);
        let mut cfg = core.performance();
        cfg.drum_fills[0] = Some(2);
        core.set_performance(cfg.clone(), false);
        core.send(PLAY);
        rig.frames(48_000);
        let mut fills = |n: usize| (0..n).map(|_| { rig.frames(96_000); (core.telemetry.dm_fill.load(Ordering::Relaxed) == 2) as u8 }).collect::<Vec<_>>();
        assert_eq!(fills(4), [1, 0, 1, 0]);
        // changed while it plays; and with the PERFORMANCE off it is the DRUMS page that counts (none)
        core.set_performance(PerfConfig { drum_fills: Default::default(), ..core.performance() }, false);
        assert_eq!(fills(2), [0, 0]);
        core.set_performance(PerfConfig { enabled: false, ..cfg.clone() }, false);
        assert_eq!(fills(2), [0, 0]);
        let read: PerfConfig = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(read.drum_fills, cfg.drum_fills);
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stages_bring_back_pads_and_sequences_together() {
        use crate::performance::{PA_STAGE, PA_STORE};
        use crate::perf_view::{view, StageLook};
        let dir = temp("perf_stages");
        let mut rig = slot_rig(&dir, true);
        let core = Arc::clone(&rig.inst.core);
        let mut cfg = core.performance();
        let mut other = crate::sequencer::SeqPattern::default();
        other.normalize();
        other.steps[8].active = true;
        cfg.pads[0].as_mut().unwrap().seqs.resize(8, None);
        cfg.pads[0].as_mut().unwrap().seqs[1] = Some(PerfSeq { name: "C".into(), sequence: other });
        core.set_performance(cfg, false);
        let press = |rig: &mut Rig, action| {
            session::perf_press(&core, action);
            rig.frames(500);
        };
        let state = || {
            let p = core.performance();
            let t = &core.telemetry;
            (p.pads[0].as_ref().unwrap().on, p.pads[0].as_ref().unwrap().slot, p.pads[1].as_ref().unwrap().on, t.dm_pattern.load(Ordering::Relaxed))
        };
        let first_step = || lock_unpoisoned(&core.shadow_channels)[0].program.sequence.steps.iter().position(|s| s.active);
        // stopped: sequence 1 with pattern C, then sequence 2 without drums
        press(&mut rig, PA_NEXT);
        press(&mut rig, SLOT_1 + 2);
        press(&mut rig, PA_NEXT);
        press(&mut rig, SLOT_1);
        assert_eq!(state(), (true, Some(0), true, 2));
        press(&mut rig, PA_STAGE + 2); // empty: nothing
        press(&mut rig, PA_STORE);
        assert!(view(&core).storing);
        press(&mut rig, PA_STAGE);
        assert_eq!((view(&core).storing, view(&core).stages[0], view(&core).stages[1]), (false, StageLook::Current, StageLook::Empty));
        press(&mut rig, SLOT_1 + 1);
        core.send(AudioCommand::PerfToggle { pad: PERF_DRUMS as usize });
        rig.frames(500);
        press(&mut rig, PA_STORE);
        press(&mut rig, PA_STAGE + 1);
        assert_eq!((state(), view(&core).stages[0]), ((true, Some(1), false, 2), StageLook::Stored));

        // playing: everything together, on the bar
        core.send(PLAY);
        rig.frames(30_000);
        assert!(!core.telemetry.dm_playing.load(Ordering::Relaxed));
        press(&mut rig, PA_STAGE);
        assert_eq!(view(&core).stages[0], StageLook::Coming);
        rig.frames(60_000); // 90500 of 96000
        assert!(!core.telemetry.dm_playing.load(Ordering::Relaxed), "the drums didn't wait");
        rig.frames(10_000);
        // the instance's thread completes it, later on a busy computer
        let asked = std::time::Instant::now();
        while view(&core).stages[0] == StageLook::Coming && asked.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!((state(), first_step(), view(&core).stages[0]), ((true, Some(0), true, 2), Some(4), StageLook::Current));
        assert!(core.telemetry.dm_playing.load(Ordering::Relaxed));
        // the same stage again changes nothing
        press(&mut rig, PA_STAGE);
        assert_eq!((core.telemetry.perf_pending.load(Ordering::Relaxed), core.telemetry.perf_seq_pending.load(Ordering::Relaxed)), (0, 0));
        press(&mut rig, PA_STAGE + 1);
        rig.frames(96_000);
        assert_eq!((state(), first_step()), ((true, Some(1), false, 2), Some(8)));
        assert!(!core.telemetry.dm_playing.load(Ordering::Relaxed));
        // a name stays when the stage is written again
        let mut cfg = core.performance();
        cfg.stages[1].as_mut().unwrap().name = "  Big   drop ".into();
        core.set_performance(cfg, false);
        press(&mut rig, PA_STORE);
        press(&mut rig, PA_STAGE + 1);
        assert_eq!(core.performance().stages[1].as_ref().unwrap().name, "Big drop");
        // they are saved with the performance
        let saved = serde_json::to_string(&core.performance()).unwrap();
        let read: PerfConfig = serde_json::from_str(&saved).unwrap();
        assert_eq!(read.sanitize().stages, core.performance().stages);
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn edit_changes_a_preset_pad_and_undo_brings_it_back() {
        use session::PadSound;
        let dir = temp("perf_edit_pad");
        let rig = slot_rig(&dir, true);
        let core = Arc::clone(&rig.inst.core);
        let bank = Arc::clone(&rig.inst.bank);
        let mut cfg = core.performance();
        cfg.pads[2] = Some(PerfPad { part: 3, on: false, slot: None, seqs: Vec::new(), presets: Vec::new(), params: PerfParam::DEFAULTS });
        cfg.selected = 2;
        core.set_performance(cfg, false);
        lock_unpoisoned(&core.shadow_channels)[3].program.name = "First".into();
        let name = |i| lock_unpoisoned(&bank).load_preset_by_index(i).unwrap().name;
        let part = || lock_unpoisoned(&core.shadow_channels)[3].program.name.clone();
        let pad = || {
            let p = core.performance().pads[2].clone().unwrap();
            let names: Vec<_> = p.presets.iter().take(3).map(|q| q.as_ref().map(|q| q.name.clone())).collect();
            (names, p.slot)
        };
        let edit = |slot, sound| session::perf_edit_pad(&core, &bank, 2, slot, sound).unwrap();
        edit(0, PadSound::Own);
        let sequence = lock_unpoisoned(&core.shadow_channels)[3].program.sequence.clone();
        edit(1, PadSound::Bank(5));
        assert_eq!((part(), pad()), (name(5), (vec![Some("First".into()), Some(name(5)), None], Some(1))));
        assert_eq!(lock_unpoisoned(&core.shadow_channels)[3].program.sequence, sequence, "only the sound");
        edit(1, PadSound::Bank(6));
        // another pad shown: the part follows, and nothing is switched on
        let on = core.telemetry.perf_on.load(Ordering::Relaxed);
        session::perf_show_preset(&core, 2, 0);
        assert_eq!((part(), pad().1, core.telemetry.perf_on.load(Ordering::Relaxed)), ("First".into(), Some(0), on));
        edit(0, PadSound::Free);
        assert_eq!(pad(), (vec![None, Some(name(6)), None], None));

        assert_eq!(session::perf_undo_pad(&core), Some((2, 0)));
        assert_eq!((part(), pad()), ("First".into(), (vec![Some("First".into()), Some(name(6)), None], Some(0))));
        assert_eq!(session::perf_undo_pad(&core), Some((2, 1)));
        assert_eq!((part(), pad()), (name(5), (vec![Some("First".into()), Some(name(5)), None], Some(1))));
        assert_eq!(session::perf_undo_pad(&core), Some((2, 1)));
        assert_eq!((part(), pad()), ("First".into(), (vec![Some("First".into()), None, None], Some(0))));
        // SEQ is of the preset, not left by the one before; an armed one brings its sequence
        let seq = || {
            let ch = &lock_unpoisoned(&core.shadow_channels)[3];
            (ch.mix.seq_enabled, ch.program.sequence.steps.iter().position(|s| s.active))
        };
        let own = |step: usize, armed: bool| {
            let mut chs = lock_unpoisoned(&core.shadow_channels);
            let ch = &mut chs[3];
            ch.program.sequence = Default::default();
            ch.program.sequence.normalize();
            ch.program.sequence.steps[step].active = true;
            ch.mix.seq_enabled = armed;
        };
        own(2, true);
        edit(0, PadSound::Own);
        own(7, false);
        edit(1, PadSound::Own);
        session::perf_show_preset(&core, 2, 0);
        assert_eq!(seq(), (true, Some(2)));
        session::perf_show_preset(&core, 2, 1);
        assert_eq!(seq(), (false, Some(2)), "it took the arm of the preset before");
        session::perf_show_preset(&core, 2, 0);
        edit(0, PadSound::Bank(5));
        assert!(!seq().0);
        session::perf_undo_pad(&core);
        assert_eq!(seq(), (true, Some(2)), "undo: armed as it was");
        // a pad with another part since is left alone
        let mut cfg = core.performance();
        cfg.pads[2] = None;
        core.set_performance(cfg, false);
        assert_eq!(session::perf_undo_pad(&core), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Part 1 played by hand, alone, with two empty stages. A tick is 25 frames, a bar 96000.
    fn take_rig(dir: &Path) -> Rig {
        let mut rig = perf_rig(dir, [SeqTriggerMode::Manual; 2], &[(0, true), (1, true)]);
        let core = &rig.inst.core;
        core.telemetry.midi_in_parts[0].store(1, Ordering::Relaxed);
        let mut cfg = core.performance();
        cfg.quant = crate::performance::PerfQuant::Bar;
        cfg.stages = (0..8).map(|i| (i < 3).then(crate::performance::PerfStage::default)).collect();
        core.set_performance(cfg, false);
        session::perf_press(core, crate::performance::PA_STAGE);
        rig.frames(64);
        rig
    }

    fn note(on: bool, note: u8) -> AudioCommand {
        if on { AudioCommand::NoteOn { channel: 0, note, velocity: 100 } } else { AudioCommand::NoteOff { channel: 0, note } }
    }

    fn hand_made(events: Vec<crate::takes::Event>, bars: u32) -> crate::takes::Takes {
        use crate::takes::{StageTake, Take};
        vec![Some(StageTake { take: Take { part: 0, bars, events }, once: false, quantize: 0, on: true })]
    }

    #[test]
    fn a_take_plays_on_its_frame_in_loop_or_once_and_leaves_nothing() {
        use crate::takes::{self, What::*};
        let dir = temp("take_play");
        let mut rig = take_rig(&dir);
        let core = Arc::clone(&rig.inst.core);
        takes::restore(&core, hand_made(vec![(960, On(60, 100)), (1920, Off(60))], 1));
        core.send(PLAY);
        // beat 2 to beat 3 of each bar
        for bar in 0..3 {
            let first = rig.frames(48_000).expect("silent");
            assert!((24_000..24_080).contains(&first), "bar {bar}: {first}");
            rig.frames(24_000);
            assert_eq!(rig.frames(24_000), None, "bar {bar}: the note goes on");
        }
        // the tempo changes halfway: the take follows
        rig.frames(12_000);
        core.send(AudioCommand::SetBpm(60.0));
        let first = rig.frames(40_000).expect("silent");
        assert!((12_000..25_000).contains(&first), "{first}");
        core.send(AudioCommand::SetBpm(120.0));
        // STOP with the note down, and again from the beginning
        core.send(AudioCommand::SeqTransport { play: false });
        rig.frames(20_000);
        assert_eq!((rig.frames(48_000), rig.voices()), (None, 0));
        takes::set(&core, 0, Some(true), None, None);
        core.send(PLAY);
        assert!((24_000..24_080).contains(&rig.frames(96_000).expect("silent")));
        assert_eq!(rig.frames(96_000), None, "once");
        takes::set(&core, 0, Some(false), None, Some(false));
        rig.frames(64);
        assert_eq!(rig.frames(96_000), None, "off");
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The preset pad that the played part has on: a touch switches the take off, two put it on once, three in loop;
    /// from the next bar. With the take off, a touch is for the part.
    #[test]
    fn the_pad_switches_its_take_once_or_in_loop() {
        use crate::performance::PA_PAD;
        use crate::takes::{self, What::*};
        let dir = temp("take_pad");
        let mut rig = take_rig(&dir);
        let core = Arc::clone(&rig.inst.core);
        let bank = Arc::clone(&rig.inst.bank);
        lock_unpoisoned(&core.shadow_channels)[0].program.name = "First".into();
        session::perf_assign_preset(&core, &bank, 0, 0, None).unwrap();
        session::perf_select(&core, 0);
        let mode = || takes::get(&core, 0).map(|t| (t.on, t.once)).unwrap();
        let part_on = || core.telemetry.perf_on.load(Ordering::Relaxed) & 1 != 0;
        let press = |rig: &mut Rig, action: u8, times: usize| {
            std::thread::sleep(Duration::from_millis(400));
            for _ in 0..times {
                session::perf_press(&core, action);
                rig.frames(500);
            }
        };
        takes::restore(&core, hand_made(vec![(960, On(60, 100)), (1920, Off(60))], 1));
        core.send(PLAY);
        rig.frames(30_000); // the note is down
        // the pad of the part only selects
        press(&mut rig, PA_PAD, 1);
        assert_eq!(mode(), (true, false));
        // off: the note goes on to its end, the next bar is silent; the part stays, for the hands
        press(&mut rig, SLOT_1, 1);
        assert_eq!(mode(), (false, false));
        assert!(core.telemetry.take_waits.load(Ordering::Relaxed));
        assert!(rig.frames(500).is_some());
        rig.frames(96_000 - 31_500 + 64);
        assert!(!core.telemetry.take_waits.load(Ordering::Relaxed) && part_on());
        assert_eq!(rig.frames(50_000), None, "off");
        core.send(note(true, 72));
        assert!(rig.frames(2_000).is_some(), "played by hand");
        core.send(note(false, 72));
        rig.frames(8_000);
        // two touches: a single time from the next bar, then silence, and again
        for _ in 0..2 {
            press(&mut rig, SLOT_1, 2);
            assert_eq!((mode(), takes::on_now(&core, 0)), ((true, true), Some((0, true))));
            rig.frames(96_000 - 60_000 - 1_064);
            assert!((23_900..24_080).contains(&rig.frames(48_000).expect("once")));
            rig.frames(48_000);
            assert_eq!(rig.frames(60_064), None, "played once");
            assert!(takes::on_now(&core, 0).is_none() && part_on());
        }
        // three: in loop
        press(&mut rig, SLOT_1, 3);
        assert_eq!((mode(), takes::on_now(&core, 0)), ((true, false), Some((0, false))));
        rig.frames(96_000 - 60_064 - 1_500);
        for _ in 0..2 {
            assert!((23_900..24_080).contains(&rig.frames(48_000).expect("in loop")));
            rig.frames(48_000);
        }
        // always the same, whatever there was
        for (times, want) in [(2, (true, true)), (2, (true, true)), (3, (true, false)), (3, (true, false)), (1, (false, false)), (3, (true, false))] {
            press(&mut rig, SLOT_1, times);
            assert_eq!(mode(), want, "{times}");
        }
        rig.frames(96_000);
        assert!(part_on());
        // stopped, at once. With the take off already the touch is for the part, that comes back with the take
        core.send(AudioCommand::SeqTransport { play: false });
        rig.frames(20_000);
        press(&mut rig, SLOT_1, 1);
        assert_eq!((mode(), part_on(), core.telemetry.take_waits.load(Ordering::Relaxed)), ((false, false), true, false));
        press(&mut rig, SLOT_1, 1);
        assert_eq!((mode(), part_on()), ((false, false), false));
        press(&mut rig, SLOT_1, 2);
        assert_eq!((mode(), part_on()), ((true, true), true));
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hands_and_take_hold_the_same_note_and_the_pedal() {
        use crate::takes::{self, What::*};
        let dir = temp("take_hands");
        let mut rig = take_rig(&dir);
        let core = Arc::clone(&rig.inst.core);
        takes::restore(&core, hand_made(vec![(0, On(60, 100)), (960, Off(60)), (1920, Pedal(true)), (1920, On(62, 100)), (2000, Off(62)), (2000, Bend(0.5))], 1));
        core.send(PLAY);
        rig.frames(12_000);
        core.send(note(true, 60));
        rig.frames(6_000);
        core.send(note(false, 60)); // the take still has it
        rig.frames(1_000);
        assert!(rig.frames(500).is_some());
        core.send(note(true, 60));
        rig.frames(8_500); // past the end of that of the take
        assert!(rig.frames(500).is_some(), "the hand still has it");
        core.send(note(false, 60));
        rig.frames(2_000);
        assert_eq!(rig.frames(5_000), None);
        // beat 3: a short note with the pedal down until the end of the loop
        rig.frames(48_000);
        assert!(rig.frames(500).is_some());
        // the take of the second time has no hand on it: ends on beat 2, and the pedal is up
        rig.frames(13_000 + 24_000);
        assert_eq!(rig.frames(4_000), None);
        // to a stage without a take, with the note of the take down
        rig.frames(24_000);
        session::perf_press(&core, crate::performance::PA_STAGE + 1);
        rig.frames(60_000);
        assert_eq!((rig.frames(96_000), rig.voices()), (None, 0));
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_pass_records_each_stage() {
        use crate::performance::{PA_STAGE, PA_TAKE};
        use crate::takes::{self, What::*, REC_ARMED, REC_OFF, REC_ON};
        let dir = temp("take_rec");
        let mut rig = take_rig(&dir);
        let core = Arc::clone(&rig.inst.core);
        let heard = || std::thread::sleep(Duration::from_millis(60)); // the control thread
        let state = || core.telemetry.take_state.load(Ordering::Relaxed);
        let events = |i: usize| lock_unpoisoned(&core.takes).takes.get(i).cloned().flatten().map(|t| (t.take.bars, t.take.events));
        session::perf_press(&core, PA_TAKE);
        rig.frames(64);
        assert_eq!(state(), REC_ARMED);
        core.send(PLAY);
        rig.frames(25 * 480);
        assert_eq!(state(), REC_ARMED, "it waits for the first note");
        core.send(note(true, 60));
        rig.frames(25 * 240);
        assert_eq!(state(), REC_ON);
        core.send(note(false, 60));
        // to stage 2: a note a moment before the change belongs to it
        session::perf_press(&core, PA_STAGE + 1);
        rig.frames(96_000 - 25 * 720 - 25 * 40);
        core.send(note(true, 64));
        rig.frames(25 * 40 + 25 * 960);
        core.send(note(false, 64));
        rig.frames(48_000);
        // and back to 1, which plays what was just recorded and isn't written again
        session::perf_press(&core, PA_STAGE);
        rig.frames(24_064);
        heard();
        let near = |a: Option<(u32, Vec<takes::Event>)>, bars: u32, want: &[takes::Event]| {
            let (b, got) = a.expect("no take");
            assert_eq!((b, got.len()), (bars, want.len()), "{got:?}");
            assert!(got.iter().zip(want).all(|(g, w)| g.1 == w.1 && g.0.abs_diff(w.0) <= 1), "{got:?}");
        };
        let one = [(480, On(60, 100)), (720, Off(60))];
        near(events(0), 1, &one);
        near(events(1), 1, &[(0, On(64, 100)), (960, Off(64))]);
        let first = rig.frames(20_000).expect("the take doesn't play");
        assert!((11_800..12_100).contains(&first), "{first}");
        core.send(note(true, 70));
        rig.frames(500);
        core.send(note(false, 70));
        // stage 3 has nothing played on it: no take. REC TAKE ends with the bar
        session::perf_press(&core, PA_STAGE + 2);
        rig.frames(96_000);
        session::perf_press(&core, PA_TAKE);
        rig.frames(1_000);
        assert_eq!(state(), REC_OFF);
        rig.frames(96_000);
        heard();
        assert_eq!((state(), events(2)), (REC_OFF, None));
        near(events(0), 1, &one);

        // saved, read again, and by the versions before
        let setup = session::current_setup(&core, "x");
        let json = serde_json::to_string(&setup).unwrap();
        let back: crate::bank_manager::MultiSetup = serde_json::from_str(&json).unwrap();
        let old: crate::bank_manager::MultiSetup = serde_json::from_str(&json.replacen("\"takes\"", "\"unknown\"", 1)).unwrap();
        assert!(old.takes.is_empty() && back.takes == setup.takes && back.takes[1].is_some());
        // recorded again: a new one, and UNDO
        core.send(AudioCommand::SeqTransport { play: false });
        session::perf_press(&core, PA_STAGE);
        session::perf_press(&core, PA_TAKE);
        core.send(PLAY);
        rig.frames(24_000);
        core.send(note(true, 72));
        rig.frames(24_000);
        core.send(AudioCommand::SeqTransport { play: false });
        rig.frames(64);
        heard();
        near(events(0), 1, &[(960, On(72, 100)), (3840, Off(72))]);
        takes::undo(&core, 0);
        near(events(0), 1, &one);
        takes::undo(&core, 0);
        assert_eq!(events(0).unwrap().1.len(), 2);
        assert_eq!(events(0).unwrap().1[0].1, On(72, 100));
        // a file without takes takes them away
        session::restore_multi_setup(&core, old);
        assert_eq!(events(0), None);
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sound_goes_on_another_part_too() {
        let dir = temp("copy_sound");
        let rig = Rig::new(&dir);
        let core = Arc::clone(&rig.inst.core);
        {
            let chs = &mut lock_unpoisoned(&core.shadow_channels);
            (chs[0].program.name, chs[0].program.filter.cutoff_hz) = ("Mine".into(), 777.0);
            chs[3].program.sequence.normalize();
            chs[3].program.sequence.steps[2].active = true;
            (chs[3].mix.level, chs[3].mix.seq_enabled) = (0.3, true);
        }
        session::set_part_macro(&core, 0, 2, 0.5);
        session::copy_sound(&core, 0, 3).unwrap();
        let chs = lock_unpoisoned(&core.shadow_channels);
        let to = &chs[3];
        assert_eq!((to.program.name.as_str(), to.program.filter.cutoff_hz, to.mix.level, to.mix.seq_enabled, to.program.sequence.steps[2].active), ("Mine", 777.0, 0.3, true, true));
        assert!((core.telemetry.part_macro(3, 2) - 0.5).abs() < 1e-3 && chs[0].program.name == "Mine");
        drop(chs);
        assert!(session::copy_sound(&core, 0, 0).is_err() && session::copy_sound(&core, 0, 16).is_err());
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two pads change places with their parts, in the stages and in the takes too; back, all is as before.
    #[test]
    fn pads_change_places_with_their_parts() {
        use crate::performance::{StagePad, PA_STAGE, PA_STORE};
        use crate::takes::What::*;
        let dir = temp("move_pad");
        let mut rig = take_rig(&dir);
        let core = Arc::clone(&rig.inst.core);
        for (i, name) in ["Solo", "Low"].into_iter().enumerate() {
            let ch = &mut lock_unpoisoned(&core.shadow_channels)[i];
            (ch.program.name, ch.mix.level) = (name.into(), 0.2 + 0.1 * i as f32);
        }
        core.telemetry.ch_preset_idx[0].store(7, Ordering::Relaxed);
        session::set_part_macro(&core, 0, 1, 0.5);
        core.edit_performance(|c| {
            c.pads[7] = Some(PerfPad { part: PERF_DRUMS, on: false, slot: None, seqs: Vec::new(), presets: Vec::new(), params: PerfParam::DEFAULTS });
            c.selected = 0;
        });
        core.set_performance(core.performance().sanitize(), false);
        [PA_STORE, PA_STAGE].into_iter().for_each(|a| session::perf_press(&core, a));
        crate::takes::restore(&core, hand_made(vec![(960, On(60, 100)), (1920, Off(60))], 1));
        let all = || {
            let s = session::current_setup(&core, "");
            let names: Vec<_> = s.channels.iter().take(6).map(|c| (c.program.name.clone(), c.mix.level)).collect();
            let macros: Vec<_> = (0..6).map(|p| (core.telemetry.part_macro(p, 1) * 100.0).round()).collect();
            (names, macros, s.performance, s.takes)
        };
        let parts = || core.performance().pads.iter().map(|p| p.as_ref().map(|p| p.part)).collect::<Vec<_>>();
        let before = all();
        core.send(PLAY);
        rig.frames(500);
        assert!(session::perf_move_pad(&core, 0, 1).is_err(), "while it plays");
        core.send(AudioCommand::SeqTransport { play: false });
        rig.frames(500);

        assert_eq!(session::perf_move_pad(&core, 0, 1), Ok(Some((0, 1))));
        let now = all();
        assert_eq!((now.0[0].0.as_str(), now.0[1].0.as_str(), now.1[0], now.1[1]), ("Low", "Solo", 0.0, 50.0));
        assert!((now.0[1].1 - 0.2).abs() < 1e-6);
        assert_eq!((&parts()[..2], core.performance().selected, core.telemetry.ch_preset_idx[1].load(Ordering::Relaxed)), (&[Some(0), Some(1)][..], 1, 7));
        assert_eq!(now.3[0].as_ref().unwrap().take.part, 1, "the take goes with its sound");
        assert!(matches!(core.performance().stages[0].as_ref().unwrap().pads[1], Some(StagePad { part: 1, .. })));
        assert_eq!(core.telemetry.perf_stage.load(Ordering::Relaxed), 0);
        session::perf_move_pad(&core, 1, 0).unwrap();
        rig.frames(500);
        assert_eq!(all(), before);

        // to a free pad: it becomes the part of that number. With the drums only the pads change
        assert_eq!(session::perf_move_pad(&core, 1, 4), Ok(Some((1, 4))));
        assert_eq!((parts()[1], parts()[4], all().0[4].0.as_str()), (None, Some(4), "Low"));
        assert_eq!(session::perf_move_pad(&core, 4, 7), Ok(None));
        assert_eq!((parts()[4], parts()[7]), (Some(PERF_DRUMS), Some(4)));
        assert!(session::perf_move_pad(&core, 2, 3).is_err() && session::perf_move_pad(&core, 0, 8).is_err());
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Armed, it waits for the first note as long as it takes: the take begins with the bar of that note.
    #[test]
    fn a_recording_begins_with_the_first_note() {
        use crate::performance::PA_TAKE;
        use crate::takes::{self, What::*, REC_ARMED, REC_ENDING, REC_OFF, REC_ON};
        let dir = temp("take_first");
        let mut rig = take_rig(&dir);
        let core = Arc::clone(&rig.inst.core);
        let state = || core.telemetry.take_state.load(Ordering::Relaxed);
        takes::restore(&core, hand_made(vec![(0, On(50, 100)), (3000, Off(50))], 1));
        core.send(PLAY);
        rig.frames(30_000);
        session::perf_press(&core, PA_TAKE);
        // two bars and a beat without playing: nothing is recorded, and the old take goes on
        rig.frames(66_000 + 96_000 + 24_000);
        assert_eq!(state(), REC_ARMED);
        assert!(rig.frames(500).is_some());
        // beat 2 and a bit of the bar now going, 980 ticks: the old one is silent from here
        core.send(note(true, 72));
        rig.frames(12_000);
        core.send(note(false, 72));
        rig.frames(12_000);
        assert_eq!(state(), REC_ON);
        assert_eq!(rig.frames(10_000), None, "the old take goes on");
        session::perf_press(&core, PA_TAKE);
        rig.frames(1_000);
        assert_eq!(state(), REC_ENDING);
        rig.frames(36_564); // the bar is over
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(state(), REC_OFF);
        let got = takes::get(&core, 0).unwrap().take;
        assert_eq!((got.bars, got.events.len()), (1, 2));
        assert!((978..=984).contains(&got.events[0].0) && got.events[0].1 == On(72, 100), "{got:?}");
        // and it plays where it was played
        let first = rig.frames(48_000).expect("silent");
        assert!((24_000..25_000).contains(&first), "{first}");
        // a touch of C while it waits calls it off
        for want in [REC_ARMED, REC_OFF] {
            session::perf_press(&core, PA_TAKE);
            rig.frames(500);
            assert_eq!(state(), want);
        }
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_preset_pad_keeps_the_sound_that_was_saved_or_stored() {
        use crate::performance::{PA_STAGE, PA_STORE};
        let dir = temp("pad_sound");
        let mut rig = take_rig(&dir);
        let core = Arc::clone(&rig.inst.core);
        let bank = Arc::clone(&rig.inst.bank);
        let detune = |v: Option<f32>| {
            let p = &mut lock_unpoisoned(&core.shadow_channels)[0].program;
            p.synth.detune_cents = v.unwrap_or(p.synth.detune_cents);
            p.synth.detune_cents
        };
        let mut press = |action| {
            std::thread::sleep(Duration::from_millis(360)); // two quick ones are another thing
            session::perf_press(&core, action);
            rig.frames(64);
        };
        // P9 and P11, two sounds
        for (slot, cents) in [(0, 5.0), (2, 30.0)] {
            detune(Some(cents));
            lock_unpoisoned(&core.shadow_channels)[0].program.name = format!("Sound {slot}");
            session::perf_assign_preset(&core, &bank, 0, slot, None).unwrap();
        }
        session::perf_select(&core, 0);
        // changed and nothing else: it blinks, and the pad has the one of before
        let unsaved = || {
            // looked at a few times a second, by another thread: two whole rounds from now, however slow
            let from = core.telemetry.pad_watch.load(Ordering::Relaxed);
            while core.telemetry.pad_watch.load(Ordering::Relaxed) < from + 34 {
                std::thread::sleep(Duration::from_millis(10));
            }
            core.telemetry.pads_unsaved.load(Ordering::Relaxed) == 1
        };
        assert!(!unsaved());
        detune(Some(20.0));
        assert!(unsaved());
        press(SLOT_1);
        assert!(!unsaved());
        press(SLOT_1 + 2);
        assert_eq!(detune(None), 30.0);
        // saved as a preset, also with another name
        detune(Some(9.0));
        lock_unpoisoned(&core.shadow_channels)[0].program.name = "New name".into();
        session::keep_on_pad(&core, 0, "Sound 2");
        press(SLOT_1);
        assert_eq!(detune(None), 5.0);
        press(SLOT_1 + 2);
        assert_eq!((detune(None), core.performance().pads[0].as_ref().unwrap().presets[2].as_ref().unwrap().name.as_str()), (9.0, "New name"));
        // STORE is enough
        detune(Some(12.0));
        press(PA_STORE);
        press(PA_STAGE + 4);
        assert!(!unsaved());
        press(SLOT_1);
        press(SLOT_1 + 2);
        assert_eq!(detune(None), 12.0);
        press(SLOT_1);
        press(PA_STAGE + 4);
        assert_eq!((detune(None), unsaved()), (12.0, false), "the encoders of the stage are not a change");
        detune(Some(13.0));
        press(PA_STAGE + 4);
        assert!(unsaved(), "the stage puts back only the encoders");
        // another preset loaded on the part is not the pad's
        detune(Some(50.0));
        lock_unpoisoned(&core.shadow_channels)[0].program.name = "Other".into();
        press(PA_STORE);
        press(PA_STAGE + 5);
        press(SLOT_1);
        press(SLOT_1 + 2);
        assert_eq!(detune(None), 12.0);
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn presets_on_the_played_part_and_controllers_in_a_stage() {
        use crate::performance::{PA_STAGE, PA_STORE};
        let dir = temp("perf_presets");
        let mut rig = slot_rig(&dir, true);
        let core = Arc::clone(&rig.inst.core);
        let bank = Arc::clone(&rig.inst.bank);
        // pad 3: part 4, played
        let mut cfg = core.performance();
        cfg.pads[2] = Some(PerfPad { part: 3, on: true, slot: None, seqs: Vec::new(), presets: Vec::new(), params: PerfParam::DEFAULTS });
        cfg.selected = 2;
        core.set_performance(cfg, false);
        lock_unpoisoned(&core.shadow_channels)[3].program.name = "First".into();
        session::perf_assign_preset(&core, &bank, 2, 0, None).unwrap();
        session::perf_assign_preset(&core, &bank, 2, 3, Some(5)).unwrap();
        assert!(session::perf_assign_preset(&core, &bank, 1, 0, None).is_err() && session::perf_assign_preset(&core, &bank, 6, 0, None).is_err());
        let other = lock_unpoisoned(&bank).load_preset_by_index(5).unwrap();
        let press = |rig: &mut Rig, action| {
            std::thread::sleep(Duration::from_millis(360));
            session::perf_press(&core, action);
            rig.frames(500);
        };
        let now = || {
            let ch = &lock_unpoisoned(&core.shadow_channels)[3];
            (ch.program.name.clone(), ch.program.sequence.clone(), ch.mix.seq_enabled)
        };
        let (_, sequence, armed) = now();
        press(&mut rig, SLOT_1 + 3);
        assert_eq!(now(), (other.name.clone(), sequence.clone(), armed), "only the sound changes");
        assert_eq!(core.performance().pads[2].as_ref().unwrap().slot, Some(3));
        // the active one again: off, and on; the pad of the part only selects
        let is_on = || core.telemetry.perf_on.load(Ordering::Relaxed) & (1 << 3) != 0;
        press(&mut rig, SLOT_1 + 3);
        assert!(!is_on());
        press(&mut rig, SLOT_1 + 3);
        press(&mut rig, PA_PAD + 2);
        assert!(is_on());

        // stage 1: this preset with its cutoff and volume; then all is moved
        let ctl = |pad: usize, k: usize| (pad * PAD_CTLS + k) as u8;
        perf_controls::set(&core, ctl(2, 0), 0.25);
        perf_controls::set(&core, ctl(2, 3), 0.5);
        perf_controls::set(&core, ctl(0, 1), 0.8);
        perf_controls::set(&core, perf_controls::CTL_PAN + 2, 0.2);
        assert!((lock_unpoisoned(&core.shadow_channels)[3].mix.pan + 0.6).abs() < 0.01);
        press(&mut rig, PA_STORE);
        press(&mut rig, PA_STAGE);
        press(&mut rig, SLOT_1);
        assert_eq!(now().0, "First");
        perf_controls::set(&core, ctl(2, 3), 0.1);
        perf_controls::set(&core, ctl(0, 1), 0.2);
        perf_controls::set(&core, perf_controls::CTL_PAN + 2, 0.5);
        assert_eq!(perf_controls::all(&core).pads[2].as_ref().unwrap().ctls[4].text, "C");
        let read = |pad: usize, k: usize| perf_controls::all(&core).pads[pad].as_ref().unwrap().ctls[k].value;
        // playing: on the bar, not before
        core.send(PLAY);
        rig.frames(30_000);
        press(&mut rig, PA_STAGE);
        rig.frames(50_000);
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!((now().0.as_str(), core.telemetry.perf_stage_next.load(Ordering::Relaxed)), ("First", 0));
        assert!((read(0, 1) - 0.2).abs() < 0.01);
        rig.frames(20_000);
        session::perf_tick(&core);
        std::thread::sleep(Duration::from_millis(60)); // or the instance's own thread had it
        assert_eq!((now().0, core.telemetry.perf_stage_next.load(Ordering::Relaxed)), (other.name.clone(), 255));
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(near(read(2, 4), 0.2), "the stage has the pan");
        assert!(near(read(2, 0), 0.25) && near(read(2, 3), 0.5) && near(read(0, 1), 0.8), "{} {} {}", read(2, 0), read(2, 3), read(0, 1));

        // eight encoders of a controller: those of the pad, then others; or one for each pad
        use crate::perf_controls::{knobs, set_knob, KnobPage};
        assert_eq!(core.performance().selected, 2);
        let k = knobs(&core, KnobPage::Part);
        let params: Vec<_> = k.iter().flatten().map(|k| k.param).collect();
        assert_eq!((params.len(), &params[..3]), (8, &[PerfParam::Cutoff, PerfParam::Resonance, PerfParam::Reverb][..]), "played: reverb for density");
        assert!((0..8).all(|i| !params[..i].contains(&params[i])));
        assert_eq!((k[0].as_ref().unwrap().part.as_str(), near(k[0].as_ref().unwrap().value, read(2, 0))), (other.name.as_str(), true));
        set_knob(&core, KnobPage::Part, 0, 0.9);
        assert!(near(read(2, 0), 0.9));
        let pans = knobs(&core, KnobPage::Pan);
        assert!(pans[0].is_some() && pans[2].is_some() && pans[5].is_none());
        set_knob(&core, KnobPage::Pan, 0, 1.0);
        set_knob(&core, KnobPage::Pan, 5, 1.0); // nobody there
        assert_eq!(lock_unpoisoned(&core.shadow_channels)[0].mix.pan, 1.0);

        // a saved performance has the sounds too; those no longer on a pad are left out
        session::perf_assign_preset(&core, &bank, 2, 3, Some(6)).unwrap();
        let setup = session::current_setup(&core, "x");
        assert_eq!(setup.perf_presets.len(), 2);
        let text = serde_json::to_string(&setup).unwrap();
        session::load_performance_multi(&core, "x", serde_json::from_str(&text).unwrap(), &mut DrumConfig::default());
        assert!(core.performance().pads[2].as_ref().unwrap().on, "the played part is ready at the beginning");
        core.send(AudioCommand::SeqTransport { play: false });
        rig.frames(500);
        press(&mut rig, SLOT_1 + 3);
        assert_eq!(now().0, lock_unpoisoned(&bank).load_preset_by_index(6).unwrap().name);

        // its sounds in the bank: only the new names, and without sequences
        lock_unpoisoned(&core.shadow_channels)[0].program.name = "Made Here".into();
        let before = lock_unpoisoned(&bank).list_presets().len();
        let saved = session::performance_sounds_to_bank(&core, &bank).unwrap();
        assert_eq!((saved.added, saved.there), (vec!["Made Here".to_string(), "First".into()], vec![now().0]));
        assert_eq!(lock_unpoisoned(&bank).list_presets().len(), before + 2);
        let made = lock_unpoisoned(&bank).load_preset_by_index(before).unwrap();
        assert!(made.name == "Made Here" && made.sequence.steps.iter().all(|s| !s.active) && !made.seq_armed);
        assert!(session::performance_sounds_to_bank(&core, &bank).unwrap().added.is_empty());
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shift_makes_the_pads_generate_and_select() {
        let dir = temp("perf_shift");
        let rig = slot_rig(&dir, true);
        let core = &rig.inst.core;
        let t = &core.telemetry;
        t.perf_shift.store(true, Ordering::Relaxed);
        session::perf_press(core, SLOT_1 + 3);
        session::perf_press(core, SLOT_1 + 3);
        assert_eq!(t.perf_gen.load(Ordering::Relaxed), 2 * 8 + 3);
        session::perf_press(core, PA_PAD + 1);
        assert_eq!((core.performance().selected, t.perf_pending.load(Ordering::Relaxed)), (1, 0));
        assert!(core.performance().pads[1].as_ref().unwrap().on, "SHIFT switched the part");
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sequence_can_be_heard_before_it_is_chosen() {
        let dir = temp("perf_audition");
        let mut rig = slot_rig(&dir, false); // the pad is off: it is heard all the same
        let core = Arc::clone(&rig.inst.core);
        let other = core.performance().pads[0].as_ref().unwrap().seqs[0].as_ref().unwrap().sequence.clone();
        let step = || core.telemetry.seq_step[0].load(Ordering::Relaxed);
        session::audition_sequence(&core, 0, Some(other.clone()));
        assert!((24_064..24_070).contains(&rig.frames(50_000).unwrap()));
        rig.frames(100_000);
        assert_ne!(step(), crate::sequencer::SEQ_STEP_STOPPED, "it isn't in loop");
        session::audition_sequence(&core, 0, None);
        rig.frames(4_000);
        assert_eq!((rig.voices(), step()), (0, crate::sequencer::SEQ_STEP_STOPPED));
        // PLAY ends it, and the part plays its own sequence
        session::audition_sequence(&core, 0, Some(other.clone()));
        rig.frames(1_000);
        core.send(AudioCommand::PerfToggle { pad: 0 });
        core.send(PLAY);
        assert!((64..70).contains(&rig.frames(20_000).unwrap()));
        // while the part plays there is no trying out
        session::audition_sequence(&core, 0, Some(other));
        rig.frames(76_000 - 2_000);
        let at = rig.frames(20_000);
        assert!(at.is_some_and(|f| (2_064..2_070).contains(&f)), "heard at {at:?}");
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn encoders_and_sliders_move_their_part() {
        let dir = temp("perf_ctl");
        let mut rig = perf_rig(&dir, [SeqTriggerMode::Transport; 2], &[(0, true), (1, true)]);
        let core = Arc::clone(&rig.inst.core);
        // what is set is what is shown, for every parameter
        let mut cfg = core.performance();
        for p in ["Cutoff", "Resonance", "Morph", "Drive", "Attack", "Decay", "Release", "Sub", "Noise", "Detune", "Fm", "Reverb", "Delay",
            "Insert1Mix", "Insert2Mix", "Insert1Param", "Insert2Param", "Compressor", "Gain", "Pan", "Density", "MidiA", "MidiK", "MidiP"] {
            let param: PerfParam = serde_json::from_value(serde_json::json!(p)).unwrap();
            cfg.pads[0].as_mut().unwrap().params[0] = param;
            core.set_performance(cfg.clone(), false);
            for v in [0.0, 0.31, 1.0] {
                perf_controls::set(&core, 0, v);
                let c = perf_controls::all(&core).pads[0].as_ref().unwrap().ctls[0].clone();
                assert!((c.value - v).abs() < 0.06 && !c.text.is_empty(), "{p} {v} -> {}", c.value);
            }
        }
        // DENSITY: the part alone plays less; volume and master
        cfg.pads[0].as_mut().unwrap().params = PerfParam::DEFAULTS;
        core.set_performance(cfg, false);
        perf_controls::set(&core, 0, 1.0);
        perf_controls::set(&core, PAD_CTLS as u8 + 3, 0.0); // part 2 silent
        perf_controls::set(&core, 2, 0.0);
        core.send(PLAY);
        assert_eq!(rig.frames(5_000), None);
        perf_controls::set(&core, 2, 1.0);
        assert!(rig.frames(100_000).is_some());
        perf_controls::set(&core, CTL_MASTER, 0.0);
        rig.frames(5_000);
        assert_eq!(rig.frames(100_000), None);
        // the drums have a density of their own, kept with the performance
        let mut cfg = core.performance();
        cfg.pads[2] = Some(PerfPad { part: PERF_DRUMS, on: true, slot: None, seqs: Vec::new(), presets: Vec::new(), params: PerfParam::DEFAULTS });
        core.set_performance(cfg.clone(), false);
        perf_controls::set(&core, 2 * PAD_CTLS as u8 + 2, 0.25);
        let c = perf_controls::all(&core).pads[2].as_ref().unwrap().ctls[2].clone();
        assert_eq!((c.param, c.value, c.text.as_str()), (Some(PerfParam::Density), 0.25, "25%"));
        core.set_performance(cfg, false); // the page may send an older copy
        assert_eq!(rig.inst.state().multi.performance.unwrap().drum_density, 0.25);
        // a part played live has the reverb in place of DENSITY; a free pad does nothing
        core.send(AudioCommand::SeqArmToggle { channels: 0b11 });
        lock_unpoisoned(&core.shadow_channels)[0].mix.seq_enabled = false;
        assert_eq!(perf_controls::all(&core).pads[0].as_ref().unwrap().ctls[2].param, Some(PerfParam::Reverb));
        perf_controls::set(&core, 7 * PAD_CTLS as u8, 0.5);
        core.telemetry.perf_ctl[0].store(128, Ordering::Relaxed);
        perf_controls::set_from_midi(&core, 0);
        assert_eq!(lock_unpoisoned(&core.shadow_channels)[0].program.filter.cutoff_hz.round(), 20_000.0);
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Modulation Matrix -> GAIN and COMP AMOUNT of the preset's output.
    #[test]
    fn cords_move_the_gain_and_the_compressor() {
        use crate::modulation_matrix::{ModDest, ModMatrixSlot, ModSource};
        let dir = temp("cord_out");
        let mut rig = Rig::new(&dir);
        // level in dB and gain reduction of a held note, with the wheel at `wheel`
        let mut hear = |dest: ModDest, amount: f32, wheel: u8| {
            let mut p = lock_unpoisoned(&rig.inst.core.shadow_channels)[0].program.clone();
            p.fx.slot1.enabled = false;
            p.fx.slot2.enabled = false;
            (p.fx.master_fx1_send, p.fx.master_fx2_send, p.fx.limiter, p.fx.comp_amount, p.fx.amp_gain_db) = (0.0, 0.0, false, 0.0, 0.0);
            p.mod_matrix = [ModMatrixSlot::default(); crate::modulation_matrix::MOD_SLOTS];
            p.mod_matrix[0] = ModMatrixSlot { source: ModSource::ModWheel, amount, dest };
            p.synth.analog_drift = 0.0;
            session::apply_channel_program(&rig.inst.core, 0, p);
            rig.run(40, &[(0, [0xB0, 1, wheel]), (0, [0x90, 48, 127])]);
            let held = rig.run(200, &[]);
            let gr = rig.inst.core.telemetry.ch_comp_gr[0][2].load(Ordering::Relaxed);
            rig.run(400, &[(0, [0x80, 48, 0])]);
            (20.0 * (held.iter().map(|s| s * s).sum::<f32>() / held.len() as f32).sqrt().max(1e-9).log10(), gr)
        };
        let plain = hear(ModDest::AmpGain, -0.5, 0);
        let (down, up) = (hear(ModDest::AmpGain, -0.5, 127), hear(ModDest::AmpGain, 0.25, 127));
        assert!((plain.0 - down.0 - 12.0).abs() < 1.0 && (up.0 - plain.0 - 6.0).abs() < 1.0, "{plain:?} {down:?} {up:?}");
        assert!(hear(ModDest::AmpGain, 1.0, 127).0 - plain.0 < 13.0, "+12 dB at the most, as the knob");
        let (off, on) = (hear(ModDest::CompAmount, 0.9, 0), hear(ModDest::CompAmount, 0.9, 127));
        assert!(off.1 == 0 && on.1 > 300 && (off.0 - plain.0).abs() < 0.5, "{off:?} {on:?}");
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_preset_compressor_evens_out_velocities() {
        let dir = temp("comp");
        let mut rig = Rig::new(&dir);
        let mut spread = |amount: f32| {
            let mut p = lock_unpoisoned(&rig.inst.core.shadow_channels)[0].program.clone();
            p.fx.slot1.enabled = false;
            p.fx.slot2.enabled = false;
            (p.fx.master_fx1_send, p.fx.master_fx2_send, p.fx.limiter, p.fx.comp_amount) = (0.0, 0.0, false, amount);
            session::apply_channel_program(&rig.inst.core, 0, p);
            let [loud, soft] = [127u8, 10].map(|vel| {
                rig.run(40, &[(0, [0x90, 48, vel])]);
                let held = rig.run(20, &[]); // past the attack
                let gr = rig.inst.core.telemetry.ch_comp_gr[0][2].load(Ordering::Relaxed);
                rig.run(400, &[(0, [0x80, 48, 0])]);
                (20.0 * (held.iter().map(|s| s * s).sum::<f32>() / held.len() as f32).sqrt().max(1e-9).log10(), gr)
            });
            (loud.0 - soft.0, loud.1)
        };
        let (plain, compressed) = (spread(0.0), spread(0.9));
        assert_eq!(plain.1, 0);
        assert!(compressed.1 > 300 && plain.0 > 3.0 && compressed.0 < plain.0 * 0.6, "{plain:?} -> {compressed:?}");
        // presets saved before it have it off
        let old: crate::voice_engine::PresetFxConfig = serde_json::from_str("{}").unwrap();
        assert_eq!((old.comp_amount, old.limiter), (0.0, true));
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_instance_has_a_drum_kit() {
        let dir = temp("kit");
        let mut rig = Rig::new(&dir);
        for note in crate::drum_machine::DM_TRACK_NOTES {
            let out = rig.run(8, &[(0, [0x99, note, 110])]);
            assert!(out.iter().any(|s| s.abs() > 0.01), "note {note} is silent");
            rig.run(300, &[(0, [0x89, note, 0])]);
        }
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_performance_is_loaded_on_its_stage_1() {
        use crate::perf_view::{view, StageLook};
        let dir = temp("perf_first_stage");
        let mut rig = Rig::new(&dir);
        let core = Arc::clone(&rig.inst.core);
        let bank = crate::factory::open_banks(&dir);
        let load = |rig: &mut Rig, name: &str, edit: &dyn Fn(&mut PerfConfig)| {
            let mut file = crate::performance_store::load(&dir, name, &bank).unwrap();
            edit(file.multi.performance.as_mut().unwrap());
            session::load_performance_multi(&core, name, file.multi, &mut file.drum);
            session::cue_drums(&core, &file.drum);
            rig.inst.set_drum(file.drum);
            rig.frames(1000);
        };
        // one after the other, with the one before playing
        let names = crate::performance_store::list(&dir);
        assert!(names.len() > 20);
        for name in &names {
            load(&mut rig, name, &|p| p.enabled = true);
            let (v, cfg) = (view(&core), core.performance());
            assert_eq!((v.stages[0], v.playing, perf_controls::all(&core).moved), (StageLook::Current, false, false), "{name}");
            let stage = cfg.stages[0].as_ref().unwrap();
            for (pad, want) in cfg.pads.iter().zip(&stage.pads) {
                let (Some(pad), Some(want)) = (pad, want) else { continue };
                assert_eq!(pad.on, want.on, "{name}: part {}", pad.part);
                if let (true, Some(Some(q))) = (want.on, want.slot.and_then(|s| pad.seqs.get(s as usize))) {
                    let ch = &lock_unpoisoned(&core.shadow_channels)[pad.part as usize];
                    assert!(crate::perf_view::same_steps(&q.sequence, &ch.program.sequence) && ch.mix.seq_enabled, "{name}: part {}", pad.part);
                }
            }
            core.send(PLAY);
            rig.frames(3000);
            assert!(view(&core).playing && view(&core).stages[0] == StageLook::Current, "{name}");
        }
        // without a stage 1, or not on, as before: nothing armed
        for off in [false, true] {
            load(&mut rig, &names[0], &|p| if off { p.enabled = false } else { p.stages[0] = None });
            assert!(core.performance().pads.iter().flatten().all(|p| !p.on || !p.has_sequences()));
            assert_eq!(core.telemetry.perf_stage.load(Ordering::Relaxed), 255);
        }
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn midi_controls_of_the_matrix_are_moved_on_one_part() {
        use crate::modulation_matrix::{ModDest, ModMatrixSlot, ModSource};
        use crate::perf_controls::{knobs, KnobPage};
        let dir = temp("perf_matrix");
        let mut rig = perf_rig(&dir, [SeqTriggerMode::Transport; 2], &[(0, true), (1, true)]);
        let core = Arc::clone(&rig.inst.core);
        lock_unpoisoned(&core.shadow_channels)[0].program.mod_matrix[5] = ModMatrixSlot { source: ModSource::MidiK, amount: 1.0, dest: ModDest::AuxASendScale };
        let mut cfg = core.performance();
        for p in 0..2 {
            cfg.pads[p].as_mut().unwrap().params[1] = PerfParam::MidiK;
        }
        cfg.selected = 0;
        core.set_performance(cfg, false);
        core.send(AudioCommand::SetMacroValue { index: 10, value: 0.2, channels: ALL_PARTS });
        rig.frames(500);
        let shown = |pad: usize| perf_controls::all(&core).pads[pad].as_ref().unwrap().ctls[1].value;
        assert_eq!((shown(0), shown(1)), (0.2, 0.2));
        perf_controls::set(&core, 1, 0.75);
        rig.frames(500);
        // only this part, and the knob MIDI K of the page stays where it is
        let general = || core.telemetry.macro_values[10].load(Ordering::Relaxed);
        assert_eq!((shown(0), shown(1), general()), (0.75, 0.2, 2000));
        assert_eq!(knobs(&core, KnobPage::Part)[1].as_ref().unwrap().name, "K Reverb");
        // a stage has it, and so has what is saved
        let stage = perf_controls::snapshot(&core);
        let saved = serde_json::to_string(&session::current_setup(&core, "x")).unwrap();
        perf_controls::set(&core, 1, 0.1);
        perf_controls::recall(&core, &core.performance(), 0, &stage[0]);
        assert_eq!(shown(0), 0.75);
        core.send(AudioCommand::SetMacroValue { index: 10, value: 0.0, channels: ALL_PARTS });
        rig.frames(500);
        assert_eq!((shown(0), session::own_macros(&core).len()), (0.0, 0));
        session::restore_multi_setup(&core, serde_json::from_str(&saved).unwrap());
        rig.frames(500);
        assert_eq!((shown(0), shown(1), general()), (0.75, 0.2, 2000));
        // a control moved after recalling a stage: its button says that there is something to store
        use crate::perf_view::{view, StageLook};
        use crate::performance::{PA_STAGE, PA_STORE};
        let press = |a: u8| session::perf_press(&core, a);
        (press(PA_STORE), press(PA_STAGE), press(PA_STORE), press(PA_STAGE + 1)); // the same pads twice
        let looks = || (view(&core).stages[0], view(&core).stages[1]);
        assert_eq!(looks(), (StageLook::Stored, StageLook::Current));
        for (ctl, was) in [(1, 0.75), (3, 1.0 / 1.4), (perf_controls::CTL_PAN, 0.5)] {
            let was = if ctl == 3 { perf_controls::volume_of(&core, Some(0)).unwrap() } else { was };
            perf_controls::set(&core, ctl, 0.2);
            assert_eq!((looks(), perf_controls::all(&core).moved), ((StageLook::Stored, StageLook::Edited), true), "{ctl}");
            perf_controls::set(&core, ctl, was); // back where it was
            assert_eq!(looks().1, StageLook::Current, "{ctl}");
        }
        // what no encoder moves isn't in a stage
        lock_unpoisoned(&core.shadow_channels)[0].program.env1.attack_ms = 900.0;
        assert_eq!(looks().1, StageLook::Current);
        // recalled: as it was; stored: as it is
        perf_controls::set(&core, 1, 0.3);
        press(PA_STAGE + 1);
        assert_eq!((looks().1, shown(0)), (StageLook::Current, 0.75));
        perf_controls::set(&core, 1, 0.3);
        (press(PA_STORE), press(PA_STAGE + 1));
        assert_eq!((looks().1, perf_controls::all(&core).moved), (StageLook::Current, false));
        press(PA_STAGE);
        assert_eq!((looks(), shown(0)), ((StageLook::Current, StageLook::Stored), 0.75));

        // another audio device: a new renderer begins from there
        rig.renderer = HostRenderer::new(&core, RenderConfig { sample_rate: 48000.0, channels: 2, dsp_threads: 1, thread_init: None }, 512);
        rig.frames(500);
        assert_eq!((shown(0), shown(1)), (0.75, 0.2));
        drop(rig);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_restored_state_is_the_saved_one() {
        let dir = temp("state");
        let mut a = Rig::new(&dir);
        a.run(1, &[]);
        let mut split = KeyboardSplit::default();
        split.midi_in = 5;
        a.inst.set_split(split);
        let mut drum = DrumConfig::default();
        drum.patterns[2].name = "Test".into();
        a.inst.set_drum(drum);
        a.inst.core.send(AudioCommand::SetMacroValue { index: 3, value: 0.25, channels: ALL_PARTS });
        a.inst.core.send(AudioCommand::SeqArmToggle { channels: 0b10 });
        a.run(2, &[(0, [0xC4, 1, 0])]); // Program Change on part 5
        let loaded = || a.inst.core.telemetry.pc_revision.load(Ordering::Relaxed) > 0;
        for _ in 0..500 {
            if loaded() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(loaded(), "the Program Change was not served");
        a.run(1, &[]);
        let json = serde_json::to_string(&a.inst.state()).unwrap();

        // no renderer has run yet when the host asks the new instance for its state
        let b = HostInstance::new(&dir);
        b.set_state(serde_json::from_str(&json).unwrap());
        let s = b.state();
        assert_eq!(serde_json::to_string(&s).unwrap(), json);
        assert!(s.multi.channels[1].mix.seq_enabled);
        assert_eq!((s.multi.bpm, s.multi.macros[3].value, s.split.midi_in), (100.0, 0.25, 5));
        assert_eq!(s.multi.channels[4].program.name, lock_unpoisoned(&b.bank).list_presets()[1].name);
        drop((a, b));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
