# Other MIDI keyboards

In the SY.CORE Z-16 app (not in the plugin) the pads, faders, encoders and buttons of a MIDI keyboard can play the
[PERFORMANCE](PERFORMANCE.md) page, and the rack while it is off (●), with a **keyboard profile**. A Launchkey MK4 doesn't need one: it has
[its own guide](LAUNCHKEY.md).

The profiles marked **not tried** were made from what the makers and other users have published, and nobody has tried them yet on the keyboard.
If something doesn't answer, [teach it](#teach-it-your-keyboard), and send us the file: it will help who comes next.

## Choose the profile

1. **MIDI > MIDI SETTINGS**: under each input there is **KEYBOARD PROFILE**. Those made for that keyboard come first.
2. Choose it. An input that was OFF becomes *CONTROL ONLY*. For the one of the keys choose *PLAY + CONTROL*.
3. Read the line below it: it says what to set on the keyboard.

Many keyboards have **two inputs**: one for keys and pads, the other for faders, encoders and transport in *DAW* mode. Each has its own profile.
On Windows the second one is usually called *MIDIIN2 (…)*. A DAW open at the same time may have it already: **USED BY ANOTHER PROGRAM**.

| Keyboard | Input of the keys | Second input | On the keyboard |
|---|---|---|---|
| Arturia **KeyLab** (Essential, mkII, mk3) | *KeyLab: pads* | *KeyLab: faders, encoders, transport* | DAW mode, with Mackie Control (MCU) |
| M-Audio **Oxygen Pro** | *Oxygen: pads* | *Oxygen Pro: faders, encoders, transport* | DAW mode, with the Mackie protocol |
| M-Audio **Keystation MK3** | *Keystation: volume* | *Keystation: transport and arrows* | *Advanced*, *DAW*, + or − until their lights are green, *Enter* |
| Nektar **Impact LX49+ / LX61+** | *Impact LX49+ / LX61+* | none | Preset 5; pads on MIDI channel 10 |
| Any with **Mackie Control** | none | *Mackie Control* | Its Mackie (MCU) mode |

Never choose a Mackie Control profile for the input of the keys: they would press buttons instead of playing.

On the **Nektar** the pads come on the same MIDI channel as the keys. Give them channel 10 in Pad Map 1 and 2 (*Setup*, *D1*, press the pad,
*10*, *Enter*) and save the maps; until then they play notes. Its transport buttons aren't listed in its guide: teach them.

## What the controls do

| Control | PERFORMANCE on (●) | Rack |
|---|---|---|
| Pads 1–8, 9–16 | The parts, and the sequences or presets of the selected one | The parts; on the DRUMS page patterns and sounds |
| Faders 1–8, 9 | Volumes of pads 1–8, master | Volumes of eight parts, master |
| Encoders 1–8 | The selected part, the pans or the reverbs | The same |
| Buttons 1–8, 9 | Stages, STORE | Mutes, SEQ |
| PLAY, STOP, REC | Transport and recording | The same |
| PART − + | The pad before or after | The part before or after |
| PRESET − + | The preset before or after | The same |
| PERF. − + | Another performance, loaded when you stop for a moment; only with the transport stopped | The first or the last eight parts |
| PERF / RACK | Turns PERFORMANCE off | Turns it on |
| ENC. PAGE | The encoders move the part, the pans, the reverbs in turn | The same |

- A keyboard with **8 pads** has the other eight with its own button for the banks or the pad maps.
- **Faders and pots wait**: they move a value only after reaching it, so the sound never jumps. Encoders that turn without end go on from where the value is.
- **MIDI Learn comes first**: a control learned for one thing does that, whatever the profile says. The controllers of MIDI A–P are left to the profile.
- Lights and displays of these keyboards are not used.

With **Mackie Control**: SELECT and MUTE are buttons 1–8, SAVE is STORE, CHANNEL and up / down are PART, REWIND / FORWARD and left / right are PRESET, BANK is
PERF.; TRACK, PAN and SEND choose what the encoders move.

## Teach it your keyboard

**EDIT** opens the profile; **NEW**, on an input without one, makes an empty one.

1. Click a place, for example PAD 1.
2. Move or press that control on the keyboard. It goes on by itself to PAD 2, and so on: all the pads in one go.
3. Click the same place again to stop. **CLEAR CONTROL** empties the one that waits.
4. **SAVE**.

- **ENCODERS**: *POT* for those that stop at the two ends. For those without an end choose one of the *RELATIVE*: if it turns the wrong way or jumps, try another.
- **BUTTONS**: *127 and 0 in turn* if they answer only at every second press.
- Pads on the same MIDI channel as the keys take their notes away from the keys: give the pads a channel of their own.
- A ready profile that you change becomes yours; **BACK TO THE READY ONE** undoes it.

**EXPORT** saves the profile in a `.json` file, to keep it or give it to others, and **IMPORT** reads one.

## The file

```json
{
  "format": "sycore-z16-keyboard",
  "version": 1,
  "name": "My keyboard",
  "matches": ["part of the name of the input"],
  "setup": "What to set on the keyboard",
  "mackie": false,
  "encoders": "absolute",
  "toggle": false,
  "controls": [
    { "note": 36, "channel": 10, "does": "pad 1" },
    { "cc": 7, "channel": 1, "does": "fader 1" }
  ]
}
```

`does`: `pad 1`–`16`, `fader 1`–`9`, `button 1`–`9`, `knob 1`–`8`, `play`, `stop`, `rec`, `track -` / `+`, `preset -` / `+`, `arrow -` / `+`,
`switch`, `page`. Without `channel` it is any channel. `encoders`: `absolute`, `signed`, `twos`, `offset`.
