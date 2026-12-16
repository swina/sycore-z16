# Changes

Every change, newest first, with date and branch.

## 2026-12-16 · main — Main panel shows the layer

- Main panel: when the selected part shares its MIDI IN with other parts, "LAYER > 1-2-3"
  appears under the category (current part underlined, MIDI IN shown beside it).

## 2026-12-16 · main — Narrower MIXER columns; smaller VOICE encoders

- MIXER: MUTE / SOLO buttons and the MIDI IN combo narrower (headers M / S / IN).
- VOICE & FILTER (KNOBS): encoders 62 px (52 px on ENV / LFO) and tighter rows, so the page
  fits without scrolling.

## 2026-12-16 · main — VOICE & FILTER: large encoders (KNOBS mode)

- KNOBS mode on the VOICE & FILTER page: encoders much larger (76 px, 64 px on ENV / LFO),
  each with the parameter name above and its value below.
- Packed in grids: FILTER MORPH / CUTOFF / RESONANCE / DRIVE on one row; OSC SUB / NOISE /
  DETUNE / FM AMT / FM RATIO in 3 columns; ENV 3 x 2; LFO RATE + DELAY side by side.
  SLIDERS mode unchanged. MORPH label shortened to "MORPH A↔B".

## 2026-12-16 · main — Layers: several parts on one MIDI IN

- MIXER: new MIDI IN column. Each part (CH 1..16) chooses the MIDI channel it listens to
  (default: its own). Parts set to the same MIDI IN play together as a layer, e.g.
  CH 1 + CH 2 + CH 3 on MIDI IN 1. Layered parts are highlighted, rerouted ones in cyan.
- Notes, pitch bend, aftertouch, mod wheel, sustain, All Notes Off and Program Change go to
  every part on that MIDI IN (untick PC on the layer parts to keep their presets).
  Saved with the channel mix; changing it releases the part's held notes.

## 2026-12-16 · main — SEQ enable/disable; notes play normally again

- The SEQ button on the main panel enables / disables the channel's sequencer (MANUAL: starts
  it; TRANSPORT / KEY: armed, outlined until it plays); the "SEQ ▸" label opens the page.
  PLAY on the page enables it too. Saved with the channel mix, off by default.
- Fix: MIDI notes were taken by the sequencer whenever KEY FOLLOW was set (also with the
  sequence stopped, and FOLLOW stays with a sequence across presets), so they didn't sound.
  Now FOLLOW takes notes only while the sequence plays and TRIGGER KEY only when the
  sequencer is enabled; a note off goes where its note on went (no stuck notes).
- Transport Start / Stop acts only on enabled sequencers.

## 2026-12-16 · main — Sequencers follow external MIDI clock

- SEQ CLOCK (SEQ page, saved): AUTO locks the sequencers to incoming MIDI clock (24 PPQN):
  every step is placed on the clock grid (swing and all rates included), so they don't drift;
  without clock (1/4 s) they run on the internal clock. INTERNAL ignores the clock timing.
- MIDI Start resets the clock count (step 1 on the downbeat); Continue resumes.
- EXT next to BPM in the top bar while the external clock drives.

## 2026-12-16 · main — Sequence P1–P8 routes

- Each P1–P8 has its own DEST (any Modulation Matrix destination) and DEPTH, saved with the
  sequence: they keep working when presets change and come back with sequences reloaded from
  the session. They add to the preset's matrix (SEQ P1–P8 remain available as matrix sources).
- The PARAMETER LANE shows each P's destination; VOICE & FILTER dots include these routes.

## 2026-12-15 · main — MIXER: Program Change per channel

- PC checkbox per channel in the MIXER (on by default): unticked, MIDI Program Change on that
  channel is ignored (logged as "PC OFF" in the MIDI monitor). Saved with the channel mix.

## 2026-12-15 · main — BPM in the top bar

- The top bar always shows the current tempo in BPM (from the engine: internal BPM or the
  tempo followed from MIDI clock).

## 2026-12-15 · main — Sequence session window

- OPEN SESSION opens a window with the stored / generated sequences: select one to preview it
  (mini piano roll, velocities, rate, style, key), RELOAD it on the current channel
  (double-click works too) or DELETE it (confirm).

## 2026-12-15 · main — LATCH on the main panel

- LATCH per MIDI CH (main panel rail): notes stay on after the keys are released, HOLD 1–6
  notes; FIFO releases the oldest for a new note, BLOCK ignores new notes while full.
  Playing a latched note retriggers it; LATCH off or PANIC releases all. Works with MIDI,
  the app keyboard and the sequencer's KEY / FOLLOW modes; saved with the channel mix.

## 2026-12-15 · main — Velocity generation, lane position, scrollbars

- Generator VELOCITY: RANDOM / RAMP UP / RAMP DOWN / TRIANGLE / SINE between VEL MIN and
  VEL MAX (was random in each style's range); REGENERATE VELOCITY changes only velocities.
  Accents still add to the velocity when the step plays.
- PARAMETER LANE moved right before the STEP PARAMETERS generation.
- Minimal dark scrollbars (thin, low contrast) everywhere.

## 2026-12-15 · main — Sequencer page: collapsible sections, direct audition

- PARAMETER LANE, STEP editor and STEP PARAMETERS generation are collapsible, collapsed by
  default; clicking a note name opens the step editor.
- Step audition (dragging a note, AUDITION, note name) plays the note directly: in KEY /
  FOLLOW mode it no longer starts or transposes the sequence (it played the first steps).

## 2026-12-15 · main — Sequencer RATE values

- RATE from 1/128 to 4/1 with triplets (T) and dotted (.) values: 1/128, 1/64T, 1/64, 1/64.,
  1/32T, 1/32, 1/32., 1/16, 1/16T, 1/16., 1/8, 1/8T, 1/8., 1/4, 1/4T, 1/4., 1/2, 1/2., 1/1,
  2/1, 3/1, 4/1 (exact fractions; existing presets keep their rate).

## 2026-12-15 · main — Generator: Berlin School and bass styles

- New GENERATE styles ported from sycore-refactor seq-gen: Berlin School (a running line,
  root pedal under a repeated 3–8 step cell that phases against the bar) and the bass lines
  Root-5-Oct, Offbeat, Acid Slide (accents and slides) and Walking (quarter-note walk).

## 2026-12-15 · main — SEQ DENSITY

- Global, live SEQ DENSITY (SEQ page) with a MIDI CC (number or LEARN): lower values thin
  the weakest active steps of each bar out (16ths first, then 8ths, beats, half bar); the
  pattern and the generator's DENSITY are unchanged. Value and CC kept in device_config.json.

## 2026-12-15 · main — Sequencer: step columns, carry-over, session, step parameters

- Step columns as in docs/sequencer-steps.png: draggable note bar on an auto-scaled range
  (active steps), note name, velocity bar (red = accent), M mutes the step, pages A–D.
- A loaded preset without an active sequence keeps the channel's sequence.
- Sequence session (`seq_session.json`): every GENERATE is kept, STORE CURRENT keeps the
  edited one, RECALL brings it back (trigger / modes stay the channel's).
- 8 parameters per step (P1–P8): parameter lane to draw them, generated with GENERATE
  (shapes random / ramps / triangle / sine, base, amount) or alone with REGENERATE
  PARAMETERS; new Modulation Matrix sources SEQ P1–P8.

## 2026-12-15 · main — Sequencer trigger and key modes; CHANGES.md as UTF-8

- TRIGGER: MANUAL (PLAY / learned trigger), TRANSPORT (MIDI Start/Continue/Stop),
  KEY (plays while a note is held on the channel).
- KEY: STAY (fixed key) or FOLLOW (the received note transposes the sequence from ROOT;
  Generate sets ROOT to the generated key). In KEY / FOLLOW the channel's notes drive
  the sequence and don't sound on their own.

## 2026-12-15 · main — Step sequencer

- Per-preset step sequencer (SEQ button on the main panel rail): up to 64 steps in pages
  of 16, up to 4 notes per step, velocity, gate, probability, accent, tie; length, rate,
  direction, swing, transpose. Saved with the preset.
- Played sample-accurately in the audio engine; start / stop from the page or a learned
  MIDI CC / note (MIDI LEARN, any or one MIDI channel).
- Sequence generator ported from sycore-refactor seq-gen: styles, keys, scales, density,
  Weighted / Euclid / Random rhythm, melodic line with motif, chords / alt, arpeggio.

## 2026-12-15 · main — Banks, presets and main panel

- Main panel: FILTER (cutoff, resonance) and ENV 1 (attack, sustain) knobs plus all 16
  MIDI A–P controllers on two rows, sized to the window; the display shows the AMP ADSR
  while the ENV knobs move. PAGE A/B removed; SAVE, COPY and MATRIX on the bottom rail.
- BANKS & PRESETS button in the toolbar; double-click a preset to load it; favorites
  (star per preset, `favorites.json`) and a FAVORITES filter.
- The last active bank (`last_bank.json`) and the 16 channels (`last_session.x3multi.json`,
  saved every 5 s when changed and on exit) are restored at startup.
- Unsaved preset changes marked with `*`; a blocking modal while presets are saved;
  COPY saves the current state as "<name> COPY"; SAVE asks for the category.
- VOICE & FILTER parameters routed in the Modulation Matrix show a dot; MIDI A–P already
  used are marked in the matrix source lists; larger matrix text.
- EXPORT CC .JSON: all MIDI CC assignments and their routings as a JSON file.
- E4B MERGE TO BANK shows a progress modal (preset n / total, sample extraction).

## 2026-12-15 · main — MIDI and audio devices

- The audio driver / device / sample rate / buffer and the MIDI input are saved
  (`device_config.json`) and restored at startup, the MIDI port by name
  (tolerant to case and the Windows "2- " prefix).
- Live MIDI Monitor off by default and at every launch (MONITOR: ON/OFF); when off the
  MIDI thread formats and queues nothing. Cyan MON LED in the top bar while it is on.

## 2026-12-15 · main — Sample engine: FLAC and seamless loops

- Samples can be `.flac` as well as `.wav` (SFZ import, WAV/FLAC folder import, ADD ZONE).
- Loop points are read from the RIFF `smpl` chunk of WAV files and from FLAC files that
  keep it (`riff` metadata); SFZ `loop_start` / `loop_end` still win.
- Fixed the loop crossfade: it blended into the audio *after* `loop_start` and then jumped
  back, clicking on every pass (a buzz on short loops). It now blends the audio before
  `loop_start`; `loop_end` is inclusive.
- SFZ import reports why samples fail instead of skipping them silently.
