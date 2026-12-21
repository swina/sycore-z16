# Universal Bridge (VST3 / CLAP)

**One plugin binary for every standalone app.** It is built once, and you ship it next to any app
that speaks the `ubridge-ipc` protocol. In the DAW, the plugin sends the host's MIDI, transport and
optional audio input to the running app over shared memory. The app renders the block
**synchronously** and returns the audio:

- no added latency (the plugin reports 0), and offline bounce / freeze render correctly
- the app keeps its own UI, data and sample memory, and the DAW stays light
- the plugin has no DSP of its own and needs no rebuild when an app changes

```
DAW ── Universal Bridge.vst3/.clap ──(shared memory + events)── standalone app (BridgeServer)
         MIDI · transport · audio in   ─────────▶   render N frames
         audio out (2 or 16 ch)        ◀─────────
```

## Layout

| path | what |
|---|---|
| `ipc/` | `ubridge-ipc`: wire format (`layout.rs`), OS layer, registry, **server** (app side), **client** (plugin side) |
| `plugin/` | `universal-bridge`: the nice-plug plugin (VST3 + CLAP) |
| `xtask/` | bundler (`cargo xtask bundle`) |

The `bridge/` folder is a self-contained Cargo workspace, so it can move to its own repository unchanged.

## Build the plugin (once)

```sh
cd bridge
cargo xtask bundle universal-bridge --release
# -> target/bundled/Universal Bridge.vst3  and  target/bundled/Universal Bridge.clap
```

Install: copy `Universal Bridge.vst3` to `C:\Program Files\Common Files\VST3\` (macOS
`~/Library/Audio/Plug-Ins/VST3/`), and `Universal Bridge.clap` to `C:\Program Files\Common Files\CLAP\`
(macOS `~/Library/Audio/Plug-Ins/CLAP/`).

## Use in a DAW

1. Start the standalone app (it registers itself).
2. Insert **Universal Bridge** as an instrument. It attaches to the first free app and stores that
   app's id in the project, so on reload it reconnects to the same app.
3. While attached, the app closes its own audio device and plays through the DAW. When the plugin
   is removed, or the DAW closes or crashes, the app reopens its device by itself.

Audio layouts: **Multi-Out 16** (default: main Out 1-2 + 7 stereo aux ports Out 3-4 … 15-16),
**Stereo** and **Stereo In/Out** (for effect apps). Hosts that cannot choose a layout (e.g. Ableton
Live) use the default. In Live the extra outputs appear on other audio tracks under
*Audio From → <bridge track> → Out 3-4 …*.

Parameters: **Macro A … Macro P** (0–100 %), automatable and mappable in the DAW. Only the ones you
move are sent, so the app keeps its own values until then (in Z-16 they drive the macros MIDI A–P).
**Macro CH** (All / CH 1 … CH 16) picks the MIDI channel they act on: *All* = every part, *CH n* =
only the parts MIDI channel n reaches. It applies to macros moved after it is set. MIDI CCs sent on
a channel (e.g. clip envelopes) always stay on their own channel.

Multitimbral use in Ableton Live: route each MIDI track with *MIDI To → bridge track → CH n*, and
set the bridge track's own **Monitor to Off** (or *MIDI From → No Input*). Otherwise Live also sends
that track's input to the plugin on channel 1, and the keyboard plays twice.

MIDI: the host's channels pass unchanged. While attached, Z-16 ignores its own hardware MIDI IN:
the DAW is the only source, and it resumes when the plugin is removed. Sequencers in *Transport*
mode follow the DAW's play/stop on every part whose trigger is Transport, whatever its MIDI channel.
If the app is not running, the plugin outputs silence and retries every 0.5 s.

Test without a DAW: `cargo run -p ubridge-ipc --example probe --release [app-id]` lists the apps,
plays a note through one for a second, and prints the peak level and the round-trip time.

## Add the bridge to an app (Rust)

```toml
ubridge-ipc = { path = "../bridge/ipc" }   # or a git dependency
```

```rust
use ubridge_ipc::{AppInfo, Block, BridgeHandler, BridgeServer, SessionInfo};

struct MyBridge { /* engine handle */ }

impl BridgeHandler for MyBridge {
    fn attach(&mut self, s: &SessionInfo) -> bool {
        // stop your audio device, build the engine at s.sample_rate / s.max_frames
        true
    }
    fn detach(&mut self) { /* restart your audio device */ }
    fn process(&mut self, b: &mut Block<'_>) {
        // b.events (MIDI 1.0, frame-stamped), b.transport, b.input(ch), b.output(ch) (zeroed)
    }
}

// keep the server alive for the whole app lifetime; dropping it unregisters the app
let server = BridgeServer::start(AppInfo::new("my-app", "My App", 2), MyBridge { .. })?;
```

All handler calls run on one high-priority bridge thread. `process` must finish within the
block's duration. If it doesn't, the plugin outputs silence for that block, and drops the
connection after a 3-second stall.

Reference integration: `src-tauri/src/daw_bridge.rs` (SY.CORE Z-16). It splits each block at every
MIDI event so timing is sample-accurate. Host tempo sets the BPM, and the host transport becomes
MIDI Clock / Start / Stop for the sequencers.

## Protocol v2 (for non-Rust apps)

All structures are `#[repr(C)]`, little-endian and fixed size. See `ipc/src/layout.rs`.

**Registry**: segment `ubr1.reg` (Windows `Local\ubr1.reg`, POSIX `/ubr1.reg`). It holds 16 slots
of `{state, pid, generation, num_outputs, app_id[64], display_name[64]}`, where state is
FREE 0 / CLAIMING 1 / READY 2. An app claims a slot with a CAS from FREE to CLAIMING, fills it,
creates its channel and then sets READY. Slots whose pid is dead are reclaimed.

**Channel**: segment `ubr1.ch.<pid>.<generation>` = `Channel { header, control, request, response }`.
Windows uses the auto-reset events `<name>.req` and `<name>.resp`. Linux uses a futex on
`doorbell` / `resp_seq`. macOS polls.

| step | plugin | app |
|---|---|---|
| attach | CAS `owner_token` 0 → token, write `session`, `attach_seq++`, `doorbell++`, signal req | sees `attach_seq` change, calls `attach(session)` |
| block | fill `request`, `req_seq++` (release), `doorbell++`, signal req, wait `resp_seq == req_seq` | `req_seq != resp_seq`: render into `response`, `resp_seq = req_seq` (release), signal resp |
| detach | `owner_token = 0`, `attach_seq++`, `doorbell++`, signal req | calls `detach()` |
| host crash | none | `owner_pid` dead → `detach()` |
| app exit | sees `app_state = CLOSED`, reconnects later | sets `CLOSED`, frees the slot |

`request.params[16]` holds the plugin parameters (0..1). `params_changed` is a bit mask of the
ones that changed since the last request; on the first request after attach, it marks those that
differ from their default (0). `param_channel` (formerly reserved, 0 = all) is the MIDI channel
1..16 the parameters apply to.

Limits: 4096 frames per request (the plugin splits longer host blocks), 2 inputs, 32 outputs,
1024 MIDI events per request. A change to the layout bumps `PROTOCOL_VERSION`, and the plugin
refuses an app with a different version or size.

## Current limits

- No plugin GUI yet: the target app is chosen automatically (the first free one), then remembered.
- One plugin instance per app at a time. A second instance gets "busy" and outputs silence.
- SysEx is not forwarded. There are 16 generic parameters (no app-specific names).
- macOS: the signals poll (up to about 50 µs late). The plugin bundle needs signing / notarization for distribution.
