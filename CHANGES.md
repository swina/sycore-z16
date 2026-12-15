# Changes

Every change, newest first, with date and branch.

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
