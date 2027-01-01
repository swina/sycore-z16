# Plan: other MIDI keyboards

State: **written, not tried on any real keyboard** (2026-12-29, branch `controllers`). Guide: `docs/manual/KEYBOARDS.md`.

Decided: one profile for each input (the second port of a keyboard has its own); encoder pages with a button, or TRACK / PAN / SEND of Mackie
Control; the other eight pads with the banks of the keyboard; the app only, not the plugin.

Left: a try with the WORLDE MINI (pads, knobs, teaching, unplugging), and with a user for each ready profile; the numbers of the transport buttons
of the Nektar and the notes of the pads of the Oxygen, not in their guides.

## Aim

A keyboard with pads, faders, encoders or buttons plays the PERFORMANCE and the rack as the Launchkey MK4 does, without code written for it.
The user matches each control once; the profile stays with that device.

A module of its own, like `launchkey.rs`, only for a model that we can try: it is what lights and displays need.

## What there is

- `src-tauri/src/surface.rs`: `Action` (pad, fader, knob, transport, track, preset, arrows, buttons, switch) and `Hands`, which does it in the
  PERFORMANCE or in the rack. It knows nothing of the keyboard.
- `core/src/rack_control.rs`, `core/src/perf_controls.rs`: what the actions change.
- `src-tauri/src/launchkey.rs`: only messages, lights and displays of the Launchkey MK4, which has a control port of its own.
- `src-tauri/src/midi_router.rs`: opens the inputs; each has a `MidiParser` and a role (`Play`, `Control`). A device is known by `key_of(name)`.
- MIDI Learn for macros, Drum Machine, performance, SEQ: single functions, in `core/src/midi_parser.rs`. It stays as it is.

## Design

**Profile**: a table from a message to an `Action`, for one device.

- A message is its kind (note, CC) + **channel** + number. The channel is needed: the faders of the Nektar LX+ all send CC 7, on channels 1-8.
- Each CC has a kind: absolute, or relative with its encoding (two's complement, sign bit, around 64).
- Buttons: the ones that send 127 / 0, and the ones that toggle at each press.
- Saved as `.json` by device, beside the other MIDI settings; EXPORT / IMPORT, so users can exchange them.

**Router**: in the callback of `open_input`, before `parser.handle`. A message in the profile goes to `Hands` and isn't played; all the others
pass as now. No profile: nothing changes. The mute while the DAW has the instrument holds for both.

**Mackie Control**: a second reader, for transport and directional buttons (it is a mode of the Keystation, and common elsewhere).

**Panel**, in MIDI SETTINGS: a drawing of 16 pads, 9 faders, 8 encoders and the buttons. Click one, move the real one, go to the next. What the
keyboard doesn't have is left empty.

## Points to mind

- `Action::Knob` has only a position (0-127): add a relative step.
- An absolute encoder can't be told the value, so it would jump: it needs the pickup that faders have (`takes_hold`).
- `Hands` takes the page of the encoders from the Launchkey's own mode. Another keyboard needs a choice of page: in the profile, or a button.
- `Hands` is made for each open input, and `Hands::arrows` is read by who has the display. Without one, the arrows must choose the performance
  in the app.
- Pads on the same channel as the keys take their notes from the keyboard: the panel must say so.
- A control both in a profile and in MIDI Learn: decide who wins, and show it. Proposed: MIDI Learn, since it was asked for one control.
- Unplugged with a pad held: its sound must end (`Drop` of `Hands` does it).

## The keyboards

From a search on 2026-12-28; the manuals were not read in full. **To verify before writing any profile.**

| Keyboard | What it has | Plan |
|---|---|---|
| Arturia KeyLab | Pads, faders, encoders, display. No official protocol found; for the mk3 a user has worked out screen, lights and CC | Profile. Lights and display only with one at hand |
| Nektar Impact LX+ | 9 faders (CC 7, channels 1-8, + master), 8 pots (CC 10 in the mixer preset), buttons, 8 pads. 5 user presets, 2 fixed (Mixer, Instrument) | Profile |
| M-Audio Keystation | Volume (CC 7), transport, directional buttons, Mackie Control mode. Probably no pads or encoders | Small profile: master, PLAY / STOP / REC, part or preset before / after |
| WORLDE MINI | Pads (note or CC), knobs. Factory CC not found: read them in the MIDI monitor | The one we have, for the real tests |

Profiles made only from a manual are marked **not tried** in the app until a user confirms them.

Sources: [KeyLab mk3, Arturia forum](https://forum.arturia.com/t/keylab-61-88-mk3-screen-sysex-leds-and-cc-reverse-engineered-with-claude/9326) ·
[Nektar LX49+, presets](https://manualshive.com/en/manual/nektar/impact-lx49/3908519?page=23) ·
[Keystation 88 MK3](https://cdn.inmusicbrands.com/m-audio/maudio_documentation/Keystation%2088%20MKIII%20-%20User%20Guide%20-%20v1.9.pdf) ·
[WORLDE MINI](https://www.manualslib.com/manual/1299923/Worlde-Mini.html)

## Steps

1. **Profiles and router**: table, saving, relative and absolute encoders, Mackie reader. Tests with simulated messages: two faders with the same CC
   on different channels, each relative encoding, a pad that doesn't play its note, a device without a profile that behaves as before.
2. **Panel** in MIDI SETTINGS. Tried with the WORLDE MINI: pads, knobs, matching, unplugging and plugging back.
3. **Ready profiles** for Nektar LX+, Keystation and KeyLab; EXPORT / IMPORT; a page in the manual.

Faders and Mackie Control can't be tried for real with the WORLDE: only simulated, until a user has them.

## To decide

- Which page the encoders move, and how it is changed.
- Fewer than 16 pads: only the first 8, or a button for the other row.
- Whether the plugin gets this too, or only the standalone app as for the Launchkey.
