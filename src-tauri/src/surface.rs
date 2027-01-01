//! What a keyboard with pads, faders, encoders and buttons does in the app, whichever it is. The module
//! of a keyboard (`launchkey`) turns its messages into [`Action`]s, and draws with its own lights and
//! displays what `perf_view` and `rack_control` say.
//!
//! While a PERFORMANCE is on it plays that; otherwise the rack: parts, volumes, presets, drums.

use crate::audio_engine::AudioEngine;
use crossbeam_channel::Sender;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::Arc;
use z16_core::audio_engine::AudioCommand;
use z16_core::perf_controls::{self, KnobPage, CTL_MASTER, ENCODERS, KNOBS, PAD_CTLS};
use z16_core::performance::{PA_ENABLE, PA_NEXT, PA_PAD, PA_PLAY, PA_PREV, PA_STAGE, PERF_PADS};
use z16_core::rack_control;
use z16_core::session::Control;

/// The volumes of eight pads or parts, and the master
pub const FADERS: usize = 9;
/// Of an encoder from one end to the other
const TURN_STEPS: f32 = 100.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// 0..=15, the upper row first, and how hard
    Pad(usize, u8),
    PadUp(usize),
    Play,
    Stop,
    Rec,
    /// The pad, or the part, before (-1) or after (1)
    Track(i32),
    /// The preset before or after
    Preset(i32),
    /// The two arrows beside the pads: another performance; in the rack, up and down in the parts
    Arrow(i32),
    /// Under the faders: the stages and STORE; in the rack the mutes, and SEQ
    Button(usize),
    /// Which one, and where it is (0..=127)
    Fader(usize, u8),
    Knob(usize, u8),
    /// A pot, that the app can't tell where it should be: it waits for the value as a fader does
    Pot(usize, u8),
    /// An encoder that says only how much it was turned
    Turn(usize, i32),
    /// From the PERFORMANCE to the rack, and back
    Switch,
}

/// The hands on a keyboard: one for each that is connected.
pub struct Hands {
    core: Arc<AudioEngine>,
    press: Sender<Control>,
    /// Arrows not seen yet (down: +1): who has the display chooses the performance
    arrows: Arc<AtomicI32>,
    /// The rack was asked for: the keyboard is ours also with the PERFORMANCE off
    rack: Arc<AtomicBool>,
    faders: [Option<u8>; FADERS],
    pots: [Option<u8>; KNOBS],
    /// Sounds of the drums that a pad holds
    held: [Option<(usize, u8)>; rack_control::PADS],
}

impl Hands {
    pub fn new(core: Arc<AudioEngine>, press: Sender<Control>, arrows: Arc<AtomicI32>, rack: Arc<AtomicBool>) -> Self {
        Self { core, press, arrows, rack, faders: [None; FADERS], pots: [None; KNOBS], held: [None; rack_control::PADS] }
    }

    /// The arrows pressed since the last time.
    pub fn take_arrows(&self) -> i32 {
        self.arrows.swap(0, Ordering::Relaxed)
    }

    /// `page`: what the encoders move in the mode they are in, `None` if they aren't ours.
    pub fn act(&mut self, action: Action, page: Option<KnobPage>) {
        let core = &self.core;
        let t = &core.telemetry;
        let perform = |a: u8| {
            let _ = self.press.try_send(Control::Perform(a));
        };
        // a pad let go ends its sound, also if a performance was put on meanwhile
        if let Action::Pad(i, _) | Action::PadUp(i) = action {
            if let Some(h) = self.held.get_mut(i).and_then(Option::take) {
                rack_control::release(core, h);
            }
        }
        // the same in both
        match action {
            Action::Rec => {
                t.perf_rec.fetch_add(1, Ordering::Relaxed);
                return;
            }
            Action::Preset(by) => {
                t.perf_preset.fetch_add(by, Ordering::Relaxed);
                return;
            }
            Action::Knob(i, v) => {
                if let Some(page) = page {
                    perf_controls::set_knob(core, page, i, v as f32 / 127.0);
                }
                return;
            }
            Action::Turn(i, by) => {
                let now = page.and_then(|p| Some((p, perf_controls::knob_value(core, p, i)?)));
                if let Some((page, now)) = now {
                    perf_controls::set_knob(core, page, i, now + by as f32 / TURN_STEPS);
                }
                return;
            }
            Action::Pot(i, v) => {
                let was = self.pots.get_mut(i).and_then(|p| p.replace(v));
                let now = page.and_then(|p| Some((p, perf_controls::knob_value(core, p, i)?)));
                if let Some((page, _)) = now.filter(|(_, now)| takes_hold(was, v, now * 127.0)) {
                    perf_controls::set_knob(core, page, i, v as f32 / 127.0);
                }
                return;
            }
            Action::Fader(i, v) => return self.fader(i, v),
            Action::PadUp(_) => return,
            Action::Switch => {
                if in_performance(core) {
                    self.rack.store(true, Ordering::Relaxed); // before it is off, or the keyboard would be given back
                } else {
                    t.rack.ask(rack_control::Ask::Performance);
                }
                return perform(PA_ENABLE);
            }
            _ => {}
        }
        let playing = t.perf_playing.load(Ordering::Relaxed);
        if in_performance(core) {
            match action {
                Action::Pad(i, _) => perform(PA_PAD + i as u8),
                Action::Stop if !playing => {}
                Action::Play | Action::Stop => perform(PA_PLAY),
                Action::Track(by) => perform(if by < 0 { PA_PREV } else { PA_NEXT }),
                Action::Arrow(by) => {
                    self.arrows.fetch_add(by, Ordering::Relaxed);
                }
                // the ninth is STORE, which comes after the stages
                Action::Button(n) => perform(PA_STAGE + n as u8),
                _ => {}
            }
            return;
        }
        match action {
            Action::Pad(i, velocity) => self.held[i] = rack_control::press_pad(core, i, velocity),
            // the drums may be playing alone
            Action::Play => core.send(AudioCommand::SeqTransport { play: !(playing || t.dm_playing.load(Ordering::Relaxed)) }),
            Action::Stop => core.send(AudioCommand::SeqTransport { play: false }),
            Action::Track(by) => rack_control::step_part(core, by),
            Action::Arrow(by) => rack_control::set_bank(core, by > 0),
            Action::Button(n) if n < rack_control::BANK => rack_control::toggle_mute(core, t.rack.of_bank(n)),
            Action::Button(_) => rack_control::arm(core),
            _ => {}
        }
    }

    /// A fader does nothing until it reaches the volume there is: the sound never jumps.
    fn fader(&mut self, i: usize, v: u8) {
        let Some(hand) = self.faders.get_mut(i) else { return };
        let was = hand.replace(v);
        let Some(now) = volume(&self.core, i) else { return };
        if !takes_hold(was, v, now * 127.0) {
            return;
        }
        let core = &self.core;
        let to = v as f32 / 127.0;
        if i >= PERF_PADS {
            perf_controls::set(core, CTL_MASTER, to);
            core.telemetry.rack.rev.fetch_add(1, Ordering::Relaxed);
        } else if in_performance(core) {
            perf_controls::set(core, (i * PAD_CTLS + ENCODERS) as u8, to);
        } else {
            rack_control::set_volume(core, core.telemetry.rack.of_bank(i), to);
        }
        core.telemetry.perf_ctl_rev.fetch_add(1, Ordering::Relaxed);
    }
}

impl Drop for Hands {
    fn drop(&mut self) {
        self.held.iter_mut().filter_map(Option::take).for_each(|h| rack_control::release(&self.core, h));
    }
}

pub fn in_performance(core: &AudioEngine) -> bool {
    core.performance_on()
}

/// Where the volume of a fader is, 0..1; `None`: it has none.
pub fn volume(core: &AudioEngine, i: usize) -> Option<f32> {
    if i >= PERF_PADS {
        perf_controls::volume_of(core, None)
    } else if in_performance(core) {
        perf_controls::volume_of(core, Some(i))
    } else {
        Some(rack_control::volume(core, core.telemetry.rack.of_bank(i)))
    }
}

/// What a fader is, for a display.
pub fn fader_name(core: &AudioEngine, i: usize) -> String {
    match i {
        _ if i >= PERF_PADS => "Master".into(),
        _ if in_performance(core) => format!("Pad {}", i + 1),
        _ => format!("Part {}", core.telemetry.rack.of_bank(i) + 1),
    }
}

fn takes_hold(was: Option<u8>, v: u8, now: f32) -> bool {
    let v = v as f32;
    let was = was.map_or(v, |w| w as f32);
    (was.min(v) - 2.0..=was.max(v) + 2.0).contains(&now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossbeam_channel::{unbounded, Receiver};
    use z16_core::performance::{PerfConfig, PA_STORE};
    use z16_core::rack_control::Ask;
    use z16_core::voice_engine::ChannelRuntime;
    use crate::audio_engine::AudioCpuConfig;

    fn hands() -> (Hands, Receiver<Control>) {
        let core = Arc::new(AudioEngine::new(std::array::from_fn(|_| ChannelRuntime::default()), AudioCpuConfig::default()));
        let (tx, rx) = unbounded();
        (Hands::new(core, tx, Arc::default(), Arc::default()), rx)
    }

    #[test]
    fn the_same_keys_play_the_performance_or_the_rack() {
        let (mut h, rx) = hands();
        let core = Arc::clone(&h.core);
        let done = |rx: &Receiver<Control>| rx.try_iter().map(|c| if let Control::Perform(a) = c { a } else { 255 }).collect::<Vec<_>>();
        let on = |on: bool| core.set_performance(PerfConfig { enabled: on, ..core.performance() }, false);
        let all = [Action::Pad(3, 90), Action::PadUp(3), Action::Play, Action::Stop, Action::Track(1), Action::Track(-1), Action::Button(2), Action::Button(8), Action::Arrow(1)];

        on(true);
        all.into_iter().for_each(|a| h.act(a, None));
        assert_eq!(done(&rx), [PA_PAD + 3, PA_PLAY, PA_NEXT, PA_PREV, PA_STAGE + 2, PA_STORE], "STOP does nothing when stopped");
        assert_eq!((h.arrows.swap(0, Ordering::Relaxed), core.telemetry.rack.asks.1.try_iter().count()), (1, 0));

        on(false);
        all.into_iter().for_each(|a| h.act(a, None));
        assert!(done(&rx).is_empty() && h.arrows.load(Ordering::Relaxed) == 0);
        let rack = &core.telemetry.rack;
        assert_eq!(rack.asks.1.try_iter().collect::<Vec<_>>(), [Ask::Part(3), Ask::Part(4), Ask::Part(3), Ask::Arm]);
        assert_eq!((rack.part(), rack.of_bank(0)), (3, 8));
        assert!(rack_control::changed(&core).mixes[2].mute, "pressed before the arrow: of the first eight");

        // faders: of the bank, once they have reached the volume
        assert_eq!((fader_name(&core, 1), fader_name(&core, 8)), ("Part 10".into(), "Master".into()));
        let at = volume(&core, 1).unwrap();
        h.act(Action::Fader(1, 0), None);
        assert_eq!(volume(&core, 1), Some(at));
        h.act(Action::Fader(1, 127), None);
        assert_eq!((volume(&core, 1), volume(&core, 0)), (Some(1.0), Some(at)));
        // the encoders only in a mode of ours
        let cutoff = || rack_control::changed(&core).filter.cutoff_hz;
        let was = cutoff();
        h.act(Action::Knob(0, 0), None);
        assert_eq!(cutoff(), was);
        h.act(Action::Knob(0, 0), Some(KnobPage::Part));
        assert!((cutoff() - 20.0).abs() < 0.1);
        // a pot waits for the value, a relative encoder goes on from it
        h.act(Action::Pot(0, 127), Some(KnobPage::Part));
        assert!((cutoff() - 20.0).abs() < 0.1);
        h.act(Action::Pot(0, 0), Some(KnobPage::Part));
        h.act(Action::Pot(0, 64), Some(KnobPage::Part));
        let half = cutoff();
        assert!(half > 500.0);
        h.act(Action::Turn(0, 5), Some(KnobPage::Part));
        assert!(cutoff() > half * 1.3);
        h.act(Action::Turn(0, -5), Some(KnobPage::Part));
        assert!((cutoff() - half).abs() < 1.0);
        // PERFORMANCE and back; only going to the rack asks to keep the keyboard
        h.act(Action::Switch, None);
        assert_eq!((done(&rx), rack.asks.1.try_iter().collect::<Vec<_>>(), h.rack.load(Ordering::Relaxed)), (vec![PA_ENABLE], vec![Ask::Performance], false));
        on(true);
        h.act(Action::Switch, None);
        assert_eq!((done(&rx), rack.asks.1.try_iter().count(), h.rack.load(Ordering::Relaxed)), (vec![PA_ENABLE], 0, true));
        on(false);
        // a drum sound is held until its pad is let go
        rack.drums.store(true, Ordering::Relaxed);
        h.act(Action::Pad(8, 100), None);
        assert_eq!(h.held[8], Some((9, 36)));
        on(true);
        h.act(Action::PadUp(8), None);
        assert_eq!(h.held[8], None);
    }

    #[test]
    fn a_fader_waits_for_the_volume_to_come_under_it() {
        assert!(!takes_hold(None, 10, 90.0) && !takes_hold(Some(10), 60, 90.0) && takes_hold(Some(60), 100, 90.0) && takes_hold(Some(100), 101, 100.0));
    }
}
