# SY.CORE Z-16 as a VST3 / CLAP plugin — plan (nice-plug)

Status: **steps 1 and 2 done** (2026-12-23, branch `plugin-native`): the engine is in `core/` (`z16-core`) and the plugin without GUI in `plugin/` (see `plugin/README.md`). Tested in a DAW (VST3, save / reopen, multi-out, export). The GUI (step 4) is the app's page in a webview, with all its commands. Windows setup and release workflow done (`docs/RELEASING.md`). To do next: samples shared between instances, signing, macOS. See also `bridge/README.md`: the **Universal Bridge** plugin (2026-12-21) already plays the standalone Z-16 inside a DAW via shared memory; a native plugin build remains the longer-term option.

## Why nice-plug

- [NIH-plug](https://github.com/robbert-vdh/nih-plug) is in maintenance mode; its README points to
  **nice-plug**, a community fork that is now a separate project.
- Main repo: `codeberg.org/RustAudio/nice-plug` (read-only GitHub mirror). Published on crates.io
  (0.4.2 as of 2026-09); Rust crate name `nice_plug`.
- License: framework **ISC**; VST3 bindings via the [`vst3`](https://docs.rs/crate/vst3/0.3.0) crate
  (coupler-rs), **MIT OR Apache-2.0** → no GPL constraint (unlike nih-plug's `vst3-sys`).
- API almost identical to nih-plug: `#[derive(Params)]`, `FloatParam` / `IntParam` / `EnumParam`,
  `#[id]`, `#[persist]`, `#[nested]`. Export macros are `nice_export_<api>!` (check exact VST3 /
  CLAP names in the crate docs).
- Features we need: note expression, MIDI CC, pitch bend, SysEx (CLAP + VST3); variable number of
  output ports (multi-out buses); optional sample-accurate automation; standalone build (JACK).
- GUI adapters: `nice-plug-egui`, `nice-plug-iced`, `nice-plug-slint` (WIP), third-party
  `vizia-plug`, anything on baseview. **No webview adapter.**
- Bundling: `cargo xtask bundle <crate> --release` (or `cargo-nice-plug`).
- Risks: declared **experimental**, recent large API changes; tested on Linux / Windows, limited
  macOS. Pin the version (`nice-plug = "=0.4.2"`) and expect API churn on upgrades.

## Starting point in this codebase

- The engine is pure Rust and lock-free; the real-time core is `RtDspState`
  (`src-tauri/src/audio_engine.rs`, `render_chunk` / `render_block_f32`), driven by commands over
  `crossbeam_channel`. **cpal** is only used to open the output stream, **midir** only in
  `midi_router.rs`, **tauri** only in `lib.rs`.
- So the job is mostly re-organisation, not a rewrite.

## Plan

### 1. Extract `z16-core` (≈70% of the work, framework-independent)

Cargo workspace:

| crate | contents | deps |
|---|---|---|
| `z16-core` | `voice_engine`, `zplane_filter`, `modulation_matrix`, `sequencer`, `RtDspState` + FX, bank/preset formats, importers (E4B, SF2, SFZ, zip, `.z16` packs) | no cpal / midir / tauri |
| `src-tauri` | current desktop app | `z16-core` + cpal + midir + tauri |
| `z16-plugin` | nice-plug plugin | `z16-core` + nice-plug |

Done: `EngineCore` (control plane) + `EngineRenderer` (audio thread) in `core/src/audio_engine.rs`,
`session.rs` for whole-state operations. The three crates stay separate (path dependencies, no root
workspace), so the app's build output and the CI paths don't change. The process CPU affinity stays
in the app: a plugin passes `thread_init: None`, `dsp_threads: 1`.

Check: `render_is_deterministic` renders a fixed performance and prints a fingerprint of the samples
(`cargo test --manifest-path core/Cargo.toml fingerprint -- --nocapture`); it was the same before and
after the extraction.

### 2. Minimal plugin (no GUI)

- `initialize()`: sample rate + max block size → engine; load the active bank / multi and samples
  here (never in `process()`).
- `process()`: host note / CC / pitch-bend events → same path `midi_router` uses today; render into
  the host buffers. The engine renders interleaved stereo, nice-plug gives per-channel slices →
  adapter, or a render variant that writes per channel.
- Parameters: the 16 macros **MIDI A–P** (already mod-matrix sources, so each preset decides what
  they do) + a few globals (master volume, …).
- State in the DAW project: `#[persist]` field with the serialized multi-setup (same JSON as
  multis). Sample paths absolute or bank references in the data folder; `.z16` packs help
  portability.
- Export CLAP + VST3, test in a DAW.

Done, with multi-out and the host transport of step 3: `core/src/host.rs` (`HostInstance`, shared
with the Universal Bridge for the rendering) and `plugin/z16`.

### 3. Host integration

- Multi-out: the output buses as additional output ports.
- Sequencer synced to host tempo and transport position.
- Program change / preset switch through a background task (nice-plug executor), not on the audio
  thread.

### 4. GUI

- Start with a reduced **egui** panel: preset browser, macros A–P, part levels.
- Deep editing stays in the standalone app, which shares the same banks.
- Reusing `web/index.html` would need a custom webview integration (no adapter) — evaluate later.

## Constraints to keep in mind

- Audio thread: no allocation, locks, I/O or sample loading in `process()`.
- DSP worker threads: inside a host they fight the host scheduler → single-threaded mode as the
  plugin default (option for multi-thread).
- Every plugin instance runs its own 16-part engine; consider a lighter "1 part" mode for
  one-instrument-per-track use.
- Sample memory per instance: share loaded sample buffers between instances (process-wide cache)
  if several instances use the same banks.

## References

- nice-plug README: <https://docs.rs/crate/nice-plug/0.2.3/source/README.md>
- nice-plug on docs.rs: <https://docs.rs/crate/nice-plug/latest>
- nice-plug template: <https://codeberg.org/RustAudio/nice-plug-template>
- GitHub mirror: <https://github.com/sekwah41/nice-plug>
- vst3 crate (MIT OR Apache-2.0): <https://docs.rs/crate/vst3/0.3.0>
- NIH-plug (maintenance mode): <https://github.com/robbert-vdh/nih-plug>
