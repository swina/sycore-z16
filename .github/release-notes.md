16-channel multitimbral sampler and synthesizer with morphing filters, step sequencers and drum machine. As a standalone app, and on Windows also as a VST3 / CLAP plugin. From the sound to the finished track, without leaving the program.

## New in 1.1.1

- **PERFORMANCE, encoders**: they can move the **MIDI A–P** controls that the sound's Modulation Matrix uses, on their part only (right-click, *Moves*). Beside reverb, delay and the inserts it says when one of these controls has them.
- **PERFORMANCE, stages**: the button blinks slowly also when an encoder, a pan or a volume was moved and isn't stored. A performance is loaded on its **stage 1**, and **PLAY** begins from there.
- The values that a controller gives to one part are saved, and stay when the audio device changes.
- **Cloud Harbour**, a new version of the demo. It comes with a new installation; who has 1.1.0 keeps the old one.
- A performance saved with an encoder on MIDI A–P doesn't open in 1.1.0.

## What is in it

- **Sounds**: 16 parts and 128 voices, synthesis and samples (`.E4B`, `.SF2`, `.SFZ`, `.WAV`, `.FLAC`), morphing filters, modulation matrix, effects, compressor. Eight stereo outputs.
- **Performance**: a page to play live, with a general PLAY and 16 touch pads: parts above, their sequences and sounds below. Eight **stages** with their names bring back a whole combination in time, and the first one is ready when a performance is loaded. Encoders (on the MIDI controls of the sound's modulation matrix too), volume and **PAN** for each part, **SOLO**, fade in, fade out and stop at the end of the measure.
- **26 demo performances**, from Berlin School to rock, funk, reggae and techno, and **NEW…** to begin your own: empty, or from a template in the key you choose.
- **A sequencer for each part**, with a generator and recording from the keyboard, and a **Sequence Library**: yours and 600 of the factory, with search, listening, MIDI files in and out.
- **Drum Machine** with three kits (electronic, acoustic, percussion) and a **Pattern Library**: yours and about 200 of the factory, MIDI in and out, and **VARIATION**, which makes new patterns from any of them.
- **REC** and **Master** (app): what you hear in a 24-bit WAV, then a file to publish: loudness for streaming, clubs or CD, true-peak limiter, equalizer, compressor in three bands, A / B against the original at the same loudness, and **MP3**.
- **Setlist** (app): MP3, WAV and FLAC tracks with a crossfade, each with its performance.
- **Novation Launchkey MK4** (app) without any MIDI Learn: it plays the performance, and the rack too. MIDI Learn for any other controller.
- **Without the mouse**: a key for each page (F1–F12), **Q** / **W** for the presets, **S** the sequencer, **O** solo, **Ctrl+S** saves, and more in the manual.
- **Guides**: [Performance](https://github.com/swina/sycore-z16/blob/v1.1.1/docs/manual/PERFORMANCE.md), [Launchkey](https://github.com/swina/sycore-z16/blob/v1.1.1/docs/manual/LAUNCHKEY.md), [Drum Machine](https://github.com/swina/sycore-z16/blob/v1.1.1/docs/manual/DRUM_MACHINE.md), [Master](https://github.com/swina/sycore-z16/blob/v1.1.1/docs/manual/MASTER.md).

Everything is in the [manual](https://github.com/swina/sycore-z16/blob/v1.1.1/docs/manual/MANUAL.md), and every change in `CHANGES.md`. If you tried an earlier build, the demos you have stay as they are: the new ones come with a new installation.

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

## Code signing policy

The files aren't signed yet: the project is applying for free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org). Roles and privacy: [Code signing policy](https://github.com/swina/sycore-z16#code-signing-policy).

## License

Copyright (C) 2026 Antonio Nardone. Free software, GNU GPL v3 or later. The source code of this version is in this repository, at this tag. Music made with Z-16 is yours, with no obligation.

## Your samples, your responsibility

Load and share only SoundFonts, banks and samples you have the right to use. See the README.
