16-channel multitimbral sampler and synthesizer with morphing filters, step sequencers and drum machine. As a standalone app, and on Windows also as a VST3 / CLAP plugin. **The first complete version**: from the sound to the finished track, without leaving the program.

**1.0.1** corrects the listening of the **Master** page: a band of the equalizer turned up is now heard louder, where before all the rest went down. The files it made were right.

## New since 0.9.0

- **Performance**: a page to play live, with a general PLAY, 16 touch pads, sequences and presets on the pads, eight stages with their names, fade in, fade out and stop at the end of the measure. 19 demo performances, with thirty new keys, bells and plucks to play.
- **Master** (app): from a recording to a file to publish. Loudness for streaming, clubs or CD, true-peak limiter, equalizer on the spectrum with a live view, compressor in three bands, and A / B against the original at the same loudness.
- **REC** (app): what you hear in a 24-bit WAV, or in 32-bit float before the limiter, for a master.
- **Sequence Library**: yours and 450 of the factory, with search, categories, listening, MIDI files in and out. A new Step Sequencer panel, with **recording from the keyboard**.
- **Pattern Library** for the drums: yours and about 150 of the factory, MIDI in and out, and **VARIATION**, which makes new patterns from any of them.
- **Two new drum kits**, acoustic and percussion, beside the electronic one.
- **Setlist** (app): MP3, WAV and FLAC tracks with a crossfade, each with its performance.
- **Novation Launchkey MK4** (app) without any MIDI Learn: pads, faders, encoders, display, Record, presets and performances.
- Several MIDI inputs with a role each, a compressor.
- **Without the mouse**: a key for each page (F1–F12), **Q** / **W** for the presets, **A** arms the sequencer, **T** what starts it, **K** STAY / FOLLOW, **S** opens it, **B** the tempo, **Ctrl+S** saves.
- **New guides**: [Performance](https://github.com/swina/sycore-z16/blob/v1.0.1/docs/manual/PERFORMANCE.md), [Launchkey](https://github.com/swina/sycore-z16/blob/v1.0.1/docs/manual/LAUNCHKEY.md), [Master](https://github.com/swina/sycore-z16/blob/v1.0.1/docs/manual/MASTER.md).
- **Changed**: a preset that plays samples is now silent on the keys its zones don't cover; the oscillators were heard there.

Everything is in `CHANGES.md` and in the [manual](https://github.com/swina/sycore-z16/blob/v1.0.1/docs/manual/MANUAL.md).

## Download

| System | File |
|---|---|
| **Windows 10 / 11** (64-bit) | `…-windows-x64-setup.exe`: app, VST3 and CLAP, choose what to install |
| Windows, plugins only | `…-windows-x64-plugins.zip`: copy by hand to `C:\Program Files\Common Files\VST3` and `…\CLAP` |
| **macOS** (Apple Silicon and Intel), *experimental* | `…-macos-universal.dmg`: app |
| **Linux** (64-bit), *experimental* | `…-linux-x64.AppImage` or `….deb`: app |
| Sounds | `Z-16_Factory_2026.z16`: already inside the program; only needed to import it again from *BANKS* |

The macOS and Linux versions are built and pass the engine tests, but nobody has tried them on a real computer yet: reports are welcome in *Issues*.

## First start

The files are not signed with a paid certificate yet, so the system warns about an unknown developer:

- **Windows**: *More info* → *Run anyway*.
- **macOS**: open the app once, then *System Settings → Privacy & Security → Open Anyway*.
- **Linux AppImage**: make it executable (`chmod +x`).

`SHA256SUMS.txt` lets you check the downloads.

## License

Copyright (C) 2026 Antonio Nardone. Free software, GNU GPL v3 or later. The source code of this version is in this repository, at this tag. Music made with Z-16 is yours, with no obligation.

## Your samples, your responsibility

Load and share only SoundFonts, banks and samples you have the right to use. See the README.
