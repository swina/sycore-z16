# SY.CORE Z-16 plugin (VST3 / CLAP)

The Z-16 engine (`core/`) as an instrument inside the DAW; the standalone app is not needed while it
plays. Its window is the app's own page (`web/`) in a webview — **a trial**: see *Window* below.

## Build

```sh
cd plugin
cargo xtask bundle z16-plugin --release
# -> target/bundled/SY.CORE Z-16.vst3  and  target/bundled/SY.CORE Z-16.clap
```

Install (Windows): copy `SY.CORE Z-16.vst3` to `C:\Program Files\Common Files\VST3\` and
`SY.CORE Z-16.clap` to `C:\Program Files\Common Files\CLAP\`. macOS: `~/Library/Audio/Plug-Ins/VST3/`
and `CLAP/`.

## Use

1. Set up the 16 parts in the standalone app and wait a few seconds (it saves its session every 5 s).
2. Insert **SY.CORE Z-16** in the DAW: a new instance starts from that session (or from the factory
   presets if the app was never used). Later changes in the app don't reach it.
3. The DAW project saves the whole state: parts, mix, buses, macros, split, drum machine, learned
   controls. Samples are saved as file paths, not embedded: the project needs them on the same disk.

- **MIDI**: channel 1–16 = the parts listening to it, as in the app. Program Change picks presets
  from the app's active bank in CLAP hosts (VST3 has no Program Change events).
- **Outputs**: *Multi-Out 16* (main Out 1-2 + 7 stereo ports) or *Stereo*.
- **Transport**: host tempo; play / stop drives the sequencers in TRANSPORT mode and the drum machine
  if its TRANSPORT is on.
- **Parameters**: *Macro A–P* (MIDI A–P) and *Macro CH* (All or one MIDI channel). A part keeps its
  own macro values until a parameter is moved.

The plugin only reads the app's data folder (it creates missing default files). It renders on the
host's audio thread, one thread per instance.

## Window (trial)

`z16/src/editor.rs` opens `web/index.html` with `wry` (WebView2 on Windows, WKWebView on macOS) as a
child of the host's window; `shim.js` replaces Tauri's `invoke` / `Channel`, and the calls go to
`core/src/commands.rs`. The page is laid out for 1200 × 800 and scaled to the window.

- Works: parts, voice, filter, FX, mod matrix, generator, mixer, buses, sequencers, drums, split, MIDI
  Learn, choosing banks and loading presets. Changes belong to the instance and its DAW project.
- Not yet (a message says so): saving presets, editing banks, zones, templates and drum presets, and
  everything that opens a file dialog. BPM, audio and MIDI devices are the DAW's.
- The host's *Macro* parameters don't follow the knobs moved in the page yet.
- Linux: not done (X11 needs a GTK loop). macOS: not tried.

On Windows the page is created by a timer just after the host's call: WebView2 runs the message loop
while it starts, and the host could otherwise call the plugin again with its locks held.

## Check without a DAW

```sh
cargo run --example probe --release -- "target/bundled/SY.CORE Z-16.clap"
```

`--gui` checks the window instead (Windows). Without it, the probe plays, saves, restores in a second instance beside the first, compares the renders and unloads the
plugin. It covers CLAP only.

## Notes

- Never change `CLAP_ID` / `VST3_CLASS_ID`: DAW projects find the plugin by them.
- Each instance loads its own copy of the samples.
