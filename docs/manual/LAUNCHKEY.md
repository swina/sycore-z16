# Performance with a Launchkey MK4

Connected to the SY.CORE Z-16 app, a Novation **Launchkey MK4** becomes the [PERFORMANCE](PERFORMANCE.md) page: pads with its colours, transport, stages, encoders and faders, and the names on its display. There is **nothing to learn or to set**. Read [Performance](PERFORMANCE.md) first if parts, sequences and stages are new to you.

- [Connecting it](#connecting-it)
- [Where everything is](#where-everything-is)
- [Pads](#pads)
- [Transport, stages, arrows](#transport-stages-arrows)
- [Encoders and faders](#encoders-and-faders)
- [A performance without touching the mouse](#a-performance-without-touching-the-mouse)
- [Playing the rack, without PERFORMANCE](#playing-the-rack-without-performance)
- [In a DAW, with the plugin](#in-a-daw-with-the-plugin)
- [When something isn't as expected](#when-something-isnt-as-expected)

## Connecting it

1. Connect the Launchkey by USB and open the app. The order doesn't matter: it is found within a couple of seconds.
2. On the PERFORMANCE page (`F2`) turn on **●**. The pads take the colours of the page.
3. To play the keys, choose the Launchkey among the inputs in **MIDI > MIDI SETTINGS**. There too is when the app uses its pads, faders and encoders, and if the keyboard is **IN USE** now:
   - **OFF**: never.
   - **PERFORMANCE**: while the performance is on. With it off the keyboard has its own pads.
   - **ALWAYS**: with the performance off it [plays the rack](#playing-the-rack-without-performance).

When the app closes the keyboard has its own pads again.

## Where everything is

<img src="images/launchkey-map.svg" alt="The controls of a Launchkey MK4 and what they do in PERFORMANCE"/>

The 25 and 37 have no faders, nor the buttons under them: use the page for stages and volumes. On the Mini some buttons are elsewhere, and there are no **Stop** and **Track** buttons.

## Pads

**Upper row: the parts, 1–8.** A touch selects.

| Light | The part is |
|---|---|
| Unlit | None |
| Blue | Off |
| Yellow | Ready, waits for PLAY |
| Green | Playing |
| Red | Selected; dark red if it is off |

**Lower row: what the selected part plays**, or the drum patterns.

| Light | The sequence is |
|---|---|
| Dark blue | Not in use |
| Orange | In loop |
| White | Playing a single time |

One touch: loop on or off. **Two quick touches**: a single time. A pad that blinks waits for the next change. If the part selected is the one you play on the keys (MIDI channel 1), the lower row has its **sounds**, and with a [take](MANUAL.md#takes-what-you-play-with-its-stage) on the stage the one that is on switches it: one touch = take off (orange, still), two quick ones = once (blinks orange), three = in loop (blinks white).

## Transport, stages, arrows

| | |
|---|---|
| **Play** | Starts and stops the performance, with the fades set on the page |
| **Stop** | Stops it |
| **Record** | REC of the page. Bright = recording, blinking = waits for PLAY |
| **Track ◂ ▸** | The pad before / after |
| **▲ ▼ on the right of the encoders** | The **preset** before / after on the selected part, also while it plays. Its sequences stay |
| **▲ ▼ on the left of the pads** | The **performance** before / after, only when stopped |
| **Buttons under the faders 1–8** | The stages |
| **Function** (on the right of the lower pads) | From the performance to [the rack](#playing-the-rack-without-performance), and back. Pink = PERFORMANCE, blue = rack |
| **Ninth button** | STORE: press it (it blinks red), then the stage to write |

Stages: dark violet = stored; bright = what you hear; slowly blinking = the one you were in, changed since (pads, encoders, pan or volumes).

Going through the performances, the display shows their names and the one where you stop is loaded after a moment. **What you haven't saved is lost**, without a question.

## Encoders and faders

| Mode (*Shift* + upper pads) | The eight encoders are |
|---|---|
| **Plugin** | The selected part: its three encoders of the page, then the most useful of cutoff, resonance, reverb, delay, release, attack, drive, morph, pan |
| **Mixer** | The pan of pads 1–8 |
| **Sends** | The reverb of pads 1–8 |
| **Custom** | Your own CCs, as always |

Select another part and the encoders are already where its sound is: nothing jumps. The display shows what you are moving and its value.

**Faders** 1–8 are the volumes of the pads, the ninth is the master. A fader acts only after it has reached the volume there is, so the first movement may seem to do nothing: go on until it catches.

## A performance without touching the mouse

1. **▲ ▼** on the left of the pads, until the display shows the one you want. Wait for it to load.
2. **Record**: it blinks, if **WITH PLAY** is on in the page.
3. **Play**, and the first stage.
4. Select a part in the upper row and change its sequence in the lower one; open its filter with the first encoder.
5. Two quick touches on a drum pattern for a variation of a single bar.
6. The stages, one after the other, to the end. **Play** or **Stop** to finish: with **MEASURE END** or **FADE OUT** set on the page, it ends as you decided.
7. **Record** again, to end the recording. Then [MASTER](MASTER.md).

## Playing the rack, without PERFORMANCE

With **ALWAYS** in MIDI SETTINGS, while no performance is on. The **Function** button goes from one to the other: from the performance to the rack (and puts **ALWAYS** by itself in the settings), and back, when it turns **●** on and shows its page.

| | |
|---|---|
| **Pads** | The 16 parts: a touch shows that part in the app. Blue = there, yellow = its sequencer is armed, green = it sounds, red = the one shown, grey = muted |
| **Track ◂ ▸** | The part before / after |
| **▲ ▼ on the right of the encoders** | The preset before / after on the part shown |
| **Encoders** | *Plugin*: cutoff, resonance, attack, release, drive, morph, reverb and delay of the part shown, always in this order. *Mixer*: the pan, *Sends*: the reverb of eight parts |
| **Faders 1–8**, and the ninth | The volumes of eight parts, and the master |
| **Buttons under the faders** | Mute of the same parts, lit red. The ninth arms the sequencer of the part shown |
| **▲ ▼ on the left of the pads** | ▼: faders, mutes, pan and reverb are of the parts 9–16. ▲: of 1–8 |
| **Play**, **Stop**, **Record** | The general transport, and REC |
| **Display** | The part, its preset, and if it is armed or muted |

On the **DRUMS** page the upper pads are the patterns A–H (green = playing, blinking = from the next bar), the lower ones play the first eight sounds, as hard as you hit them, and the encoders are on the sound of the drums.

The pads no longer send their notes: for those, *Shift* + the pad of the **Drum** mode, and *Shift* + *DAW* to come back. The keys play the part shown: choosing **ALWAYS** turns on **The keys play the part shown** in MIDI SETTINGS. Turn it off there, and they play the part on their MIDI channel.

**The rack doesn't touch the performance.** Each has its own sounds, mixer, drums, split and tempo: going from one to the other stops the transport and you find each as you left it, with what you haven't saved. The rack begins as the performance, and goes on taking its sounds, also of another one that you load, until you change a sound, a volume, the split or a drum pattern there: from then on it keeps its own. **COPY TO THE RACK**, on the PERFORMANCE page, gives it those of the performance again.

## In a DAW, with the plugin

All this is of the app. In a DAW the *DAW* mode of the keyboard belongs to the DAW, so the plugin needs a **Custom mode** and MIDI Learn. For Ableton Live:

1. In **Novation Components** make a Custom mode whose 16 pads send a different **CC** each, momentary, and send it to the keyboard. Notes would play the part on the keyboard too.
2. On the Launchkey, *Shift* + the pad of that Custom mode.
3. In Live, arm the plugin's track or set its Monitor to **In**, with the Launchkey's *MIDI* port as input, not the *DAW* one.
4. On the PERFORMANCE page of the plugin right-click a pad, **MIDI Learn**, and press the pad of the Launchkey. The same for the others.

*Shift* + *DAW* goes back to the clips. The colours don't show the state of the parts there.

## When something isn't as expected

| | |
|---|---|
| The pads keep their own colours | **●** is off (and MIDI SETTINGS is not on **ALWAYS**), or the pads are in another mode: *Shift* + *DAW* |
| **USED BY ANOTHER PROGRAM** in MIDI SETTINGS | A DAW has the keyboard. Close it, or turn off the Launchkey among its control surfaces |
| The pads work and the keys don't sound | Choose the Launchkey as an input in MIDI SETTINGS; the part you play is the one on MIDI channel 1 |
| I choose a part and the keys play another | Turn on **The keys play the part shown** in MIDI SETTINGS |
| The arrows of the performances do nothing | They work only when stopped. The display says so |
| The arrows of the presets do nothing | The Drum Machine or an empty pad is selected |
| A fader does nothing | It has not reached the volume yet: move it further |
| You want the pads for another program | **OFF** in MIDI SETTINGS |
