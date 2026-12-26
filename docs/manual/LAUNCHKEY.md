# Performance with a Launchkey MK4

Connected to the SY.CORE Z-16 app, a Novation **Launchkey MK4** becomes the [PERFORMANCE](PERFORMANCE.md) page: pads with its colours, transport, stages, encoders and faders, and the names on its display. There is **nothing to learn or to set**. Read [Performance](PERFORMANCE.md) first if parts, sequences and stages are new to you.

- [Connecting it](#connecting-it)
- [Where everything is](#where-everything-is)
- [Pads](#pads)
- [Transport, stages, arrows](#transport-stages-arrows)
- [Encoders and faders](#encoders-and-faders)
- [A performance without touching the mouse](#a-performance-without-touching-the-mouse)
- [In a DAW, with the plugin](#in-a-daw-with-the-plugin)
- [When something isn't as expected](#when-something-isnt-as-expected)

## Connecting it

1. Connect the Launchkey by USB and open the app. The order doesn't matter: it is found within a couple of seconds.
2. On the PERFORMANCE page (`F2`) turn on **●**. The pads take the colours of the page.
3. To play the keys, choose the Launchkey among the inputs in **MIDI > MIDI SETTINGS**. The switch for the pads is there too, and says if the keyboard is **IN USE**.

With PERFORMANCE off, or when the app closes, the keyboard has its own pads again.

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

One touch: loop on or off. **Two quick touches**: a single time. A pad that blinks waits for the next change. If the part selected is the one you play on the keys (MIDI channel 1), the lower row has its **sounds**.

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
| **Ninth button** | STORE: press it (it blinks red), then the stage to write |

Stages: dark violet = stored; bright = what you hear; slowly blinking = the one you were in, changed since.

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
| The pads keep their own colours | **●** is off, or the pads are in another mode: *Shift* + *DAW* |
| **USED BY ANOTHER PROGRAM** in MIDI SETTINGS | A DAW has the keyboard. Close it, or turn off the Launchkey among its control surfaces |
| The pads work and the keys don't sound | Choose the Launchkey as an input in MIDI SETTINGS; the part you play is the one on MIDI channel 1 |
| The arrows of the performances do nothing | They work only when stopped. The display says so |
| The arrows of the presets do nothing | The Drum Machine or an empty pad is selected |
| A fader does nothing | It has not reached the volume yet: move it further |
| You want the pads for another program | Turn off the switch in MIDI SETTINGS |
