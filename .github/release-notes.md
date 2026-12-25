**Public beta.** 16-channel multitimbral sampler and synthesizer with morphing filters, step sequencers and drum machine. As a standalone app, and on Windows also as a VST3 / CLAP plugin.

## New in 0.10.1

- **Performance**: a page to play live, with a general PLAY, 16 touch pads, sequences and presets on the pads, eight stages with their names, and an autofill for each drum pattern. The encoders can move the GAIN of a part too. 19 demo performances, with thirty new keys, bells and plucks to play.
- **Novation Launchkey MK4** without any MIDI Learn: pads, faders, encoders, display, Record, and ▲ ▼ to change performance (app).
- **Setlist**: MP3, WAV and FLAC tracks with a crossfade, each with its performance (app).
- **REC**: what you hear in a 24-bit WAV (app).
- Several MIDI inputs with a role each, a compressor.
- **Without the mouse**: a key for each page (F1–F12), PageUp / PageDown for the presets, **S** for the sequencer, **T** for what starts it, **B** for the tempo, which is now written in the top bar.
- **Changed**: a preset that plays samples is now silent on the keys its zones don't cover; the oscillators were heard there.

Everything is in `CHANGES.md` and in the manual.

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
