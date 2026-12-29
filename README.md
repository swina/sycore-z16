# SY.CORE Z-16

**[z16.sycore.app](https://z16.sycore.app/)** · [Download](https://github.com/swina/sycore-z16/releases/latest) · [Video: a live performance with a Launchkey MK4](https://youtu.be/PdvstNhmnCw)

<img src="web/z16-screenshot.png"/>

**SY.CORE Z-16** is a standalone Tauri v2 desktop 16-channel multitimbral polyphonic synthesizer & sampler inspired by the hardware rack samplers of the 1990s. It combines a zero-allocation, lock-free native Rust DSP engine (`cpal`, `midir`, `crossbeam-channel`, `hound`) with **flexible multi-out audio bus routing**, a **6/12-pole morphing filter bank**, a **24-slot modulation matrix** with `MIDI A`–`MIDI P` macro controls, and native **`.e4b`**, **`.sfz`**, and **`.wav` multisample folder** importers.

## Architecture

- **`core/`** (`z16-core`) — the engine: DSP, sequencer, drum machine, MIDI parser, presets / banks, importers. No audio device, MIDI port or UI.
- **`src-tauri/`** — the standalone app: `z16-core` on an audio device (`cpal`) and MIDI ports (`midir`), with the UI in `web/`.
- **`plugin/`** — the native VST3 / CLAP plugin (`z16-core` inside the DAW, with the same UI in a webview; see `plugin/README.md`).
- **`bridge/`** — the Universal Bridge plugin, which plays the running app inside a DAW.

Main modules (in `core/src/`, unless noted):

- **`audio_engine.rs`** — Lock-free real-time renderer (the `cpal` device I/O, WASAPI / optional ASIO / JACK, is in `src-tauri/src/audio_engine.rs`), 8 independent stereo output buses (`OUT 1/2` .. `OUT 15/16`) plus mono direct outputs (`M1`..`M8`), bounds-safe interleaved hardware channel mapping with optional 2-channel downmix, 2 Aux FX buses (`FX A` Stereo Chorus/Delay, `FX B` Algorithmic Reverb) with selectable return bus, per-bus master gain + transparent soft-limiter, and 60fps real-time telemetry streaming.
- **`zplane_filter.rs`** — 6-to-12-pole cascaded stereo biquad filter bank interpolating continuously between two spectral models (`Frame A` and `Frame B`, e.g., *LP 24dB Resonant* -> *Vocal Formant Ah/Ee/Oo*, *Phaser Notch*, *Metallic Comb*) via `MORPH` (-1.0..+1.0), logarithmic `CUTOFF` (20Hz–20kHz), `RESONANCE`, and inter-stage nonlinear `DRIVE`.
- **`voice_engine.rs`** — 128-voice dynamic shared polyphony pool across 16 MIDI channels with smart voice stealing, 4-point cubic Hermite resampling, click-free crossfaded looping, key/velocity zone mapping, internal multi-waveform synth engine (Saw, Square, Sine, Sub, Noise, FM Bell), plus native **`.sfz`** and **`.wav` folder** auto-mapping importers.
- **`e4b_importer.rs`** — Native binary **`.e4b` (FORM / E4B0 IFF)** bank parser extracting `TOC1` / `E4P1` presets, key/velocity zone mappings, loop markers, root keys, and `E4S1` / raw 16-bit PCM sample waveforms (supporting both big-endian EOS hardware banks and little-endian Emulator X conversions).
- **`modulation_matrix.rs`** — Per-channel 3 × 5-stage DADSR envelopes, 2 × multi-waveform LFOs (free-running or MIDI Clock synced), 24-slot modulation matrix, and 16 global `MIDI A`–`MIDI P` macros with instant MIDI Learn.
- **`midi_parser.rs`** — 16-channel multitimbral MIDI input; the `midir` ports are in `src-tauri/src/midi_router.rs` (Notes, Velocity, Pitch Bend, ModWheel, Aftertouch, Sustain CC64, All Notes/Sound Off, per-channel Program Change, MIDI Clock BPM sync, MIDI Learn).
- **`bank_manager.rs`** — JSON Channel Preset & Multi-Setup persistence (including multi-out bus routing, aux sends, and `MIDI A–P` CC maps) with 4 built-in factory presets (*Morph Acid Lead*, *Formant Choir Pad*, *Analog Sub Bass*, *Metallic FM Keys*).
- **`session.rs`** — Puts presets, Multi-Setups, split and drum machine on the engine; Program Change worker.
- **`sequencer.rs`** - Per-channel step sequencer. `SeqPattern` is part of a `ChannelProgram`, so a sequence is saved and loaded with its preset. `SeqRuntime` is the playback state that lives in the audio thread (`RtDspState`): the clock is counted in samples, so steps land sample-accurately and never depend on the UI. Generation happens in the UI (port of the sycore-refactor seq-gen); the engine only plays what it is given.
P1-P8 autogenerative parameters for each step

## Your samples, your responsibility

**SY.CORE Z-16 does not check who owns the sounds you load.** SoundFonts (`.sf2`), `.e4b`, `.sfz`, `.wav`, `.flac` and `.z16` files are loaded by you, at your own responsibility:

- **Load only material you have the right to use**: made by you, bought, or released under a license that covers your use.
- **Sharing is a separate right.** Being allowed to play a SoundFont or a sample library does not mean you may redistribute it. Presets saved with *Collect Samples*, exported banks and `.z16` packs contain **copies of the samples**: before giving them to anyone, make sure the license allows it.
- **Commercial music** made with third-party sounds follows the license of those sounds.

The author of SY.CORE Z-16 provides no license for third-party content and accepts no liability for the content users load, export or share.

## License

SY.CORE Z-16 is free software: **GNU General Public License, version 3 or later** ([LICENSE](LICENSE)).

**Copyright (C) 2026 Antonio Nardone**, who conceived and developed SY.CORE Z-16.

- **Your music is yours.** Whatever you play, record and sell with Z-16 is not covered by this license: use it commercially with no obligation (the samples you load follow [their own license](#your-samples-your-responsibility)).
- **Use, study, change and share the program**, also at work.
- **No closed versions.** Whoever distributes Z-16 or something built on its code, for free or for money, must give the recipients the complete source code under this same license, keep the copyright notices and say what was changed.
- **The name is not included.** *SY.CORE* and *Z-16* identify this project: a modified version needs another name.
- **No warranty**, as stated in the license.

The libraries used are listed with their licenses in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).

## Privacy

SY.CORE Z-16 does not contact any server and does not collect data: sounds, settings and the interface's fonts are on your computer. Only the *User manual* button opens a web page, in your browser.

## Code signing policy

The Windows files are not signed yet: this project is applying for free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- Committer, reviewer and approver: [swina](https://github.com/swina). Every release is approved by hand.
- The files are built by [GitHub Actions](https://github.com/swina/sycore-z16/actions/workflows/release.yml) from the source code at the release's tag. `SHA256SUMS.txt`, in each release, lets you check the downloads.
- Privacy: this program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it. The Windows setup downloads Microsoft WebView2 from Microsoft if it is missing.
- To remove it: *Settings → Apps*, or `uninstall.exe` in its folder. Your sounds and settings stay.

## Trademarks and compatibility

SY.CORE Z-16 is an independent product, not affiliated with, sponsored or endorsed by any other manufacturer. The import of `.e4b` banks is offered for compatibility with files that users already own. *E-mu*, *Emulator* and all other names cited to describe compatibility belong to their respective owners. *ASIO* is a trademark of Steinberg Media Technologies GmbH; *VST* is a trademark of Steinberg Media Technologies GmbH.

The Steinberg ASIO SDK is not included in this repository. To build with ASIO, download it from [Steinberg](https://www.steinberg.net/asiosdk) (it is available under the GPL v3), and unpack it in `src-tauri/vendor/asio_sdk`.

## Documentation

[User manual](docs/manual/MANUAL.md) · Guides: [Performance](docs/manual/PERFORMANCE.md), [Performance with a Launchkey MK4](docs/manual/LAUNCHKEY.md), [Other MIDI keyboards](docs/manual/KEYBOARDS.md), [Master](docs/manual/MASTER.md), [Drum Machine](docs/manual/DRUM_MACHINE.md)

For developers, plans and specifications: [docs/dev](docs/dev).

## Build & Run

```bash
cd sycore-z16
npx @tauri-apps/cli@2 dev
```

### Production Build
```bash
# Default (WASAPI on Windows, CoreAudio on macOS, ALSA on Linux)
npx @tauri-apps/cli@2 build

# Windows with Steinberg ASIO support (app, plugins and setup, in dist\)
powershell -ExecutionPolicy Bypass -File installer\build-windows.ps1 -Asio

# Linux with JACK support
npx @tauri-apps/cli@2 build --features jack
```

The Windows setup (app, VST3, CLAP) and the release files for every system: see [docs/dev/RELEASING.md](docs/dev/RELEASING.md).

### Factory Sounds Pack

49 presets without samples, installed as a bank at the first start. To import it again: [Z-16_Factory_2026.z16](packs/Z-16_Factory_2026.z16).
