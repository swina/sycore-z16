# Drum Machine

The **Drum Machine** turns SY.CORE Z-16 into a workstation: a step-sequenced drum section that plays the Z-16's own parts, in time with everything else.

- **11 tracks × 16 steps**, built for live performance. Every step has velocity, accent and ratchet; every track has its own length (polymetry).
- **8 patterns (A–H)**, switched on the fly (quantized to the bar).
- **Chain**: up to 8 slots played in order, one bar each.
- **Fill & Autofill**: a one-bar fill over the main loop, by hand or every N bars.
- **Generate**: 20 styles in one click, **Simple** or **Complex**.
- **Euclidean**: Bjorklund rhythm generator with variation per track.
- **Import**: MIDI files (up to 8 bars).
- **Presets**: save the whole Drum Machine and recall it (unlimited).
- **MIDI Learn**: Play/Stop, Fill, Repeat (hold) and the 8 pattern tabs.

---

## Opening the Panel

| Method | Action |
|--------|--------|
| **Navigation rail** | **DRUMS** |

---

## How it Sounds: Tracks → Parts

Each track plays **one MIDI note on one part**. By default every track plays **part 10** with the GM drum map, so the drum sounds are part 10's preset:

| Track | Note | Track | Note |
|-------|------|-------|------|
| Kick | 36 (C1) | High Tom | 50 |
| Snare | 38 | Cymbal | 49 |
| Clap | 39 | Rim Shot | 37 |
| Closed HH | 42 | Cowbell | 56 |
| Open HH | 46 | Tambourine | 54 |
| Low Tom | 45 | | |

- **KITS…** (header) puts one of the kits of the Z-16 on the drum part, or on another. The window stays open: with the drums playing you can compare them.
  - **Z16 Synth Kit** — electronic, as the classic drum machines: kick sweep, snare, 3-burst clap, metallic hats and cymbal, toms, rim, cowbell, tambourine. A new installation and every new plugin instance have it on part 10 already.
  - **Z16 Studio Kit** — acoustic: skins, snare wires, hats, crash, side stick, cowbell, tambourine.
  - **Z16 Percussion Kit** — Surdo, Cajon, Conga Slap, Shaker, Cabasa, Conga Low, Conga High, Triangle, Claves, Agogo, Tambourine. Each is on the track that has the same part in a rhythm (the surdo for the kick, the cajon for the snare, the shaker for the hats…), so every pattern of the library plays with it.
  - They are synthesized, 11 one-shots each, written as WAV files in `kits/` in the data folder and played as one key zone per track. No recordings are used, so there are no sample licenses to respect. You can save them as normal presets in a bank, with your changes.
  - **Other GM notes**: played from outside (SY.CORE Rig, a keyboard, a DAW), a kit also answers to 35 (kick), 40 (snare), 41, 43 and 47 (low tom, at three pitches), 44 (closed hat), 48 (high tom, lower), 51 and 57 (cymbal). A note given to a track plays only that track. A kit already on a part, or saved in a preset or a performance, keeps its zones: put it on again with KITS….
  - **Two kits together**: put the Percussion Kit on a free part, then choose that part (**P**) on the tracks that should play it, for example the closed hat for a shaker and the toms for the congas.
- **⤓ (load)** on a track loads a WAV / FLAC as a key zone on that track's note in its part (a zone covering only that note is replaced). If the part held a synth preset, a drum kit preset is started there.
- Each track's **part** (P1–P16) and **note** can be changed: put the kick on a part with a Drum/Perc synth preset, layer a track with a pad, and so on. Mixer level, pan, insert FX, aux sends and output buses of the parts all apply.
- **TRANSP** (footer, −24…+48) is added to every track's note, to match how a kit is mapped.

> If you change a track's note or part after loading its sample, load the sample again: the zone stays on the old note.

---

## Interface Layout

| Area | Content |
|------|---------|
| **Header** | Title · preset name · Style · Simple/Complex · **GENERATE** · →FILL · **GROOVE** · **HUMANIZE** · **EUCLIDEAN** · REGEN · **IMPORT MIDI** · **PRESETS** · **KITS…** · COPY · CLEAR · INIT |
| **Patterns** | The tabs A–H, with their names |
| **Transport bar** | ▶ PLAY / ■ STOP · STOP@END (+FILL) · **FILL** · NOW/BAR · SYNC RETRIG · CHAIN · AUTOFILL (bars, NEW) · TRANSPORT (+SEQ) · position |
| **Chain row** | 8 chain slots (shown when CHAIN is on) |
| **Step ruler** | Steps 1–16 in four beats of four; the playing step turns white |
| **Track grid** | 11 rows: name, part, note, load, preview, M, S, volume, randomize velocity, step count, 16 steps |
| **Footer** | Swing · Master · Transp · REPEAT (÷2/÷3/÷4) · EDIT FILL · fill archetype · GEN · fill step range · SAVE TO PATTERN |

---

## Patterns A–H

Eight patterns share the same 11 tracks (sounds, parts, notes) and hold their own steps and track lengths.

| Action | Result |
|--------|--------|
| Click a tab while **stopped** | Selects it (PLAY starts from it) |
| Click a tab while **playing** | With **SYNC RETRIG** on, the switch waits for the next bar and the tab pulses until then. With it off, it switches at once. The tab you click is the one shown in the grid |
| **Right-click** a tab (or a long touch) | Opens its menu: **name** (up to 16 characters: Enter keeps it, Esc calls it off), **From the library…**, **Store in the library**, **Copy to…**, **Empty the pattern**, **MIDI Learn** and **Remove MIDI** |
| Double-click a tab | The same menu, ready to write the name. GENERATE names an unnamed slot with its style; a name you write stays |
| **COPY**, then click a tab | Copies the selected pattern into that slot |
| **CLEAR** | Erases every step of the selected pattern (or of the fill, while EDIT FILL is on) and resets the track lengths to 16 |
| **INIT** (click twice) | Clears all 8 patterns, the fill and the chain |

The playing pattern has a green bar under its tab.

---

## Pattern Library

Every pattern in one place, to use it again anywhere: **yours** (up to 500), about 200 of the **factory**, made for the demo performances, and those in your **saved performances** and drum **presets**. The bar over the grid works on what the grid shows, the selected pattern or the fill:

| Control | What it does |
|---|---|
| **◀ ▶** | Load the pattern before / after in the library, as it is filtered and sorted in its window |
| **STORE** | Keeps the pattern among yours, with the name of its slot |
| **LIBRARY…** | Opens the window |
| **VARIATION** | Makes another pattern from this one, with the same backbone: accents, first kick, backbeat and strong beats stay, some of the weak hits move, silent tracks stay silent. *A little*, *Medium* or *More*. Press it again for another variation of the same pattern |
| **UNDO** | Back to the pattern the variation comes from |

Only **STORE** keeps a pattern there: GENERATE and VARIATION write on the slot, and **UNDO** brings back the one a variation comes from. What older versions kept of each GENERATE is under *Mine · generated*: **SELECT ALL**, **DELETE** takes it away. When yours are 500 the oldest of those make room; what you stored, renamed or imported is never removed.

In the window:

- **Find** looks in name, category, style and performance; the menus choose where the patterns come from, the category and the style. A click on a column's title sorts by it.
- **▶** plays a pattern in loop with the sounds of your tracks, without touching the Drum Machine; not while it is playing. `↑` `↓` go on with the next.
- **LOAD** (or a double click) puts it on the pattern shown. It changes steps and track lengths only: sounds, volumes and swing stay yours.
- **MAKE A VARIATION** adds one among yours, and lets you hear it at once if you are listening.
- **NAME**, **CATEGORY** and **STYLE** can be changed on yours, the last two on many at once. The others are read only: **COPY TO MINE**.
- **EXPORT JSON** keeps everything. **EXPORT MIDI** writes a bar for each pattern, on channel 10 with the notes of your tracks, ratchets, ties and swing included. **IMPORT…** takes both: of a MIDI file each different bar becomes a pattern (64 bars at most), and if it has a channel 10 only that is read.
- **DELETE** — the selected ones of yours, after a second click.

On the **PERFORMANCE** page, in EDIT, touch the DRUMS pad and a lower pad: **LIBRARY…** puts a pattern on it.

## Track Controls

| Control | Description |
|---------|-------------|
| **Name** | Editable (up to 24 characters) |
| **Part** | P1–P16: the part this track plays |
| **Note** | MIDI note (0–127); TRANSP is added |
| **⤓** | Load a sample on this note of the part |
| **▶** | Preview the sound |
| **M** | Mute (red) |
| **S** | Solo (amber); several solos stack |
| **Volume** | 0–100 % (shown next to the slider), scales the track's velocities. Drag, mouse wheel ±2 %, double-click = 85 % |
| **⚄** | Randomizes the velocity of the row's active steps (70–127) |
| **Step count** | The track's length (1–16): click +1, right-click −1, mouse wheel. Purple when shorter than 16 |

---

## Step Grid

| State | Appearance |
|-------|------------|
| **Inactive** | Dark grey |
| **Active** | Purple glow (cyan while editing the fill) |
| **Active + accent** | Yellow glow |
| **Active + ratchet** | Small number (2/3/4) in the corner |
| **Active + tie** | A white bar runs over the steps the note is held; those steps are shaded |
| **Current step** | White ring |
| **Beyond track length** | Dimmed, not clickable |

Active steps show their velocity as opacity: 1–30 → 30 %, 31–50 → 50 %, 51–100 → 75 %, 101–127 → full.

**Click** toggles a step. **Right-click** an active step to open its popover:

- **Velocity**: 1–127
- **Accent**: adds +32 velocity (yellow)
- **Ratchet**: 1 / 2 / 3 / 4 hits in the step (each extra hit a little softer)
- **Tie**: holds the note, in beats (¼ … 4 beats, set in 16ths; OFF = a short hit). For long samples and sustained sounds (cymbals, 808-style kicks, pads on a track). With ratchets, the last hit is held. When the same sound plays again before the tie ends, the held note is cut there (choke), so notes never pile up

Hovering a step shows its velocity, accent, ratchet and tie.

---

## Polymetry: Per-Track Step Count

Each track wraps at its own length. A track set to 12 steps cycles through steps 1–12 while the others play all 16, so the rhythms drift against each other. The 16-step bar still sets the bar boundary, used for quantized pattern switching, chain, fill, autofill and STOP@END.

---

## Transport

| Control | Description |
|---------|-------------|
| **▶ PLAY / ■ STOP** | Starts from the selected pattern; stops at once. Right-click: MIDI Learn |
| **STOP@END** | STOP waits for the end of the bar (the button reads **ENDING…**). Pressed again: stops at once |
| **+FILL** | Shown with STOP@END: the ending is a fill. **NOW**: the fill plays the rest of this bar, then the stop. **BAR**: this bar ends as it is, the whole next bar is the fill, then the stop. A fill already playing becomes the ending |
| **FILL** | Plays the fill (see below). Right-click: MIDI Learn |
| **NOW / BAR** | When the fill plays: **NOW** at once, to the end of this bar; **BAR** armed (blinking), then the whole next bar (pressed again while armed: cancelled) |
| **SYNC RETRIG** | Pattern switches while playing wait for the next bar (default on) |
| **CHAIN** | Plays the chain slots (see Chain Mode) |
| **AUTOFILL + bars** | A fill every N bars (1–128, default 4) |
| **NEW** | Each autofill is a newly generated fill (otherwise the fill pattern) |
| **TRANSPORT** | On by default. MIDI Start / Stop, a DAW's play / stop and the general PLAY of the app start and stop the Drum Machine too |
| **+SEQ** | Shown with TRANSPORT, on by default. The other way round: the Drum Machine's PLAY / STOP (also STOP@END at the bar end, and a MIDI-learned PLAY) start and stop the parts' step sequencers set to the **Transport** trigger (SEQ armed), from step 1 on the same downbeat as the drums. Off, they play the drums alone. With **PERFORMANCE** on, drums and sequencers always go together |
| **Position** | `pattern · bar.beat.16th`, `FILL` while a fill plays |

### Timing

The Drum Machine runs in the audio engine, **sample-accurate**, on the Z-16's clock. That is the internal BPM, or the external MIDI clock when SEQ CLOCK is on AUTO and clock arrives (then it locks to the clock grid; MIDI Start restarts it from the downbeat). The step sequencers of the parts run on the same clock.

**SWING** (0–50 %) delays every second 16th.

---

## Fill

A one-bar pattern played over the main loop. A track that has steps in the fill is **replaced** by the fill for that bar; a track without fill steps goes on playing the pattern (the fill **augments** it). After the bar the fill stops by itself.

| Control | Description |
|---------|-------------|
| **FILL** (transport) | Triggers it (pulses while armed, cyan while playing). With no steps written in the fill, a new one is made each time. MIDI-learnable. Also on the PERFORMANCE page, under the PAN of the drums (`F`) |
| **EDIT FILL** | Shows the fill pattern in the grid (cyan steps) to edit it by hand |
| **Archetype + GEN** | A new fill: Random, Snare Roll, Tom Cascade, Kick Frenzy, HH Frenzy, Broken, Crash & Build |
| **STEPS from–to** | Step range used by SAVE TO PATTERN (default 1–16) |
| **SAVE TO PATTERN** | Writes the fill's steps in that range into the selected pattern |

> Use the range to blend a fill into your pattern: `13–16` replaces only the last beat.

---

## Chain Mode

**CHAIN** shows a row of 8 slots. **Click** a slot to step it through `· → A → … → H → ·`, **right-click** to empty it, **CLR** empties all. While playing, each filled slot plays for one bar, then the next filled slot; empty slots are skipped and the chain wraps around. The slot playing is highlighted. The chain is saved with presets.

---

## Autofill

With **AUTOFILL** on, a fill plays on the last bar of every N bars (N = 4 → bars 4, 8, 12…), with **NEW** a freshly generated one each time. It works together with manual fills.

---

## Repeater

With **REPEAT** on, every playing step is retriggered **÷2, ÷3 or ÷4** times, each hit a little softer (machine-gun feel). It overrides the per-step ratchets while on. A MIDI-learned REPEAT works **while held** (note held / CC ≥ 64).

---

## Generate

Pick a **style** in the header and press **GENERATE**: the selected pattern is rewritten, **every track** (or the fill, with **→FILL** on).

- **SIMPLE**: the style's basic groove on Kick, Snare, Clap, hats and Cymbal (no ghost notes or ratchets), with the GROOVE velocity and accents.
- **COMPLEX** (default): the full style, ratchets on hats and the GROOVE ghost notes, plus extra drum elements for the style's family. These are added only on tracks the style left empty:

| Family | Styles | Additions |
|--------|--------|-----------|
| Four-on-the-floor | House, Techno, Acid, Minimal, Electronic, EDM, Arpeggio | Tambourine, rim |
| Latin | Latin | Cowbell, clave-like rim |
| Groove | Hip Hop, Trap, Funk, Reggae, Pop, Urban | Rim, cowbell, tambourine |
| Rock | Rock, Industrial, Drum&Bass | Crash on the downbeat, tom pickups |
| Jazz | Jazz | Cross-stick |
| Ambient | Ambient, Berlin School | Soft toms |

### Styles

`House` · `Techno` · `HipHop` · `Trap` · `Acid` · `Funk` · `Jazz` · `Ambient` · `Drum&Bass` · `Minimal` · `Latin` · `Industrial` · `Reggae` · `Pop` · `Rock` · `Electronic` · `EDM` · `Urban` · `Arpeggio` · `Berlin School`

Each style has several variants; one is chosen at random on each press, so repeated generates differ within the genre.

### Groove & Humanize

**GROOVE** (0–100 %, default 50 %, saved with the preset) sets how much the generators make the pattern breathe like a drummer. **HUMANIZE** applies the same to the pattern (or fill) shown, as many times as you like, in the selected style. At 0 % the notes stay as written.

| Aspect | What it does |
|--------|--------------|
| **Velocity** | Metric dynamics: the downbeat and the beats strong, 8ths a little softer, 16ths softest. Hats alternate more, kick less. A small push on the backbeat (snare / clap on 2 and 4), a slow random walk per track (phrasing, so bars don't sound copy-pasted) and the style's jitter (wide on Jazz / Funk, tight on EDM) |
| **Accents** | On downbeats and backbeats (kick, snare, clap, cymbal) by the style's accent rate, now and then a syncopated accent on the hats; never more than 4 per bar |
| **Ghost notes** (COMPLEX) | Soft snare ghosts (velocity ~26–54) where a drummer plays them: around the backbeat (the 16ths before / after 2 and 4) and on the "a" of the beats, at most 4 per bar. Hat ghosts in the gaps of 8th-note hats. Rare kick ghosts next to a kick. Density follows the style (high on Jazz / Funk, low on EDM / Trap) |

EUCLIDEAN uses GROOVE for velocity and accents (no ghost notes).

---

## Euclidean Generator

**EUCLIDEAN** opens the generator (Bjorklund algorithm: `pulses` spread as evenly as possible over `steps`).

| Control | Range | Description |
|---------|-------|-------------|
| **Steps** | 1–16 | Pattern length; also sets the track length |
| **Pulses** | 0–steps | Hits spread across the steps |
| **Rotation** | 0–steps−1 | Shifts the pattern |
| **Velocity** | 1–127 | Velocity of the hits |
| **Accent** | on/off | Accent on the hits |
| **Tracks** | 11 boxes | Tracks that get a pattern |

Each selected track gets **its own** pattern: pulses (±2) and rotation vary, so the rhythms interlock instead of doubling. **REGEN** (shown after the first run) runs it again with the same settings for a fresh variation.

---

## MIDI Import

**IMPORT MIDI** reads a Standard MIDI File (format 0 or 1), quantizes the notes to 16ths and writes **up to 8 bars** into consecutive patterns, starting from the selected one (bar 1 → selected, bar 2 → the next…). Notes go to the track with the same note, otherwise to the nearest GM drum family (e.g. 35/36 → Kick, 40 → Snare, 44 → Closed HH, 51 → Cymbal). The slots are named `MIDI 1`, `MIDI 2`…

---

## Presets

**PRESETS** opens the preset list.

| Action | How |
|--------|-----|
| **Save new** | Type a name and press Enter or **SAVE** |
| **Load** | Click a preset row |
| **Overwrite** | The amber 💾 icon on a row; a **PRESET SAVED** toast confirms it |
| **Delete** | The red 🗑 icon |

A preset holds all 8 patterns (steps, lengths, names), the fill, the 11 tracks (name, part, note, volume, mute / solo), chain, autofill, swing, master, repeat, transpose and the transport options. Presets are files in `drum_presets/` in the data folder. The current state is also **saved automatically** (`drum_machine.json`) and restored at the next launch.

The samples are not in the preset: they belong to the drum part's preset (save it in a bank, or use KITS…).

---

## MIDI Learn

**Right-click** a learnable control: it turns amber; then play a note or move a controller (any MIDI channel). **Right-click** again while armed to cancel. On a learned control, right-click learns it again and **Alt + right-click** forgets it. The control's tooltip shows its assignment. The patterns A–H have **MIDI Learn** and **Remove MIDI** in their right-click menu.

| Control | MIDI action |
|---------|-------------|
| **PLAY / STOP** | Toggles play / stop on the press (also on the **MIDI** page, **MIDI CC** tab: **DRUM PLAY**, with a CC number) |
| **FILL** | Triggers the fill (NOW / BAR as set) |
| **REPEAT** | Repeat while held |
| **Tabs A–H** | Selects the pattern (quantized when SYNC RETRIG is on) |

A learned note or CC drives only the Drum Machine: it doesn't play a part. The assignments are global (not per preset) and saved in `drum_learn.json`. The MIDI Monitor logs the learning and each action.

---

## Not in this version

These parts of the original brief are not implemented: per-sequence sound inheritance (the sounds belong to the tracks), the pattern History, Launchpad / Rig controller integration, the Songs view and the per-voice bassline.
