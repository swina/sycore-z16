# SY.CORE Z-16 plugin (VST3 / CLAP)

The Z-16 engine (`core/`) as an instrument inside the DAW; the standalone app is not needed while it
plays. Its window is the app's own page (`web/`) in a webview.

## Build

```sh
cd plugin
cargo xtask bundle z16-plugin --release
# -> target/bundled/SY.CORE Z-16.vst3  and  target/bundled/SY.CORE Z-16.clap
```

The Windows setup (`installer/`) installs both. By hand: copy `SY.CORE Z-16.vst3` to `C:\Program Files\Common Files\VST3\` and
`SY.CORE Z-16.clap` to `C:\Program Files\Common Files\CLAP\`. macOS: `~/Library/Audio/Plug-Ins/VST3/`
and `CLAP/`.

## Use

1. Insert **SY.CORE Z-16** in the DAW: a new instance starts from the app's last session (or from the
   factory presets if the app was never used). Later changes in the app don't reach it.
2. Edit the sounds in the plugin's window.
3. The DAW project saves the whole state: parts, mix, buses, macros, split, drum machine, learned
   controls. Samples are saved as file paths, not embedded: the project needs them on the same disk.

- **MIDI**: channel 1–16 = the parts listening to it, as in the app. Program Change picks presets
  from the app's active bank in CLAP hosts (VST3 has no Program Change events).
- **Outputs**: *Multi-Out 16* (main Out 1-2 + 7 stereo ports) or *Stereo*.
- **Transport**: host tempo; play / stop drives the sequencers in TRANSPORT mode and the drum machine
  if its TRANSPORT is on.
- **Parameters**: *Macro A–P* (MIDI A–P) and *Macro CH* (All or one MIDI channel). A part keeps its
  own macro values until a parameter is moved.

It renders on the
host's audio thread, one thread per instance.

## Window

`z16/src/editor.rs` opens `web/index.html` with `wry` (WebView2 on Windows, WKWebView on macOS) as a
child of the host's window; `shim.js` replaces Tauri's `invoke` / `Channel`, and the calls go to
`core/src/commands.rs` and `commands_files.rs`. The page is laid out for 1200 × 800 and scaled to the
window.

- Everything the app's page does works here, except what belongs to the DAW (tempo, audio and MIDI
  devices) and the choice of the banks folder, which is made in the app.
- **In the project**: parts, mix, buses, split, drum machine, learned controls, current bank.
  **Shared with the app** and the other instances: banks, presets, categories, favorites, templates,
  sequence session, drum presets. Files are replaced in one step, and the lists edited in two windows
  are merged when saved.
- Moving a macro knob in the page moves the host's *Macro* parameter.
- An open file dialog doesn't stop the page, but the plugin's window can't finish closing until the
  dialog is closed.
- Linux: not done (X11 needs a GTK loop). macOS: not tried (file dialogs may need the main thread).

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
