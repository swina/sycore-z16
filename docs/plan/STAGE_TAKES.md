# Plan: a take for each stage

State: **not started**. Written 2026-12-30, on branch `stage-takes` (from `seq-record`).

## Aim

In PERFORMANCE, what is played on the keyboard on the played part (P01, MIDI channel 1) is recorded for the stage that is on, and comes back with
that stage. Free playing with its own timing, not steps: the step sequencer has at most 64 steps of 4 notes, and no wheels or pedal.

## Decided

- **Loop or once**: chosen for each stage. Loop at first.
- A new recording **replaces** the take of that stage. No overdub for now. One **undo**.
- The take keeps what was played. **Quantize** (OFF, 1/16, 1/8) only in playback, for each stage: it can always be taken off.
- Playing over a take adds to it, and doesn't stop it.

## How it is used

1. **REC TAKE**, beside the stages: it blinks, armed. With the transport stopped, recording begins with PLAY; while it plays, at the next bar.
2. Play. The stages can be changed meanwhile: each one gets its own take, so a whole song is recorded in one go. A stage already recorded in this
   pass plays its take when it comes again, and isn't written over.
3. **REC TAKE** again, or STOP: it ends. The take is as long as the bars it was recorded on.
4. A stage with a take has a mark. Right-click on it: **LOOP / ONCE**, **QUANTIZE**, **TAKE ON / OFF**, **UNDO**, **DELETE TAKE**.

- The stage must be stored before: without a stage on, REC TAKE says so.
- A stage where nothing was played keeps the take it had.
- STORE on a stage keeps its take, as it keeps its name.
- Touching the stage that is on puts its controls back, as now: the take goes on.
- MIDI Learn for REC TAKE: a new action after `DL_SEQ_STEP` (the numbers are in the saved files). The Launchkey later.

## What is recorded

Notes with velocity, pitch bend, modulation wheel, sustain pedal, channel pressure, and the presets chosen on pads 9-16. Not the encoders and
volumes: they are in the stage. With a KEYBOARD SPLIT, what reaches the played part.

## Design

**Data** (`core/src/takes.rs`)

- `Take { part, bars, events: [{ at, what }] }`, `at` in ticks (960 a quarter) from the beginning of the take: it follows the tempo.
- `StageTake { take, once, quantize, on }`, eight of them. Limits: 64 bars, 8192 events; bend and wheels thinned to what changes.
- **Not in `PerfConfig`**: the page sends that back whole at every change (`perf_set`), and an old copy would wipe a take just recorded. In
  `EngineCore` and in `MultiSetup`, beside `perf_presets`; so they are also in the session, in the two sides (rack / PERFORMANCE) and in the plugin.
  The page gets only a summary: which stages, bars, settings.
- In the performance file it is one more field, empty by default. Older versions open the file and ignore it, but lose the takes if they save it.

**Clock** (`PerfRuntime`)

- It counts the 16ths, and has the frames to the next one: a method gives the position in ticks, also inside a 16th, with the DAW's clock too.
- A take begins on the 16th where its stage begins, which with *change* at 1/4 may not be a bar. The control thread completes a stage every 10 ms
  (`perf_tick`): too late for the notes. So the stage number goes to the engine with the change, and the take begins on that frame.

**Recording**, in the audio thread, where the commands of the keyboard arrive (`drain_commands`)

- The position is the one at which the note is heard. In the app that is the audio block (3-10 ms), as in playing.
- Into a buffer allocated before; at the end it goes to the control thread, which makes the take: no memory asked for in the audio thread.
- Only from MIDI and the page's keys: the sequencers don't pass from there.
- At the end, a note still down is closed at the end of the take. A key down before the beginning is left out.
- A note played up to 1/32 before the first bar counts as on the first beat.

**Playback**, in the audio thread

- `frames_to_event` also for the takes: events fall on the exact sample, like the sequences.
- The take has its own list of notes held. The end of its note doesn't cut the same note held by hand, nor the other way round.
- **Pedal**: down if either has it down. **Bend and wheels**: the last one moved; at the end of the loop, those of the take go back to rest.
- At the end of the loop, on a change of stage, at STOP, with TAKE OFF and when the pad goes off: its notes are let go and the pedal comes up.
- With `once` it plays once each time the stage comes on.
- Quantize moves the beginning of a note and its end by the same amount: the length stays.
- A **preset** in a take is asked of the control thread, as now from the pads: up to about 10 ms late.
- While a stage is recorded its old take is silent.

## Points to mind

- The played part changes (MIDI IN, another pad): the take has its part, and is left alone if that is not on the same pad, as `StagePad` does.
- SOLO, mute, fade out and *stop at the end of the bar* must hold for the take as for the sequences.
- PLAY in the middle of a DAW project, and a DAW that loops: position from the clock, and no hanging notes on a jump.
- With *Now* as change, stages can begin inside a 16th: the take begins there.
- A take of 64 bars in the file: about 400 KB at the most; the list of the performances mustn't read it.
- The arpeggiator-like key modes (KEY / FOLLOW): the notes of the take must not move the sequences of other parts. To check in `latch_note_on`.

## Steps

1. **Engine**: data, clock in ticks, playback. Tests with a take written by hand: exact samples, loop, once, change of stage, same note by hand and
   by take, pedal, tempo changed halfway, DAW clock, STOP without hanging notes.
2. **Recording**: engine, control thread, a pass over more stages, undo, saving and loading; a file of 1.1.1 opens as before.
3. **Page**: REC TAKE, mark and menu of the stage, MIDI Learn. In the plugin too.
4. Manual, guide to PERFORMANCE, CHANGES. Then, perhaps: a demo with takes, the Launchkey, overdub, export to a MIDI file.

After step 2 it can be tried by ear, with a button only.

## To decide

- **One pass over more stages** (as written above), or REC TAKE for one stage at a time. Proposed: one pass.
- **Count-in**: a bar of click before PLAY when it is armed from stopped. Proposed: no, the drums or a sequence give the time; to add if missed.
