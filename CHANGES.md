# Changes

Every change, newest first, with date and branch.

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
