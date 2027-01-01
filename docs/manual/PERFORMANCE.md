# Performance: the guide

The **PERFORMANCE** page (`F2`) turns the parts of SY.CORE Z-16 into something to play live, with a mouse, a touch screen, any MIDI controller or a [Launchkey MK4](LAUNCHKEY.md). This guide goes from the first PLAY to a performance of your own, recorded. Every control is in the [user manual](MANUAL.md#13c-performance).

- [How it works, in one minute](#how-it-works-in-one-minute)
- [First steps with a demo](#first-steps-with-a-demo)
- [The page](#the-page)
- [Build your own](#build-your-own)
- [Stages: an arrangement in eight buttons](#stages-an-arrangement-in-eight-buttons)
- [The part you play](#the-part-you-play)
- [New ideas while it runs](#new-ideas-while-it-runs)
- [Beginning and ending well](#beginning-and-ending-well)
- [Recording](#recording)
- [Saving](#saving)
- [When something isn't as expected](#when-something-isnt-as-expected)

## How it works, in one minute

- The **upper pads, 1–8**, are the parts: bass, chords, drums… Touching one **selects** it, and nothing that plays changes.
- The **lower pads, 9–16**, are what the selected part can play: up to eight sequences, or the drum patterns A–H.
- What you touch happens **at the next change** (*Next bar*, unless you choose otherwise), so it is always in time.
- A **stage** remembers a whole combination, and brings it back with one touch.

## First steps with a demo

1. Press `F2`. If **●** is not lit, touch it: PERFORMANCE is on.
2. **SAVE / LOAD…**, choose **Berlin Night Train**, **LOAD**, and once more to confirm.
3. It is loaded on its **STAGE 1**: press **▶**, and that is how it begins.
4. Touch pad **8** (drums), then one of the pads **9–16**. It blinks, and the drums enter at the next bar.
5. Touch pad **2** (bass), then one of the pads **9–14**. Go on with **3** (strings) and **4** (arpeggio). Any sequence goes with any other.
6. Touch a lit lower pad again: that part leaves at the next bar.
7. Touch a lower pad **twice, quickly**: it plays a single time, then all is as before.
8. Play the lead on the keyboard, on MIDI channel 1.

With **Still Water Hours**, or one of the other demos, there is a quicker way in: press **▶** and then **STAGE 2**, **3**, **4**…

## The page

**On the left**

| | |
|---|---|
| **▶ / ■** | Starts and stops drums and sequences together |
| **●** | PERFORMANCE on / off. Off, the app works as without this page |
| **< >** | The pad before / after |
| **SOLO** (`O`) | Only the selected part is heard, with the one you play |
| **PLAY · FADE IN**, **STOP · MEASURE END**, **FADE OUT** | [How it begins and ends](#beginning-and-ending-well) |
| **⇧** | SHIFT: [generates](#new-ideas-while-it-runs) |
| **EDIT** | Assigns parts and sequences to the pads |
| **STORE** | Writes a [stage](#stages-an-arrangement-in-eight-buttons) |
| *Next bar* | When what you touch takes effect: next beat, next bar, every 2 or 4 bars, at once |
| **BAR** and four dots | Where you are |

**Colours of the upper pads**

| Colour | The part is |
|---|---|
| Dark | None: the pad is free |
| Sky | Off |
| Amber | Ready, waits for PLAY. Blinking: enters or leaves at the next change |
| Green | Playing |
| Red | Selected; dark red if it is off |

**Under each pad**, with the name of its part: three encoders, its volume and a small **PAN**. Under the PAN of the drums, **FILL** (`F`) plays a fill on the next bar. Drag up and down (`Shift` = fine), double-click a fader for 100 %. **Right-click** an encoder to choose what it moves, the MIDI controls of the sound's Modulation Matrix included. **DENSITY** is the one to try live: turned down, the sequence loses its weakest notes first and never its shape.

## Build your own

**The quick way: NEW…** Choose a style, a key and a scale, **CREATE**, and press **▶**: solo, bass, chords, two sequences and drums are there, with sounds that go together. Change what you like, and fill the other lower pads with [⇧](#new-ideas-while-it-runs).

**From nothing: NEW…**, **EMPTY**, **CREATE**. Then:

1. **Sounds.** Load a preset on each part you want: one for the bass, one for the chords, and so on.
2. **EDIT.** Touch a free upper pad and choose its part, or **DRUMS**. The part's own sequence goes on pad 9.
3. **Sequences.** With that pad selected, touch a lower one and choose from the **Sequence Library**: yours, the 600 of the factory, or those of any saved performance. **▶** beside a name lets you hear it with the sound of the part.
4. Do the same for the others. On **DRUMS**, touch a lower pad and **LIBRARY…** under it: about 200 patterns to begin from. Leave **EDIT** by touching it again.
5. Touch **▶**, bring in the parts, and set volumes and encoders.
6. **SAVE / LOAD…**, write a name, **SAVE**.

Some advice:

- **One key for all.** Sequences of the same key and scale go together whatever you touch. The library can be searched by key.
- **From sparse to full.** Put the calmest sequence of a part on pad 9 and the busiest at the end: your fingers will know where to go.
- **Order of the pads.** Solo on 1, bass on 2, chords on 3, arpeggios and sequences on 4 and 5, drums on 8, each on the part with the same number: demos and templates are so, and the same order in every performance is one thing less to think of.
- **Fills.** In EDIT, each drum pattern can have its **AUTOFILL**: a fill by itself every 4 or 8 bars.

A sequence made in the Step Sequencer goes in the library with **STORE** there; it isn't tied to the preset, and can be put on any part.

## Stages: an arrangement in eight buttons

A stage keeps which parts are on, with which sequence, and also their encoders and volumes. The eight buttons are the last row of the page: each one is about all the parts, not the column above it.

1. Bring in what you want to hear at the beginning.
2. **STORE** (it blinks), then **STAGE 1**.
3. Add or change something, **STORE**, **STAGE 2**. Go on.
4. Touch the stages to play the arrangement: everything changes together, at the next bar.

| The stage is | |
|---|---|
| Violet | Stored |
| Bright | What you hear now |
| Blinking quickly | It comes at the next change |
| Blinking slowly | The one you were in, changed since: a pad, an encoder, a pan or a volume. **To store, or the change is lost** at the next touch |

When it blinks slowly you may touch it, to go back, or press **STORE** and touch it, to keep the change. A right-click gives it a **name**: *Intro*, *Drop*, *Break*…

An arrangement that works nearly always: drums or a pad alone, then the bass, then the chords; everything; a break without drums; everything again, with other sequences; then out one part at a time.

> Stages are part of the performance: **SAVE** it, or they are lost.

**Your own playing in a stage**: with a stage on, press **● TAKE** (`C`), then ▶, and play the keyboard: it begins with your first note; go from stage to stage, and each one keeps what you played on it, and plays it in loop when it comes back. **● TAKE** again ends with the bar. On the lower pad of the sound you are playing: one touch = take off, two quick ones = it plays once (blinks orange), three = in loop (blinks white). The rest is in the [manual](MANUAL.md#takes-what-you-play-with-its-stage).

## The part you play

The part on **MIDI channel 1** is yours, from the keyboard. Its lower pads are not sequences but **presets**: in EDIT choose up to eight sounds, and in the performance a touch changes sound **at once**. To change one: touch it, **EDIT**, then **▲ ▼** or the name in the display; `Ctrl+Z` goes back.

`Q` / `W` load the preset before and after on the part shown in the top bar. On a part that has sequences on its pads only the sound changes.

If your part stays under the others with its volume at the top, right-click one of its encoders and choose **GAIN**.

## New ideas while it runs

1. Tap **⇧**. At the bottom are style, root note, scale, chords or single notes, how many notes and how many steps.
2. Touch a lower pad: a new sequence is written on it (on DRUMS, a new pattern). If the pad was playing, the new one takes over at the next change.
3. You don't like it? Touch it again for another, or **UNDO**.
4. Tap **⇧** to end.

## Beginning and ending well

| | |
|---|---|
| **PLAY · FADE IN** | Sequences and drums rise from silence, up to 5 s |
| **STOP · MEASURE END** | Everything goes to the end of the measure, or of so many measures (1–8), and stops there |
| **STOP · FADE OUT** | Everything goes down to silence, up to 5 s |

While it is stopping **■** blinks; press it again to stop at once. What you play on the keyboard is not faded: you can hold the last chord.

## Recording

Only in the app.

1. **FOLDER…** says where the files go. If you mean to publish the recording, turn on **For a master** there: peaks are never cut, however loud you play.
2. Turn on **WITH PLAY**, then touch **● REC**: it waits, and begins exactly with PLAY.
3. Play. **STOP** doesn't end the recording, so the last echoes are in it.
4. Touch **REC** again. The file has the name, style, tempo and key of the performance.
5. **MASTER…** makes a finished file of it: see [Master](MASTER.md).

## Saving

**SAVE / LOAD…** keeps everything: the 16 parts with their sounds, pads, sequences, stages, drums, keyboard split and tempo. Category, key and description help to find it later. **LOAD** replaces everything there is, and asks for a second touch.

**SAVE SOUNDS IN THE BANK** copies the sounds of the parts in the active bank, as presets, to use them elsewhere.

For a whole concert, the **SETLIST** page (`F3`) puts performances and audio tracks one after the other.

## When something isn't as expected

| | |
|---|---|
| I press ▶ and hear nothing | No part is armed: the performance has no stage 1, or the app has just started. Touch a stage, or select a part and touch a pad 9–16 |
| The touch does nothing at once | It waits for the next change. The menu under the filter: *At once* if you prefer |
| A pad 1–8 doesn't switch its part | It only selects it. The lower pads switch it |
| The lower pads change the sound, not the sequence | It is the part on MIDI channel 1, the one you play |
| I changed a sound with ● off, and the performance hasn't it | They are kept apart: turn ● on and change it there |
| A stage doesn't bring back the volumes | It was stored by an old version: store it again |
| Everything works as if the page weren't there | **●** is off |
| REC and MASTER are not there | You are in the plugin: record in the DAW |
