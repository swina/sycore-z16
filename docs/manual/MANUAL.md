# SY.CORE Z-16 — User Manual & Sound Design Guide

**16-Channel Multitimbral · 128-Voice Morph Filter Sampler & Synthesizer**  
*19" 2U Hardware Rack Architecture · Native Rust Real-Time DSP · 6/12-Pole Morph Filters · `.E4B` / `.SFZ` / `.WAV` Sampler*  
Conceived and developed by **Antonio Nardone** · Copyright (C) 2026 · GNU GPL v3 or later

---

## Table of Contents

1. [Instrument Overview & Signal Flow](#1-instrument-overview--signal-flow)
2. [Installation, Launch & System Requirements](#2-installation-launch--system-requirements)
3. [Interface Navigation & Top Hardware Strip](#3-interface-navigation--top-hardware-strip)
4. [Main Panel & OLED Display](#4-main-panel--oled-display)
   - [Recessed OLED Display & Category Filter](#recessed-oled-display--category-filter)
   - [Interactive Morph Filter Graph](#interactive-morph-filter-graph)
   - [Parameter Knobs & MIDI A–P Knobs](#parameter-knobs--midi-ap-knobs)
   - [Bottom Hardware Control Rail](#bottom-hardware-control-rail)
5. [16-Channel Part Mixer](#5-16-channel-part-mixer)
   - [Layers: Several Parts on One MIDI IN](#layers-several-parts-on-one-midi-in)
6. [Step Sequencer (SEQ)](#6-step-sequencer-seq)
   - [Transport, Trigger & Key](#transport-trigger--key)
   - [Clock & Density (all sequencers)](#clock--density-all-sequencers)
   - [Steps](#steps)
   - [Sequence Generator](#sequence-generator)
   - [Step Parameters P1–P8](#step-parameters-p1p8)
   - [Sequence Library](#sequence-library)
7. [Voice, Synth & Morph Filter Editor](#7-voice-synth--morph-filter-editor)
   - [Internal Synthesizer & Sample Engine](#internal-synthesizer--sample-engine)
   - [Morph Filter Models](#morph-filter-models)
   - [3 × 5-Stage DADSR Envelopes & Dual LFOs](#3--5-stage-dadsr-envelopes--dual-lfos)
   - [KNOBS / SLIDERS Display](#knobs--sliders-display)
8. [Preset FX & Master FX Sends](#8-preset-fx--master-fx-sends)
   - [Per-Preset Master FX Sends (Aux A & Aux B) with MIDI A–P Control](#per-preset-master-fx-sends-aux-a--aux-b-with-midi-ap-control)
   - [Dual Per-Preset Insert FX Slots (Slot 1 → Slot 2)](#dual-per-preset-insert-fx-slots-slot-1--slot-2)
9. [24-Slot Modulation Matrix & Cord-to-Cord Routing](#9-24-slot-modulation-matrix--cord-to-cord-routing)
10. [Output & Multi-Out Bus Matrix](#10-output--multi-out-bus-matrix)
11. [Keymap & Sample Zones (`.E4B`, `.SF2`, `.SFZ`, `.WAV`)](#11-keymap--sample-zones-e4b-sf2-sfz-wav)
12. [Bank, Preset & Category Manager](#12-bank-preset--category-manager)
13. [Parametric Preset Generator](#13-parametric-preset-generator)
13b. [Drum Machine](#13b-drum-machine)
14. [MIDI Settings, MIDI Learn & Default CC Chart](#14-midi-settings-midi-learn--default-cc-chart)
15. [Audio Settings & Multi-Channel Hardware I/O](#15-audio-settings--multi-channel-hardware-io)
16. [Factory Bank Reference & Data Storage](#16-factory-bank-reference--data-storage)
17. [Troubleshooting & Performance Tips](#17-troubleshooting--performance-tips)

---

## 1. Instrument Overview & Signal Flow

**SY.CORE Z-16** is a standalone 16-channel multitimbral polyphonic sampler and synthesizer built on a zero-allocation, lock-free native Rust audio engine (`cpal`, `midir`, `crossbeam-channel`, `hound`) inside a Tauri v2 desktop chassis. Inspired by the hardware rack samplers of the 1990s, it combines real-time 6-to-12-pole morph filter spectral morphing filters, dual per-preset insert effects, a 24-slot Cord-to-Cord modulation matrix, multi-out studio bus routing, and native `.E4B`, `.SFZ`, and `.WAV` multisample playback.

### Core Specifications

| Specification | Value |
|---|---|
| **Multitimbral Parts** | 16 independent parts (`CH 01` – `CH 16`), each on its own MIDI channel or layered with other parts on one **MIDI IN** |
| **Shared Polyphony** | 128 voices dynamically allocated with smart voice stealing |
| **Sound Sources** | Multi-zone 4-point Hermite sample playback + 6-waveform internal synth |
| **Morph Filter** | 6-pole (12 dB/oct) or 12-pole (24 dB/oct) stereo biquad cascade morphing continuously between 2 of 10 spectral models |
| **Envelopes** | 3 × 5-stage **DADSR** per channel (`Env 1 Amp`, `Env 2 Filter`, `Env 3 Aux`) |
| **LFOs** | 2 × multi-waveform LFOs per channel (Free Hz or MIDI Clock synced) |
| **Modulation Matrix** | 24 bipolar slots (`-100%` to `+100%`) including **Cord-to-Cord** (`Coord 01`–`Coord 24`) |
| **Step Sequencer** | One per part: up to 64 steps × 4 notes, 8 per-step parameters (P1–P8), generator, sync to external MIDI clock |
| **Macro Controllers** | 16 global hardware macros (`MIDI A` – `MIDI P`, default CC#20–CC#35) with MIDI Learn |
| **Per-Preset Insert FX** | 2 serial stereo insert slots per channel (8 DSP algorithms + Bypass) |
| **Master Aux FX Buses** | 2 global stereo sends: **Master FX 1 (Aux A — Algorithmic Reverb)** & **Master FX 2 (Aux B — Stereo Chorus/Delay)** |
| **Output Routing** | 8 stereo buses (`OUT 1/2` – `OUT 15/16`) + 8 mono direct outs (`MONO 1` – `MONO 8`) + optional 2-ch downmix |
| **Sample Formats** | Native `.E4B` (big-endian and little-endian), `.SFZ`, and `.WAV` / `.FLAC` folders (loop points from the `smpl` chunk) |
| **Audio Backends** | WASAPI (Windows default), ASIO (optional build), CoreAudio (macOS), ALSA / JACK (Linux) |
| **Window Size** | 1200 × 800 default (resizable, minimum 1180 × 740) |

### Audio Signal Flow

<img src="images/audio_signal_flow.drawio.png"/>  

```text
[ Per-Channel Sound Source (CH 01–16) ]
  Multisample Zones (.E4B / .SFZ / .WAV)
       OR Internal Synth (Saw / Square / Sine / Sub / Noise / FM Bell)
                    │
                    ▼
[ Stereo Morph Filter (6-Pole / 12-Pole) ]
  Frame A ◄── MORPH (-100%..+100%) ──► Frame B
  Cutoff (20 Hz–20 kHz) · Resonance · Nonlinear Drive
                    │
                    ▼
[ Per-Voice Amp Envelope (Env 1) & Pan ] ──► Summed per MIDI Channel
                    │
                    ▼
[ Per-Preset Insert FX Chain ]
  Insert FX Slot 1  ──►  Insert FX Slot 2
  (Chorus / Phaser / Flanger / Delay / Drive / Compressor / Tilt EQ /
   Tremolo / Bitcrush)
                    │
                    ├──► Dry Channel Mix (Volume / Pan / Mute / Solo)
                    │        └──► Assigned Output Bus (OUT 1/2..15/16 or MONO 1..8)
                    │
                    ├──► Master FX 1 Send (Aux A) ──► Algorithmic Reverb    ──► Selectable Return Bus
                    └──► Master FX 2 Send (Aux B) ──► Stereo Chorus / Delay ──► Selectable Return Bus
                                                                                     │
                                                                                     ▼
                                              [ Per-Bus Master Gain + Transparent Soft-Limiter ]
                                                                                     │
                                                                                     ▼
                                                  [ Hardware Audio Outputs (2..16+ Channels) ]
```

---

## 2. Installation, Launch & System Requirements

### Running in Development Mode
```bash
cd sycore-z16
npx @tauri-apps/cli@2 dev
```

### Building a Standalone Desktop Binary
```bash
# Default native audio backend (WASAPI on Windows, CoreAudio on macOS, ALSA on Linux)
npx @tauri-apps/cli@2 build

# Windows with Steinberg ASIO support
powershell -ExecutionPolicy Bypass -File installer\build-windows.ps1 -Asio

# Linux with JACK Audio Connection Kit support
npx @tauri-apps/cli@2 build --features jack
```

### Welcome Splash Screen
On launch, SY.CORE Z-16 displays its hardware power-on splash screen. Click **POWER ON** (or press `Enter` or `Space`) to enter the main rack faceplate. Enable the **Skip intro on next launch** option if you prefer to boot directly into the Main Panel. You can reopen the splash/about screen at any time by clicking the **SY.CORE Z-16** brand badge in the top-left corner.

---

## 3. Interface Navigation & Top Hardware Strip

The top rack strip stays visible across all pages:

- **SY.CORE Z-16 Brand Plate** — Click to view the hardware welcome screen.
- **CH Selector (`◀` / `▶`)** — Selects the active part (`CH 01` – `CH 16`). Main Panel, Voice & Filter, Preset FX, Modulation Matrix, Sequencer, Keymap and Preset Generator edits apply to this part.
- **STATUS** — Audio engine LED; click it for **MIDI PANIC** (all sound off on every part).
- **MON** — Cyan LED, lit while the Live MIDI Monitor is on (see [MIDI Settings](#14-midi-settings-midi-learn--default-cc-chart)).
- **MIDI STATUS** — Flashes on incoming MIDI.
- **MIDI LEARN** — Arm it, then click or turn any knob `MIDI A`–`MIDI P` to bind your controller's CC.
- **BPM** — Current tempo (internal or followed from MIDI clock). **Click it, or press `B`**, to write another one (30–300, also with a decimal): `Enter` confirms, `Esc` leaves it as it was, the up / down arrows change it by 1, with `Shift` by 0.1. The mouse wheel over it does the same at once. It can't be changed here with an external clock, or in the plugin, where the tempo is the one of the DAW. **EXT** appears beside it while an external MIDI clock drives the sequencers.
- **MASTER** — Global master output level before the bus soft-limiter.
- **OUT / VOX / CPU** — Active hardware outputs, active voices (`/ 128`) and DSP CPU load.

### Navigation Bar Pages

| Page | Key | Purpose |
|---|---|---|
| **MAIN** | `F1` | Rack faceplate: OLED display, live filter curve, VOL strip, meters, parameter knobs + `MIDI A–P` knobs, bottom control rail |
| **PERFORMANCE** | `F2` | General PLAY, 16 touch pads, stages, REC ([13c](#13c-performance)) |
| **SETLIST** | `F3` | Tracks with crossfade, each with its performance, app only ([13d](#13d-setlist)) |
| **MASTER** | `Shift+F4` | Makes a finished file of a recording, app only ([MASTER](#master)) |
| **VOICE & FILTER** | `F4` | Oscillator / sample mode, Morph Filter (Frame A/B), 3 DADSR envelopes, 2 LFOs (KNOBS or SLIDERS) |
| **FX** | `F5` | Per-preset Master FX 1/2 sends with `MIDI A–P` control + 2 serial insert FX slots (KNOBS or SLIDERS) |
| **MOD MATRIX** | `F6` | 24-slot bipolar matrix with Cord-to-Cord routing and macro mapping |
| **PRESET GEN** | `F7` | Parametric Preset Generator |
| **DRUMS** | `F8` | Drum Machine: 11 tracks, 8 patterns, fill, chain |
| **BANKS** | `F9` | Opens the Bank & Preset Manager for the current part |
| **MIXER** | `F10` | 16-part mixer: MIDI IN / layers, mute, solo, Program Change, volume, pan, aux |
| **KEYMAP & ZONES** | `F11` | Sample zone editor and `.E4B` / `.SFZ` / `.WAV` import |
| **OUTPUT BUS** | `F12` | Multi-out bus routing per part, Master FX A / B parameters and returns, stereo downmix |
| **MIDI** | `Shift+F1` | Tabs: **MIDI SETTINGS** (input device, Live MIDI Monitor), **MIDI CC** (CC mapping & MIDI Learn), **KEYBOARD SPLIT** |
| **AUDIO** | `Shift+F2` | Audio driver, output device, sample rate, buffer size, CPU / multi-core settings |
| **?** | `Shift+F3` | Opens this manual in the browser (also from the intro screen) |

**`Q` / `W`**, or **`PageUp` / `PageDown`**, load the preset before / after on the current part, from every page, as ▲ ▼ beside its name do: within the category, if one is chosen on the MAIN page. Hold the key to go through them. With **CAT** lit, beside the arrows in the top bar, only through presets of the same category as the one the part has now: from a bass to the next bass. The Launchkey's arrows too.

**`T`** changes what starts the sequence of the current part: MANUAL → TRANSPORT → KEY, as the button beside **SEQ** on the display of the MAIN page.

**`A`** arms the sequencer of the current part, or switches it off, as the **SEQ** button does: with TRIGGER **MANUAL** it plays at once, with **TRANSPORT** or **KEY** it waits. **ARM** is lit while it is on. The preset is not changed: it is loaded armed or not as it was saved, and **SAVE** keeps how it is now. With PERFORMANCE on, the parts on its pads are armed from there.

**`K`** changes the **KEY** of the sequence of the current part: STAY (fixed) ↔ FOLLOW (the note played transposes it).

**`E` / `R`** load the sequence of the library before / after on the current part, from every page, as ◀ ▶ of the Step Sequencer do: among those shown in the **LIBRARY**, as filtered and sorted there. Hold the key to go through them. What was on the part is replaced: **STORE** keeps it first. In PERFORMANCE, on a part of the pads, only from the Step Sequencer page.

**`S`** opens the **Step Sequencer** of the current part; once more, it goes back to the page you were on. From **PERFORMANCE** it opens the sequence of a pad, see [EDIT](#edit).

**`O`**, on the **PERFORMANCE** page, turns [SOLO](#controls-left) on and off, and **`C`** (*capture*) begins and ends a [take](#takes-what-you-play-with-its-stage). **`F`** is the **FILL** of the drums, **`D`** opens and closes [EDIT](#edit).

**`B`** writes the tempo in the top bar.

**`Ctrl+S`**, or **SAVE** beside the preset name in the top bar, saves the preset of the current part from every page. SAVE is lit when there are changes not saved. In the window `Enter` confirms with the name, bank and category shown, `Esc` closes it.

While you write in a field, or a drop-down list has the focus, these keys do nothing.

The keys do nothing while a window is open over the page. In the plugin some DAWs keep them for themselves.

The **Step Sequencer** page has no button in the bar: open it with the `S` key, or the **SEQ ▸** label on the Main Panel rail.

---

## 4. Main Panel & OLED Display

The **Main Panel** reproduces a dedicated 2U studio hardware faceplate engineered for fast live performance and hands-on sound sculpting.

### Recessed OLED Display & Category Filter

The left side of the OLED shows the active part's preset number, preset name (`*` = unsaved changes), active bank, output bus, sound mode (`SYNTH` or `SAMPLE (nZ)`), live `MORPH`, `CUTOFF`, and `RES` readouts, and the preset category.

- **LAYER line** — When the selected part shares its MIDI IN with other parts (see [Layers](#layers-several-parts-on-one-midi-in)), a line under the category shows the layer, e.g. `LAYER > 1-2-3  MIDI IN 1`. The part you are viewing is underlined; hover for the full list.

- **SEQ line** — Only while the sequencer is armed (**A**, or the **SEQ** button): the steps of the sequence, a button with what starts it, **STAY / FOLLOW** (a click, or `K`, changes it) and, if one is learned, the **MIDI trigger**: its note or CC. A click (or the `T` key) goes on: **MANUAL** → **TRANSPORT** → **KEY** (see [Transport, Trigger & Key](#transport-trigger--key)). A sequence that plays is stopped. An armed one stays armed in TRANSPORT and KEY; in MANUAL the **SEQ** button goes off, press it to play. If the transport is already running, TRANSPORT waits for the next PLAY. SAVE keeps the choice in the preset. The parts on the pads of a PERFORMANCE that is on always follow PLAY.
- **Preset Prev (`▲`) / Next (`▼`)** — Steps through presets in the active bank and loads them onto the currently selected MIDI channel.
- **Click Preset Title** — Opens the **Bank & Preset Manager** modal for the current channel.
- **Favorite star (`☆` / `★`)** — Left of the preset name: a lit `★` means the part's preset is a favorite in the active bank; click to add / remove it (same favorites as the Bank & Preset Manager and its FAVORITES filter). Dimmed when the preset isn't in the active bank (e.g. just generated): SAVE it to a bank first.
- **Click Category Readout (Inline Category Filter)** — Clicking the category name in the lower-left corner of the OLED opens the **Preset Category Filter** dropdown menu:
  - Choose **`All Categories`** to clear any active filter and browse every preset in the active bank.
  - Choose any category present in the active bank (each displays its preset count, e.g. `ELECTRIC PIANO (4)`, `PAD (6)`).
  - When a category filter is active, the OLED category button illuminates in phosphor green with an active position badge (for example, `FLT 2/5`), and clicking **Preset Prev / Next** cycles exclusively through presets matching that category.
  - Selecting a category automatically loads its first matching preset if the current channel's preset does not belong to that category.
  - Press `Escape` or click outside the menu to dismiss it.
- **OLED Quick-Action Chips**:
  - **AUDITION C3** — Hold to trigger a C3 audition note on the selected part; release for note-off.
  - **PRESET FX** — Jumps directly to the channel's Preset FX & Master FX Send page.
  - **PRESET GEN** — Opens the Parametric Preset Generator targeted at the selected channel.
  - **IMPORT .E4B** — Launches the native `.E4B` Bank Browser.
  - **BANKS & PRESETS** — Opens the full Bank & Preset Manager.

### Interactive Morph Filter Graph

On the right of the OLED, a real-time spectral curve plots the interpolated 6/12-pole filter frequency response between Frame A and Frame B, followed by the **VOL** strip (part volume: drag or mouse wheel, double-click for 100%) and a stereo segmented peak meter. While the ENV knobs move, the display shows the AMP envelope shape.

- **Click and drag horizontally** across the filter canvas to sweep **Filter Cutoff** (`20 Hz – 20 kHz` logarithmic).
- **Click and drag vertically** across the filter canvas to adjust **Resonance** (`0% – 95%`).
- **ON / OFF** (display header) — switches the part's filter on or off (bypass; the curve turns grey), like ACTIVE / BYPASS on the VOICE page.
- **Double-click** on the curve (or the spectrum) — picks two random filter types for Frame A and Frame B; cutoff, resonance, morph, drive and poles stay.
- **UNDO** — brings back the preset's original filter with all its settings (types, cutoff, resonance, morph, drive, poles, ON / OFF), as it was when the preset was loaded or last saved.
- **SPECTRUM** (button in the display header) — switches the canvas to the preset's **spectrum** (top, log frequency, amber ticks on the note's harmonics, dashed centroid) and **harmonics 1–32** (bottom bars, odd amber / even cyan): one note rendered offline through the whole preset, as in PRESET GEN › SPECTRUM & HARMONICS (same analysis note). The header shows note, f0 and centroid. It re-analyses by itself shortly after a sound parameter changes; while the ENV knobs move the AMP envelope still appears, then the spectrum returns. Dragging is off in this view; click SPECTRUM again for the filter curve. The choice is remembered. Desktop app only.

### Parameter Knobs & MIDI A–P Knobs

Below the OLED the knobs are laid out on two rows, sized to fit the window:

- **FILTER** — `CUTOFF` and `RESONANCE` of the current part.
- **ENV 1** — `ATTACK` and `SUSTAIN` of the amp envelope.
- **MIDI A – MIDI P** — All 16 macro knobs, always visible (no pages).
- Drag **vertically** on any knob to adjust its value; **double-click** to reset.
- Each `MIDI A–P` label shows the destination(s) patched to that macro on the active part (for example `CUTOFF`, `MORPH`, `FX1 SND`, `PFX1 MIX`). Click a label to open the matching page.
- Moving an external controller mapped to `MIDI A`–`MIDI P` animates the corresponding LED ring in real time.

### Bottom Hardware Control Rail

- **SAVE** — Saves the current part's preset (to a bank with a category, `.json` export, or the 16-part multi).
- **COPY** — Saves the current state as a new preset `"<name> COPY"` in the active bank.
- **MATRIX** — Opens the Modulation Matrix.
- **SEQ** (button) — Enables / disables the part's step sequencer. With TRIGGER **MANUAL** it starts playing at once; with **TRANSPORT** or **KEY** it is *armed* (light-blue outline) and waits for MIDI Start or a held key. Lit while playing.
- **SEQ ▸** (label) — Opens the Step Sequencer page.
- **WAVEFORM (`◀` / `▶`)** — Cycles the internal oscillator waveform (`Saw`, `Square`, `Sine`, `Sub`, `Noise`, `FmBell`) or toggles Sample Mode when zones are loaded.
- **FILTER (`A` / `B`)** — Cycles the filter **Frame A** and **Frame B** models.
- **LATCH** — Notes stay on after the keys are released (per part):
  - **HOLD** `1`–`6` — How many notes stay latched.
  - **MODE** — **FIFO**: a new note releases the oldest; **BLOCK**: new notes are ignored while HOLD notes are latched.
  - Playing a latched note again retriggers it; turning LATCH off or PANIC releases all. Works with MIDI, the app keyboard and the sequencer's KEY / FOLLOW modes.
- **24dB / 12dB** — Flips the morph filter between **12-Pole (24 dB/oct)** and **6-Pole (12 dB/oct)**.
- **POLY / DRONE** — Normal polyphonic playback, or a sustained C3 drone preview for hands-free morph and FX tweaking.

LATCH, SEQ enable and the mixer settings are saved with the part's channel mix.

---

## 5. 16-Channel Part Mixer

Click **MIXER** in the navigation bar to view all 16 parts (`CH 01` – `CH 16`). Columns:

| Column | Function |
|---|---|
| **MIDI CH** | Part number, MIDI activity LED and audio peak meter |
| **IN** | **MIDI IN**: the MIDI channel (`1`–`16`) this part listens to. Default: its own channel |
| **M / S** | Mute / Solo |
| **PC** | Ticked: the part accepts MIDI Program Change. Unticked: PC is ignored (logged as `PC OFF` in the MIDI monitor) |
| **PRESET NAME** | Loaded preset and category; click to select the part |
| **OPEN (`^`)** | Opens the preset loader / `.E4B` / `.SFZ` / `.WAV` import for that part |
| **VOLUME / PAN** | Part level and stereo position (double-click Pan to center) |
| **AUX** | Send preset to Master FX 1 (Aux A) and Master FX 2 (Aux B) |
| **EDIT** | Selects the part and opens the Main Panel |

Buttons above the table: **PRESET GENERATOR**, **LOAD MULTI** (recalls a saved Multi-Setup: all 16 parts, mix, buses, BPM and macros), **SAVE MULTI** (saves the whole 16-part setup—presets, mix, MIDI IN, buses, Master FX and `MIDI A–P` CCs—as a Multi-Setup file) and **BACK TO MAIN PANEL**.

### Layers: Several Parts on One MIDI IN

To stack sounds, set several parts to the same **MIDI IN**. Example: set the **IN** of `CH 01`, `CH 02` and `CH 03` to `1` → everything received on MIDI channel 1 plays all three parts together.

- Layered parts show their **IN** highlighted in green; a part moved to another MIDI channel without a layer shows it in cyan. Hover for the list of parts in the layer.
- Notes, Pitch Bend, Channel Pressure, Mod Wheel (CC #1), Sustain (CC #64), All Notes Off (CC #120 / #123) and Program Change go to **every** part of the layer.
- **Tip:** untick **PC** on the extra parts of a layer, otherwise a Program Change loads the same preset on all of them.
- Each part keeps its own preset, volume, pan, bus, FX and sequencer, so you can balance and detune the layer freely.
- Changing a part's MIDI IN releases its held notes. The setting is saved with the part's mix and in Multi-Setups.
- The Main Panel shows `LAYER > 1-2-3` under the category when the selected part is layered.
- Sequencer MIDI triggers (learned CC / note) still listen to the MIDI channel they were learned on.

---

## 6. Step Sequencer (SEQ)

Each part has its own step sequencer, saved with the preset. Open it with **SEQ ▸** on the Main Panel rail; the **SEQ** button next to it enables / disables it. Steps are played sample-accurately by the audio engine.

### Transport, Trigger & Key

- **PLAY / STOP** — Start / stop the sequence (PLAY also enables the part's SEQ; STOP in MANUAL also disables it).
- **TRIGGER**:
  - **MANUAL** — PLAY, the SEQ button, or a learned MIDI trigger starts / stops it.
  - **TRANSPORT** — Follows MIDI Start / Continue / Stop (only enabled sequencers react).
  - **KEY** — Plays while a note is held on the part.
- **MIDI LEARN** (trigger) — Click what is written beside TRIGGER in the top bar (**NONE**, or the CC / note), then move a controller or press a key / pad: that CC or note (on any or one MIDI channel) starts / stops the sequence. `×` removes it.
- **KEY** — **STAY**: fixed key. **FOLLOW**: the received note transposes the sequence from **ROOT** (GENERATE sets ROOT to the generated key). In KEY / FOLLOW the part's notes drive the sequence only while it plays (FOLLOW) or while the sequencer is enabled (TRIGGER KEY); otherwise they sound normally.
- **LENGTH** (up to 64), **RATE** (`1/128` … `4/1`, with triplets `T` and dotted `.` values), **DIRECTION** (`FORWARD`, `REVERSE`, `PING-PONG`, `RANDOM`), **SWING**, **TRANSPOSE**.

### Clock & Density (all sequencers)

- **SEQ CLOCK** — **AUTO (MIDI CLOCK)**: the sequencers lock to incoming MIDI clock (24 PPQN), swing and every rate included, so they don't drift; without clock for ¼ s they run on the internal clock. **INTERNAL**: always the internal clock. MIDI Start puts step 1 on the downbeat; Continue resumes. **EXT** next to BPM shows the external clock is in charge.
- **SEQ DENSITY** — Live thinning: lower values mute the weakest active steps of each bar (16ths first, then 8ths, beats, half bar). The pattern itself is not changed. Assign a **CC** by number or **LEARN**.

### Steps

- 16 numbered step columns per **PAGE** (`A`–`D`). A click on a step selects it and lets you hear it. Each column has a segment for every note of the range used, like a VU meter: the notes of the step are lit, those of a muted step are only outlined.
- **EDIT** (the pencil in the top bar) — Only while it is lit can the steps be changed, here and in the STEP panel: drag the note bar to change the pitch, click the note name to select the step, drag the velocity bar (red = accent), **M** mutes the step.
- `◀` / `▶` shift all steps; in the top bar, **DUPLICATE** (the two sheets) copies the steps after themselves and doubles the length, **CLEAR** (the bin) empties them. These work without EDIT too.
- **STEP** panel, the **note** icon shows / hides the selected step: up to 4 notes, **VELOCITY**, **GATE**, **PROBABILITY**, accent, **TIE … STEPS** (0 = off: the notes are held for that many steps — the covered steps don't play and show dashed — and overlap the step after them, legato), **AUDITION** (plays the step directly, without starting the sequence).

### Recording from the keyboard

The **keyboard** icon in the top bar starts the recording, one step at a time, from step 1:

1. Play a note: it is written in the step, with its velocity, and sounds on this part. Notes added while others are held make a chord, up to 4; a note played after releasing them all takes their place.
2. Let go of all the keys: with **AUTO** on, it goes to the next step by itself. With AUTO off press **N** (or **NEXT STEP**). After the last step comes the first.
3. A **rest**: press the **sustain pedal**, **P** or **REST** with no key down. The step is emptied, and it goes on. **N** instead leaves the step as it was.
4. A **longer note**: press the same with the keys still down, once for each step more (a TIE).

**LEARN REST PAD** gives the rest to a pad, a key or a button of the MIDI keyboard: click it, then press the pad. It does it only while recording, but it loses what it had learned elsewhere; right-click forgets it. With AUTO let each note go before the next: played while one is still held, it makes a chord.

**Shift + N** goes back, **Del** empties the step, a click on a step goes there, **Esc** or the icon ends. The notes come from **MIDI CH 1**; another channel, or ANY CH, is chosen beside **FROM** and remembered. While recording, the notes of that channel don't play their usual parts. With a TRANSPOSE, what is written is such that the sequence sounds as you played.

### Sequence Generator

- **STYLE** — House, Techno, Hip Hop, Acid, Funk, Jazz, Ambient, Drum & Bass, Minimal, Latin, Industrial, Reggae, Pop, Rock, Electronic, Trap, EDM, Urban, Arpeggio, Berlin School, and the bass lines Root-5-Oct, Offbeat, Acid Slide, Walking.
- **KEY**, **SCALE** (Major, Minor, Harmonic Min, Pentatonic Maj / Min, Blues, Dorian, Phrygian, Lydian, Mixolydian, Locrian, Whole Tone, Hungarian Min, Chromatic), **OCTAVE**, **RANGE (OCT)**, **DENSITY**.
- **MELODY** (LINE with motif / CLASSIC random), **RHYTHM** (WEIGHTED / EUCLID / RANDOM, with **SYNCOPATION** and **EUCLID ROTATE**), **CHORDS** (OFF / CHORDS / ALT: the style's chord progression; on Arpeggio, Berlin School and bass styles every note becomes a chord stacked on it, ALT every other note), **VOICES**, **ARP ORDER**, **ARP NOTES**.
- **VELOCITY** shape (RANDOM, RAMP UP, RAMP DOWN, TRIANGLE, SINE) between **VEL MIN** and **VEL MAX**; **REGENERATE VELOCITY** changes only the velocities.
- **GENERATE** writes a new sequence.

### Step Parameters P1–P8

- Every step carries 8 parameters. In the STEP panel the **dial** icon, or choosing a parameter beside it, shows that parameter on all the steps: draw it there, with EDIT on.
- **SET P1–P8…** opens their window. Per parameter: tick it to have it generated by GENERATE, **DEST** (any Modulation Matrix destination) and **DEPTH** (where it acts, saved with the sequence: it keeps working when you change preset), **SHAPE**, **BASE** and **AMOUNT** (how it is drawn over the steps), and **REGEN Pn** to regenerate that parameter alone (ticked or not; the lane switches to it). **REGENERATE TICKED** (in the panel: **REGENERATE ALL**) regenerates every ticked one; notes never change.
- Under the parameter shown is written which Ps are on and where they act. `SEQ P1`–`SEQ P8` are also available as Modulation Matrix sources.

### Sequence Library

All the sequences in one place: **yours** (`seq_session.json`, up to 500), the **600 of the factory**, made for the demo performances and always there, and those on the pads of your **saved performances**. Only **STORE** keeps a sequence there, as generated or as you edited it: a **GENERATE** takes the place of the one before, so STORE first the one you like. The library of older versions has also those of every GENERATE: to take them away, choose **Mine · generated** in the window, **SELECT ALL**, **DELETE**. When yours are 500 the oldest of those make room; what you stored, renamed or imported is never removed.

- **`◀` / `▶`** — Walk through the library as it is filtered and sorted in its window: each press loads the previous / next sequence on the current part at once; the label shows its position (its name if you stay on it).
- **LIBRARY…** — Opens the window:
  - **Find** looks in name, category, style, key, sound and performance; more words narrow it down (`bass berlin`). The menus choose where the sequences come from (all, mine, stored, generated, factory, saved performances), the **category** and the **style**. A click on a column's title sorts by it, once more in the other direction.
  - Click selects a row, `Ctrl` + click adds one, `Shift` + click a range, **SELECT ALL** (`Ctrl`+`A`) all those shown; `↑` `↓` move. **▶** plays a sequence with the sound of the current part, in loop, not while the part's own is playing.
  - **LOAD ON CH** (or a double click) puts it on the current part.
  - **NAME** and **CATEGORY** can be changed on yours; the category on many at once. The others are read only: **COPY TO MINE** makes a copy to change.
  - **EXPORT JSON** — The selected sequences in one file, with everything they have.
  - **EXPORT MIDI** — One sequence to a `.mid` file, more to a folder, a file each (a file already there is not replaced). One time through the sequence, at its tempo, with swing, ties, accents, transpose and direction (RANDOM goes forward). Probabilities and P1–P8 have no place in MIDI: for those use JSON.
  - **IMPORT…** — One or more `.mid` and `.json` files. Sequences already present are skipped. From a MIDI file each track (and channel) with notes becomes a sequence: the rate and the swing are found from the notes, what is longer than 64 steps is divided in pieces of whole bars (16 at most), and a step keeps up to 4 notes, the lowest and the three highest.
  - **DELETE** — The selected ones of yours, after a second click.

Loading a sequence from the library takes its pattern (steps, length, rate, swing, direction, transpose, generator settings, root, P1–P8 routes); the part's trigger and key modes stay as they are.

---

## 7. Voice, Synth & Morph Filter Editor

### Internal Synthesizer & Sample Engine

Each channel operates either in **Internal Synth Mode** or **Sample Mode** (automatically engaged when `.E4B`, `.SFZ`, or `.WAV` zones are loaded, and manually switchable at any time):

- **Waveforms**: `Saw`, `Square`, `Sine`, `Sub`, `Noise`, `FmBell`
- **Oscillator / Voice Controls**:
  - **DETUNE** (`0–50 ct`) — Two oscillators detuned in opposite directions, osc A mostly left and osc B mostly right: the detune is heard as stereo width and slow movement. In mono the two oscillators beat (the classic "fat" analog sound); keep it low (3–10 ct) for basses and leads.
  - **OSC A / OSC B** — OSC B can have its own waveform (`Saw`, `Pulse / Square`, `Sine`; `= A` = same as OSC A) when OSC A is Saw, Square or Sine (Sub / Noise / FM Bell are combined modes and ignore it). Saw + Pulse is the classic layered analog pad / brass. **B LEVEL** (`0–100 %`) sets OSC B's level, **B SEMI** (`−24..+24`) its coarse tune (7 = fifth, 12 = octave), on top of DETUNE.
  - **WIDTH** (`0–100 %`) — Stereo placement of the two oscillators. `100 %` = OSC A mostly left, OSC B mostly right: a same-wave detune is heard as width, without tremolo (the default, and how older presets sound). `0 %` = both in the center, blended into one unison sound: use it when OSC B has its own wave or semitones (otherwise you hear two separate sounds, one per side). Giving OSC B its own wave or semitones on a 100 % patch sets WIDTH to 25 % automatically. At low WIDTH a same-wave detune beats like the classic mono "fat" sound.
  - **PW** (`5–95 %`) — Pulse width of the Square oscillators (50 % = square, narrower = thinner, nasal). For classic **PWM** route an LFO to `Synth Pulse Width` (±100 % = ±45 %) in the Modulation Matrix; `Synth OSC B Level` is also a destination.
  - **DRIFT** (`0–100 %`) — Analog drift: each oscillator's pitch wanders slowly and randomly (up to ±6 ct, independently for A and B), every note gets a small tuning tolerance (±3 ct) and each voice a slightly different cutoff (±0.15 oct), like the voice cards of a polysynth. 15–35 % = subtle warmth, 50 %+ = vintage / tape feel, 0 = perfectly stable. Presets saved before this control load with 0 (unchanged sound); new and factory sounds start at 25 %.
  - **Sub Oscillator Level** — Blends a warm one-octave-down fundamental sub layer.
  - **FM Index / Ratio** — Controls frequency-modulation harmonic brightness (key for metallic bells, chimes, and Electric Piano tines).
- **Anti-aliasing**: Saw, Square / PWM and the saw of `Sub` are band-limited with a 4-point PolyBLEP (integrated cubic B-spline: 2 samples corrected on each side of every edge), which keeps high notes far cleaner than the classic 2-point version and slightly softens the very top; the FM index is automatically limited on high notes so the sidebands stay below Nyquist; the filter **DRIVE** saturation is anti-aliased (ADAA). For the cleanest top end, run at `88.2` or `96 kHz`.
  - **Coarse Tune / Fine Tune** — Global pitch transposition in semitones and cents.
  - **VOICE: POLY / MONO** — POLY plays chords; MONO plays one note at a time with last-note priority: a key pressed while another is held moves the voice without retriggering the envelopes (legato), and releasing it returns to the key still held.
  - **SLIDE** (`OFF` to `5 s`) — Portamento time: the pitch glides to each new note. The knob is fine at short times (same scale as MIDI CC 5). Typical values:

    | Sound | SLIDE | Effect |
    |---|---|---|
    | Natural legato (strings, winds, voice) | 20–60 ms | Smooths the joins without an audible glide |
    | Lead synth / solos | 80–180 ms | Expressive, singing (best with SLIDE MODE LEGATO) |
    | Acid bass / TB-303 | 100–200 ms | The classic acid "meow" on tied steps |
    | 808 / Trap bass | 250–500 ms | Slow, clearly audible glide on octave jumps |
    | FX / risers / ambient | 1–5 s | Sirens, slow pitch movements on pads and drones |
  - **CURVE** (slide curve) — **EXP** (exponential): fast at first, slowing into the note (TB-303 / Minimoog, most natural). **LINEAR**: constant speed for the whole glide (808, modern FX).
  - **SLIDE MODE** — **ALWAYS**: every note slides from the previous one. **LEGATO**: only overlapping notes slide (and tied sequencer steps — MONO + SLIDE LEGATO + the Acid Slide style gives classic acid slides).
  - In SAMPLE mode, with zones loaded, the oscillator controls (OSC A / B, SUB, NOISE, DRIFT, DETUNE, WIDTH, FM, PW, B LEVEL, B SEMI) have no effect on the samples and are disabled; their values are kept for SYNTH. A note that no zone covers (key or velocity) is silent.
  - VOICE, SLIDE and SLIDE MODE work in SYNTH and SAMPLE mode and are saved with the preset. VOICE / SLIDE MODE / CURVE and the SLIDE control sit on one row under the filter graph.

### Morph Filter Models

SY.CORE Z-16's signature morph filter continuously interpolates pole/zero filter coefficients between **Frame A** (`Morph = -100%`) and **Frame B** (`Morph = +100%`) across 6 or 12 cascaded stereo poles with nonlinear inter-stage **Drive**:

| Filter Model | Display Label | Sonic Character |
|---|---|---|
| **LP 24dB Resonant** | `LP24 RES` | Deep, punchy 4-pole/12-pole analog low-pass with liquid resonance |
| **LP 12dB Classic** | `LP12 CLSC` | Open, airy vintage 2-pole/6-pole low-pass |
| **HP 24dB Resonant** | `HP24 RES` | Steep high-pass for thin air layers, sweeps, and sub sculpting |
| **BP 12dB Vocal** | `BP12 VOC` | Focused resonant bandpass for leads, brass, and nasal textures |
| **Vocal Formant Ah** | `FORMNT AH` | Open vowel spectral peaks ("Aah") for talking pads and choirs |
| **Vocal Formant Ee** | `FORMNT EE` | Bright, expressive upper-mid vowel ("Eee") |
| **Vocal Formant Oo** | `FORMNT OO` | Dark, hollow low-mid vowel ("Ooo") |
| **6-Stage Phaser Notch** | `PHASER 6S` | Deep comb-like moving phase notches when swept via Cutoff or Morph |
| **Metallic Comb** | `METL COMB` | Resonant metallic bell/karplus overtones and sci-fi ring textures |
| **Peak Tilt EQ** | `PEAK TILT` | Musical spectral tilt for natural acoustic instruments (Piano, E. Piano, Strings) |
| **Analog Ladder** | `LADDER 24` | Warm 4-pole transistor ladder: high resonance compresses and blooms instead of whistling, self-oscillates at the top. `POLES 6` = 12 dB/oct. DRIVE saturates the input. Morphs against any other frame by crossfade |

> **Sound Design Tip:** Assign `LFO 1` or `MIDI B` to **Filter Morph** (`FilterMorph`) with `FORMNT AH` on Frame A and `FORMNT EE` or `PHASER 6S` on Frame B to create classic evolving vocal and spectral sweeps.

### 3 × 5-Stage DADSR Envelopes & Dual LFOs

Each channel includes three full **5-stage DADSR envelopes** (`Delay → Attack → Hold → Decay → Sustain → Release`):

- **Env 1 (Amp)** — Shapes overall voice loudness contour.
- **Env 2 (Filter)** — Modulates filter cutoff, morph, or any destination in the Modulation Matrix.
- **Env 3 (Aux)** — Dedicated auxiliary contour for pitch envelopes, hammer transients, FM bursts, or delayed vibrato swells.

Each channel also provides **LFO 1** and **LFO 2**:

- **Waveforms**: `Sine`, `Triangle`, `Saw`, `Square`, `SampleHold`
- **Sync Modes**: Free-running frequency (`Hz`) or **MIDI Clock Sync** divisions: `4/1`, `2/1`, `1/1`, `1/2`, `1/4`, `1/8`, `1/8T`, `1/16`, `1/16T`
- **Fade-In / Delay** — Gradually introduces vibrato or filter motion after note-on.
- **KEY SYNC** — Restarts the LFO at every note.

### KNOBS / SLIDERS Display

The **KNOBS / SLIDERS** switch (top right of the page) shows the controls as sliders or as rotary encoders. In **KNOBS** mode each encoder shows the parameter name above and its value below, packed in grids:

- **FILTER** — `MORPH A↔B`, `CUTOFF`, `RESONANCE`, `DRIVE` on one row.
- **OSC** — `SUB`, `NOISE`, `DRIFT`, `DETUNE`, `WIDTH`, `FM AMT`, `FM RATIO`, `PW`, `B LEVEL`, `B SEMI`: 2 rows of 5 encoders (3 columns of sliders).
- **ENV 1–3** — 6 encoders in 3 columns × 2 rows; **LFO 1–2** — `RATE` and `DELAY` side by side.

Encoders: drag vertically (`Shift` = fine), mouse wheel = step, double-click = reset. Parameters routed in the Modulation Matrix show a dot. The choice is remembered and also applies to **PRESET FX**.

---

## 8. Preset FX & Master FX Sends

Open the **FX** page to configure each preset's own Master FX send routing and up to two dedicated serial insert effects. All Preset FX settings are stored directly inside the preset when saved to a bank or JSON file. Like VOICE & FILTER, the page has a **KNOBS / SLIDERS** switch. From left to right, one column each: **INSERT FX 1**, **INSERT FX 2**, **MASTER FX 1 SEND**, **MASTER FX 2 SEND** and, last, **PRESET AMP** with the limiter.

### Per-Preset Master FX Sends (Aux A & Aux B) with MIDI A–P Control

Every preset stores its own base send levels into the two global Master FX processors:

- **Master FX 1 Send (Aux A — Algorithmic Reverb)**: `0% – 100%` (default 18%)
- **Master FX 2 Send (Aux B — Stereo Chorus / Delay)**: `0% – 100%` (default 12%)
  - The delay uses the same time on left and right (stereo width comes from the chorus modulation in opposite phase and the cross feedback), so a centered sound stays centered.
- Banks and Multi-Setups saved when FX 1 was the Chorus / Delay and FX 2 the Reverb are converted on load: their sends and the cords aimed at them change place, so they sound the same.

Master FX 1 and 2 are **global** processors shared by all parts (their parameters are on the OUTPUT BUS page); each preset only stores how much of its sound it sends to them.

Both sends—and the DRY / WET MIX of the two insert slots—have a **Controller Assignment** selector (`MIDI A` – `MIDI P`, `ModWheel`, `Aftertouch`, `Velocity`, `LFO 1`, `LFO 2`, `Env 3`, or `Off`) with an **AMOUNT** (`-100%` to `+100%`). The controller **scales** the preset's base level:

| AMOUNT | Controller at 0 | Controller at max |
|---|---|---|
| `+100%` | no effect | the BASE level |
| `+50%` | half the BASE | the BASE level |
| `-100%` (inverted) | the BASE level | no effect |

So the **BASE** is the level you get with the controller fully up, and turning the controller down really removes the effect for that preset. Several controllers on the same FX multiply. LFOs act over their full swing (0 at their lowest point).

- Example: assign **`MIDI K`** at **`+100%`** to Master FX 1 with BASE `40%` — knob K at 0 = dry, K at max = 40% send.
- **EFFECTIVE SEND** shows the result with the current knob positions.
- These are Modulation Matrix cords with the destinations `Master FX 1/2 Send × (0..base)` and `Preset FX 1/2 Mix × (0..base)`. The additive destinations (`Master FX 1 Send`, …: BASE + controller × AMOUNT) remain available in the matrix; a preset that still uses one shows `ADD (old)` on the row, and editing the row turns it into a scale cord.

### PRESET FX Templates

**TEMPLATES…** (in the FX chain banner) saves the current preset's FX setup under a name of your choice and applies it to other presets:

- A template holds the Master FX 1 / 2 sends, both insert FX slots (type, on / off, mix, parameters), AMP & LIMITER, and the **controllers** assigned to them (sends, insert mix and parameter cords, scale or additive).
- **SAVE CURRENT** stores the settings under the typed name (an existing name asks for a second click, then is overwritten). Click a template to select it (its name fills the field), **APPLY TO CH** (or double-click) replaces the part's FX settings and FX controllers; the other matrix cords stay. **DELETE** asks for a second click.
- **OVERWRITE** replaces the selected template with the part's current settings, keeping its name and DEFAULT mark; it asks for a second click. The template last applied or saved on the part is already selected when the window opens: apply, edit, **TEMPLATES… → OVERWRITE → CONFIRM OVERWRITE**.
- **SET DEFAULT** marks the selected template (★ DEFAULT, one at a time): the **PRESET GENERATOR** applies it to every preset it creates, in place of its own FX and FX controllers. **UNSET DEFAULT** lets the generator pick FX again.
- Templates are kept in `templates.json` in the data folder and are available to every preset and bank.

### Preset AMP: Compressor, Gain & Limiter

Each preset has its own output stage after the insert FX, saved with the preset (independent of the Mixer volume and MIDI CC #7), in this order:

- **COMP AMOUNT / ATTACK / RELEASE** — The same compressor as the insert effect, on the whole sound of the preset after both inserts, without taking a slot. AMOUNT at 0 is **OFF** (the default). **COMP REDUCTION** shows how much it works.
- **AMP GAIN** (`-24` to `+12 dB`, double-click = `0 dB`) — Balances presets against each other.
- **LIMITER** (on by default) — Look-ahead peak limiter (≈1.3 ms) that keeps the preset under the **CEILING** (`-24` to `0 dBFS`, default `-1 dBFS`); a final safety clamp means the ceiling is never exceeded. It protects ears and speakers from loud imported samples or extreme resonance / drive settings. **LIMITER REDUCTION** shows how hard it works: if it is always busy, lower AMP GAIN instead.
- The FX chain banner shows `COMP … · AMP … · LIM …` between FX 2 and the Master FX sends.

### Dual Per-Preset Insert FX Slots (Slot 1 → Slot 2)

Each preset can load up to **2 independent stereo insert processors** wired in series (`Slot 1 → Slot 2`), each with an **Enable/Bypass** switch, **Wet/Dry Mix**, three algorithm-specific parameters (`Param 1`, `Param 2`, `Param 3`), and optional `MIDI A–P` modulation targets (`InsertFx1Mix`, `InsertFx1Param`, `InsertFx2Mix`, `InsertFx2Param`):

| Insert FX Algorithm | Param 1 | Param 2 | Param 3 |
|---|---|---|---|
| **Off (Bypass)** | — | — | — |
| **Stereo Ensemble Chorus** | Rate (`0.15–4.00 Hz`) | Depth (`0–100%`) | Tone (`0–100%`) |
| **4-Stage Stereo Phaser** | Rate (`0.08–4.28 Hz`) | Depth (`0–100%`) | Feedback (`0–82%`) |
| **Jet Stereo Flanger** | Rate (`0.08–3.28 Hz`) | Depth (`0–100%`) | Feedback (`0–82%`) |
| **Ping-Pong Tape Delay** | Time (`35–795 ms`) | Feedback (`0–88%`) | Damp / Tone (`0–100%`) |
| **Tube / Tape Overdrive** | Drive (`0–100%`) | Tone (`0–100%`) | Output Trim (`35–150%`) |
| **Compressor** | Amount (`0–100%`) | Attack (`0.1–50 ms`) | Release (`40–800 ms`) |
| **3-Band Tilt EQ** | Low Shelf (`±9.0 dB`) | High Shelf (`±9.0 dB`) | Mid Body (`±7.0 dB`) |
| **Stereo Tremolo / Auto-Pan** | Rate (`0.25–12.00 Hz`) | Depth (`0–100%`) | Stereo Spread (`0–100%`) |
| **Vintage 12-Bit / Lo-Fi Crush** | Bit Depth (`16 → 2 bit`) | Downsample (`1x–20x`) | LPF Tone (`0–100%`) |

**Compressor** — 4:1 with a soft knee, both sides together (the stereo image stays still). **AMOUNT** lowers the threshold (0 to −36 dBFS) and makes up the level by itself: at 0 nothing changes. A slow **ATTACK** lets the hit through, a fast one flattens it; a short **RELEASE** pumps, a long one is smoother. **DRY / WET MIX** below 100 % is parallel compression, good on drums. **GAIN REDUCTION** shows how much it is working. It acts on the whole part: on the drum part, on the whole kit. AMOUNT can be moved from the Modulation Matrix (`Preset FX 1 / 2 Param 1`).

---

## 9. 24-Slot Modulation Matrix & Cord-to-Cord Routing

Each channel has a **24-slot Modulation Matrix** (`Coord 01` – `Coord 24`) with cords that can modulate other cords, shown in 3 columns of 8 cords; each cord's **AMOUNT** is an encoder (drag vertically, `Shift` = fine, wheel = step, double-click = 0). Presets saved with 16 cords load with the extra 8 empty. Every slot links a **Source** to a **Destination** with a bipolar **Amount** (`-100%` to `+100%`).

### Views: PATCH BAY · PIN MATRIX · CLASSIC
The same 24 cords can be edited in three views (buttons in the page header; the visual mode you used last is remembered):
- **PATCH BAY** — sources on the left, destinations on the right, a cable for each cord; drag the depth pill on the selected cable.
- **PIN MATRIX** — a grid with sources as rows (`S01…`) and destinations as columns (`D01…`, plus `C01…` columns for each active cord, for cord-to-cord). A pin at a crossing is a cord: its size shows the depth, a hollow ring means a negative amount, `×2` marks two cords on the same crossing.
  - Click an empty crossing to patch (first free cord, +45%); click a pin to select it (row and column are highlighted); double-click a pin to unpatch.
  - Depth: drag a pin up/down, mouse wheel over it (`Shift` = ±10%), or the footer slider; **0** resets, **±** inverts, **UNPATCH** removes it.
  - **SHOW USED / ALL**: only the sources and destinations in use, or the full catalog grouped by section.
  - Removing a cord also removes the cords that were modulating it.
- **CLASSIC** — the 3 × 8 cord table with source / amount encoder / destination per row.

### Available Sources (33)
- **Performance**: `Velocity`, `KeyTrack`, `ModWheel CC1`, `Aftertouch`
- **Envelopes**: `Env 1 (Amp)`, `Env 2 (Filter)`, `Env 3 (Aux)`
- **LFOs**: `LFO 1`, `LFO 2`
- **Hardware Macros**: `MIDI A` through `MIDI P` (16 global macros)
- **Sequencer**: `SEQ P1` through `SEQ P8` (per-step parameters of the part's sequence)

### Available Destinations (76)
- **Voice & Pitch**: `Pitch (±12 st)`, `Amp Level`, `Pan`, `Sample Start`
- **Morph Filter**: `Filter Cutoff`, `Filter Resonance`, `Filter Morph`, `Filter Drive`
- **Envelopes**: `Delay`, `Attack`, `Hold`, `Decay`, `Sustain` and `Release` of each of the three envelopes
- **LFOs**: `LFO 1 / 2 Rate`, `LFO 1 / 2 Rate × (0..max)` (scales the rate from still to its setting), `LFO 1 / 2 Delay`
- **Synth (SYNTH mode)**: `Synth Sub Level`, `Synth Noise Level`, `Synth Detune (±50 ct)`, `Synth FM Amount`, `Synth FM Ratio (±7.5x)`, `Synth Pulse Width (±45%)`, `Synth OSC B Level`
- **Slide**: `Slide Time (0..5 s)` — moves the SLIDE knob position (±100% = the whole OFF..5 s range), so a preset with SLIDE OFF can glide through a cord. Read at each note (e.g. `Velocity → Slide Time`: only hard notes glide) and while gliding (LFO / Mod Wheel change the speed). MIDI CC 65 Portamento Off still disables it.
- **Effects**: `Master FX 1 Send (Aux A)`, `Master FX 2 Send (Aux B)`, `Preset FX 1 Mix`, `Preset FX 1 Param 1`, `Preset FX 2 Mix`, `Preset FX 2 Param 1`, and the `× (0..base)` versions of the two sends and the two mixes
- **Output of the preset**: `Comp Amount` (±100 % = the whole range, added to COMP AMOUNT: a cord alone can bring the compressor in) and `Gain (±24 dB)`, added to AMP GAIN, never above `+12 dB`. As the effects, they are of the whole part and not of each note: they follow the LFOs, `MIDI A–P`, Mod Wheel, Aftertouch and `SEQ P1–P8`; Velocity, Key and the envelopes don't move them (for those there is `Amp Level`)
- **Cord-to-Cord**: `Coord 01 Amt` through `Coord 24 Amt`

### Matrix Templates

**TEMPLATES…** on the Modulation Matrix page saves the 24 cords (cord-to-cord included) under a name, to reuse them as **modulation blocks**:

- **ADD TO CH** (or double-click) adds the template's cords to the preset's free slots; the existing cords stay, so several templates can be stacked. Cord-to-cord links follow their cord to its new slot, and a cord the preset already has (same source, destination and amount) is not doubled.
- If the free slots are not enough, nothing is added and a message says how many are needed.
- To load a template alone, press **CLEAR MATRIX** first.
- **SAVE CURRENT** and **OVERWRITE** store **all** the cords of the matrix. To edit a block: **CLEAR MATRIX**, ADD it, change it, **OVERWRITE**.

### How Cord-to-Cord Modulation Works
Any slot can modulate the **depth (`Amount`) of another slot**. For example:
1. **Coord 01**: `LFO 1` → `Pitch` (`Amount: 0%`)
2. **Coord 02**: `ModWheel CC1` → `Coord 01 Amt` (`Amount: +22%`)

Now pushing the Mod Wheel smoothly scales the amount of LFO 1 vibrato without needing a hardwired vibrato bus. You can apply the exact same technique to scale filter morph depth with Aftertouch, or scale FX send motion with Env 3.

---

## 10. Output & Multi-Out Bus Matrix

The **OUTPUT BUS** page controls studio multi-channel audio routing and the two global Master Aux FX engines:

- **16-Channel Bus Assignment**: Route each of the 16 MIDI channels independently to:
  - **8 Stereo Buses**: `OUT 1/2`, `OUT 3/4`, `OUT 5/6`, `OUT 7/8`, `OUT 9/10`, `OUT 11/12`, `OUT 13/14`, `OUT 15/16`
  - **8 Mono Direct Outputs**: `MONO 1` through `MONO 8`
- **Stereo Downmix Mode**: When using a standard 2-channel laptop or headphone interface, enable **Force Stereo Downmix (OUT 1/2)** to fold all active buses cleanly into stereo `MAIN 1/2` without losing channels assigned to `OUT 3/4`–`15/16`.
- **Master FX 1 (Aux A — Algorithmic Reverb)**: Adjustable room size/decay, high-frequency damping, return level, and selectable stereo return bus (`MAIN 1/2` through `SUB 15/16`).
- **Master FX 2 (Aux B — Stereo Chorus / Delay)**: Adjustable delay/chorus time, feedback, modulation depth, return level, and selectable stereo return bus.
- **Per-Bus Meters & Soft Limiter**: Each stereo bus has independent L/R level metering and a transparent soft-clipping limiter to prevent harsh digital overs.

---

## 11. Keymap & Sample Zones (`.E4B`, `.SF2`, `.SFZ`, `.WAV`)

The **KEYMAP & ZONES** page lets you inspect, edit, and build multisampled instruments with up to 4-point cubic Hermite interpolation and click-free crossfaded looping.

### Importing Samples & Banks

> **Your samples, your responsibility.** Load only SoundFonts, banks and samples you have the right to use. Banks and packs exported with their samples contain copies of them: share them only if their license allows it.

1. **`.E4B` Banks (`IMPORT .E4B`)**:
   - Opens the native binary **`.E4B` (FORM/E4B0 IFF)** parser: banks made by E-mu hardware samplers (big-endian) and by Emulator X (little-endian).
   - Extracts preset tables (`TOC1` / `E4P1`), key/velocity splits, root keys, loop markers, and 16-bit PCM sample audio (`E4S1`).
   - Inside the `.E4B` Bank Browser, you can audition and load a single preset onto the selected channel **or** import the entire `.E4B` bank directly into a new or existing SY.CORE Z-16 bank.
2. **SoundFont 2 (`IMPORT .SF2`)** — KEYMAP & ZONES and BANKS → BANKS:
   - Opens the same bank browser as `.E4B`: load one preset onto the part, or **MERGE TO BANK** (with sample extraction to WAV, so the bank doesn't need the `.sf2` any more).
   - Per zone: key / velocity ranges, root key, coarse / fine tune and sample pitch correction, attenuation, pan, sample start and loops. Linked stereo samples become one stereo zone.
   - Articulation (taken from the zone that plays middle C, since a SY.CORE program has one articulation and SF2 one per zone): volume envelope → ENV 1, modulation envelope → ENV 2 (filter) and ENV 3 (pitch), the 2-pole resonant filter → filter `LP12 CLSC`, modulation LFO → LFO 1, vibrato LFO → LFO 2, reverb / chorus sends → Master FX 1 / 2.
   - SF2 default modulators in the Modulation Matrix: velocity → filter cutoff (unless the file switches it off), mod wheel and channel pressure → vibrato depth (cord-to-cord on the vibrato slot); custom modulators from velocity / mod wheel / pressure to cutoff, attenuation or pan are translated, the others are listed as warnings.
   - **BATCH .SF2 / .ZIP** — Pick several `.sf2` and / or `.zip` files at once (every `.sf2` inside a zip is used; macOS `__MACOSX` entries are skipped). Choose **one bank per .sf2** (named after the SoundFont) or **all into one new bank**. Every preset is merged with its samples extracted to WAV; a progress window shows file and preset, and a summary reports presets, banks and any file that failed.
3. **`.SFZ` Instruments (`LOAD .SFZ`)**:
   - Imports standard `.sfz` multisample definitions including `<group>` and `<region>` key ranges, velocity layers, `pitch_keycenter`, tuning, and loop tags.
4. **`.WAV` Multisample Folder (`LOAD .WAV FOLDER`)**:
   - Scans a folder of `.wav` files and automatically detects pitch note names (e.g. `Piano_C3.wav`, `Bass_F#2.wav`, `60_Lead.wav`) to build a full chromatic keyboard map automatically.

### Zone Editing Parameters
Select any zone in the keymap table or interactive keyboard split bar to edit:
- **Key Range**: `Low Key` – `High Key` (`C-1` to `G9`)
- **Velocity Range**: `Low Vel` – `High Vel` (`0` – `127`)
- **Pitch**: `Root Key`, `Fine Tune (cents)`
- **Playback & Loop**: `Gain`, `Pan`, `Sample Start`, `Loop Enable`, `Loop Start`, `Loop End`

---

## 12. Bank, Preset & Category Manager

Click **BANKS** (or the OLED preset title) to open the page. It has two tabs: **PRESETS** to find and load sounds, **BANKS** for everything that acts on whole banks. The header shows the part the sounds are loaded onto.

### PRESETS tab
- **BANK**: the active bank. Its presets are listed below and answer to MIDI Program Change.
- **SAVE CH → BANK**: saves the part's current sound into a bank, with a name and a category.
- Search, filters, multi-selection, **ASSIGN CAT**, **MOVE** / **COPY**: see below.
- The list has a column each for Program Change number, name, category, type (Synth, E4B, SF2, SFZ, WAV) and number of zones.
- **LOAD**, or double-click a row, loads the preset.
- **✎** renames the preset: type the name, **Enter** or **OK** (**Esc** cancels). Favorites and the parts it is loaded on follow the new name. Two presets of a bank cannot have the same name.

### BANKS tab
- **YOUR BANKS**: click a bank to use it. It becomes the active bank, and the operations beside the list act on it. **+ NEW EMPTY BANK** adds one.
- **SELECTED BANK**: **CREATE PACK (.Z16)**, **EXPORT .JSON**, **EXPORT PC LIST** (the Program Change list), **ADD FROM .JSON** (adds the presets of a `.json` bank to this one), **DELETE BANK** (not for the built-in bank).
- **IMPORT A BANK**: sound pack, `.json` bank, `.E4B`, `.SF2`, or several `.sf2` / `.zip` together. When it is done, the PRESETS tab shows what was imported.
- **LOAD A SOUND ONTO CH …**: a preset `.json`, an `.SFZ` or a folder of WAV files, straight onto the part.
- **CATEGORIES** and **DATA FOLDER**.

### Sound Packs (`.z16`)
A sound pack is one ready-to-share file holding a whole bank **and all its samples**.
- **CREATE PACK (.Z16)**: a window asks for the pack name (the bank's name is suggested), author and description (optional), then where to save it. Sample files are copied, samples coming from `.E4B` / `.SF2` sources are rendered to WAV. If some zone samples cannot be found, a message reports how many.
- **SOUND PACK (.Z16)** under *IMPORT A BANK*: pick a `.z16` (a plain `.zip` with the same layout is accepted too). A window shows what the pack contains and asks for the **name of the new bank**, already filled in: confirm it or change it, then **IMPORT AS NEW BANK**. Your other banks don't change; if the name is taken, you are told and a ` (2)` suffix is added. Samples go to `banks/<bank>_samples/`; categories you don't have are added to the list.
- **Format**: zip with `manifest.json` (name, author, description, counts, categories, app version), `bank.x3bank.json` and `bank_samples/`. Paths inside the archive cannot escape the import folder.

### Search, Category Filter & Bulk Category Assignment
- **Find Search Input (Min. 3 Characters)**: Type 3 or more characters to instantly filter the preset list by preset name or category; click **Clear (`×`)** to reset.
- **Category Filter Dropdown**: Filter the bank list to show **All Categories** or only presets matching a specific category. Works in combination with the text search.
- **Source Filter Dropdown**: Show **All Sources** or only presets of one kind — **Synth** (oscillators, no samples), **E4B**, **SF2**, **SFZ** or **WAV** (WAV folder / other samples). Only the sources present in the bank are listed, with counts; each row shows a colored source tag. Combines with category, search and favorites. Presets saved before this version get their source from their samples (E4B / SF2 references) or their import category.
- **Multi-Selection (`SELECT ALL` / `DESELECT ALL`)**:
  - Check individual presets, or hold **`Shift` + Click** to select a contiguous range.
  - **SELECT ALL** selects every preset currently visible under the active search/category filter.
  - **DESELECT ALL** clears the current selection.
- **Bulk Assign Category (`ASSIGN CAT`)**: Pick a target category and click **ASSIGN CAT** to reclassify all selected presets at once (persisted immediately to disk).
- **Move / Copy to another bank (`MOVE` / `COPY`)**: Select presets (checkboxes, `Shift`+click, SELECT ALL), choose the target bank in **To: …** and click **MOVE** (removed from the active bank) or **COPY** (kept in both). A name already in the target bank gets ` (2)`, ` (3)`…; favorites follow the moved presets; samples are not duplicated (the presets keep pointing to the same sample files).

### Category Management (`EDIT CATEGORIES`)
Click **EDIT CATEGORIES** in the BANKS tab:
- **Add Category**: Create new custom categories (immediately available in filters, preset saving, and assignment menus).
- **Rename Category**: Rename an existing category—automatically updates every matching preset across all saved banks and refreshes the live channels.
- **Delete Category**: Remove an unused or unwanted category; any presets using that category are safely reassigned to `User`.
- All custom categories persist in `categories.json`.

---

## 13. Parametric Preset Generator

The **PRESET GEN** page generates complete, musical, stage-ready patches tailored to the currently selected channel—including oscillator/FM synthesis, Filter Frame A/B morph pairs, tailored DADSR envelopes, dual LFOs, automatic `MIDI A–H` + Cord-to-Cord modulation, and matched dual Preset Insert FX + Master FX sends.

### 16 Instrument Categories

| Category | Synthesis & Shaping Profile |
|---|---|
| **Pad** | Lush slow-swell stereo layers, vocal/analog filter morphing, chorus/reverb |
| **Lead** | Cutting resonant solos, expressive velocity/modwheel vibrato, tape delay/drive |
| **Bass** | Tight sub-reinforced foundations, punchy filter envelopes, controlled low-end drive |
| **Keys** | Classic polyphonic synth keys, clavinets, and bright harmonic bells |
| **Electric Piano** | Tine / reed / FM electric pianos, velocity-to-bark & brightness, auto-pan/tremolo, phaser/chorus, Cmaj9 auditioning |
| **Piano** | Acoustic grand/upright hammer transient + harmonic body, velocity-scaled spectral tilt EQ, natural string decay & hall reverb, Cmaj9 auditioning |
| **Pluck** | Percussive fast-decay envelopes, ping-pong delay, snappy resonant filter |
| **Drone** | Long evolving harmonic beds, slow multi-bar LFOs, deep spectral drift |
| **Arp/Seq** | Tempo-synced rhythmic sequences and tight gated envelopes |
| **Brass** | Polyphonic analog brass swells with delayed pitch/filter bloom |
| **Choir** | Vocal Formant (`Ah` / `Ee` / `Oo`) filter morph beds |
| **Strings** | Ensemble detuned saw layers with slow bow attack and stereo chorus |
| **FX/Atmos** | Experimental soundscapes, metallic comb sweeps, sample-and-hold motion |
| **Metallic** | Inharmonic FM bell and comb-resonator percussion/textures |
| **Organ** | Drawbar organ: OSC A 8' (Sine tonewheel or Square combo), OSC B sine at 4' / 2 2/3' / 2', SUB 16'; gate envelope with key click, LFO vibrato (MIDI A / Mod Wheel deepen it), low resonance, Chorus / Tremolo / Drive |
| **Drum/Perc** | One-shot percussion: Sine kick / tom / conga with an ENV 3 pitch drop, Noise hat / shaker / snare / clap through HP / BP, FM cowbell / rim / clave; ENV LENGTH sets the decay, mostly dry; the name follows the sound |

### 9 Character Moods
`Dark` · `Bright` · `Warm` · `Aggressive` · `Ethereal` · `Acid` · `Vintage` · `Cyber` · `Hypnotic`

### Generator Controls
- **Morph Focus**: `Auto`, `Analog LP24 → Peak Tilt`, `Analog Ladder 24` (LADDER 24 on A, mostly pure ladder with a little LP12 / Peak Tilt colour, resonance a bit higher), `Vocal Formant Morph`, `Acid Resonant → Phaser Notch`, `Metallic Comb → Bandpass`, or `HP24 Air → Classic LP12`. `Auto` also picks the ladder for Bass, Dark, Acid, Warm and Vintage sounds and now and then elsewhere.
- **Macro DNA Sliders**: **Evolving / Movement**, **Brightness / Cutoff**, **Resonance & Drive**, **Harmonic Density / FM**, and **Envelope Length**.
- **Options**:
  - **Keep Loaded Samples** — Generates fresh morph filter, envelope, modulation, and FX architecture *on top of* your currently loaded `.E4B` / `.SFZ` / `.WAV` multisamples.
  - **Auto MIDI A–H + Cord-to-Cord** — Automatically wires expressive front-panel macros and Cord-to-Cord depth routings.
  - **Auto-Audition** — Plays a musical preview phrase immediately after generating or mutating.
- **Actions**:
  - **RANDOMIZE DNA** — Picks a fresh random category, mood, and DNA balance.
  - **GENERATE PATCH** — Synthesizes a brand-new preset onto the selected channel.
  - **MUTATE ±18%** — Creates subtle musical variations of the current patch without losing its core identity.
  - **AUDITION** — Triggers a category-appropriate preview (e.g., rich Cmaj9 voicings for Piano / Electric Piano, basslines for Bass, chords for Pads).
  - **SAVE** — Saves the generated preset into a bank (with category), as a `.json` file or in the 16-part multi (same as SAVE on the Main Panel).
  - **Recent History**: Click any recently generated patch in the history list to recall it instantly.

### Spectrum & Harmonics

Below the patch preview, **SPECTRUM & HARMONICS** shows what the generated sound is made of. One note (choose `C2`–`C5`) of the current part's program is rendered inside the engine through the whole preset—oscillator or samples, morph filter, envelopes, insert FX, AMP and LIMITER—and analysed in its sustained part (left and right apart, so the beating of detuned oscillators doesn't show as false notches). It runs after every GENERATE / MUTATE, when the page opens and on **ANALYZE**. Indicative, not a measuring instrument.

- **Spectrum** (top): level per frequency band, 20 Hz – 20 kHz, with the spectral centroid marked. The small amber ticks are the harmonics of the note: peaks on the ticks are the note itself (on a high note they are few and far apart—that is normal); strong peaks *between* ticks are inharmonic partials, the metallic part.
- **Harmonics 1–32** (bottom): level of each harmonic of the note in dB; odd harmonics amber, even cyan; dim bars are more than 40 dB down.
- **BRIGHTNESS** — Spectral centroid (red above 3.5 kHz: bright / harsh).
- **HARMONICS** — How many harmonics are within 40 dB of the loudest (red above 24: very dense).
- **ODD/EVEN** — Above 0 dB: odd overtones dominate (hollow, square / clarinet-like); below: even-rich (warmer, saw / tube-like).
- **INHARMONIC** — Energy off the harmonic series: noise, detune beating, FM or comb partials (red above 35 %: metallic / noisy).

The generator favours an analog character: saw / square / sub oscillators with low-pass filter pairs, moderate resonance and drive, gentle detune; FM, comb, phaser and formant colours are reserved to keys, electric piano, metallic, FX, choir and a few moods.

---

## 13b. Drum Machine

The **DRUMS** page is a step-sequenced drum section: **11 tracks × 16 steps** (velocity, accent, ratchet, per-track length), **8 patterns A–H** with quantized switching, **Chain**, **Fill / Autofill**, **Stop@end**, **Repeater**, **Swing**, a **style generator** (20 styles, Simple / Complex), a **Euclidean** generator, **MIDI file import**, **presets** and **MIDI Learn**.

- Each track plays a MIDI note on a part (default part 10, GM drum map), so the drums use the Z-16's parts, mixer, FX and outputs. The synthesized **Z16 Synth Kit** is on part 10 at the first start (and in every new plugin instance); **KITS…** has an acoustic and a percussion one too; **⤓** loads your own sample per track.
- **Pattern Library**: yours, those of the factory, of the saved performances and presets, with search, listening, JSON and MIDI; **VARIATION** makes new ones from any of them.
- It runs sample-accurate in the audio engine on the internal BPM or the external MIDI clock, and follows MIDI Start / Stop and the DAW transport.
- The state is saved automatically; presets go in `drum_presets/`.

Full reference: [Drum Machine](DRUM_MACHINE.md).

---

## 13c. Performance

The **PERFORMANCE** page is made for playing live, also on a touch screen: a general **PLAY** and 16 pads. The upper row (**1–8**) selects a part, the lower one (**9–16**) brings it in and out with one of its sequences, always in time.

Step by step, from the first PLAY to a recording: [Performance: the guide](PERFORMANCE.md).

### Controls (left)
- **▶ / ■** starts and stops together, on the same first beat, the Drum Machine (if it has a pad and it is on) and the armed sequencers. **●** turns the performance on and off: off, the whole app works as without this page. In the app the two have their own sounds, mixer, drums, split and tempo: what you change with it off (the *rack*) doesn't touch the performance, and each is found as it was left, also after closing the app. The rack begins as the performance, and goes on taking its sounds, also of another one that you load, until you change a sound, a volume, the split or a drum pattern there: from then on it keeps its own. **COPY TO THE RACK**, on the PERFORMANCE page, gives it those of the performance again. Changing over stops the transport. **LOAD** of a performance turns it on, **SAVE** always saves the performance. In the plugin the sounds are the same for both.
- Under **< >**, how **▶ / ■** begin and end (saved with the performance):
  - **PLAY · FADE IN**, 0–5 s: sequences and drums rise from silence.
  - **STOP · MEASURE END**, 1–8: everything plays to the end of the current measure (**1**), or of so many measures counting the current one, then stops. **STOP · FADE OUT**, 0–5 s: sequences and drums go down to silence, then stop. One or the other; neither: at once.
  - While it is stopping the button blinks: pressed again, it stops at once. The parts played from the keyboard are not faded. All this is for the button, a control learned for it and the Launchkey; the PLAY and STOP of a DAW, of a MIDI clock and of the setlist act at once.
- **< >** select a pad. **SOLO** (**`O`**): only the part selected is heard, and selecting another moves it there; on **DRUMS**, the drums. The part you **play from the keyboard** (MIDI channel 1) is always on and heard, also if its pad was off, so you can play over the other; with that one selected, it is alone. The others go on playing, silent, and come back in time. The mixer's mute and solo don't change: a muted part stays silent. It is not saved, and goes off with another performance or with PERFORMANCE off. A recording has what you hear. **CHANGE** (*Next bar*, *Next beat*, *Every 2 / 4 bars*, *At once*), under the filter: when what you touch while playing takes effect. **BAR** and the four dots show where you are. **EDIT** assigns the pads. **⇧** (SHIFT) generates, see below.

### Upper row: parts
Touch = the part enters or leaves (and is selected). Each pad shows the part, the preset and its category.

| Colour | Meaning |
|---|---|
| Dark | Free pad |
| Sky | Assigned, off |
| Amber | Ready: on, starts with PLAY. Blinking: enters or leaves at the next change, with the beats left; touch the blinking pad of the lower row to call it off |
| Green | Playing |
| Red | The part selected (not in EDIT), dark when it is off. Its state is written on it |

- **A performance is loaded on its STAGE 1**, stopped: **PLAY** begins from there. Without a stage 1, and when the app starts, nothing is armed: the parts with sequences and the drums are off, and pads **9–16** arm them, before PLAY or while it runs. In a DAW project the pads are as they were saved.
- With PERFORMANCE on, loading another preset on a part that has sequences on its pads changes only the **sound**: the sequence in use stays. On the other parts a preset brings its own sequence, if it has one.
- A touch **only selects** the part: whatever plays goes on. To bring it in or out use its sequences, in the lower row.
- The part on **MIDI channel 1** (P01, unless MIDI IN says otherwise) is the one **played from the keyboard**: its pads 9–16 are **presets**, see below. Any part with nothing on the lower row is switched by its own pad: a touch selects it, another one is on / off.
- **SEQ** parts (SEQ armed) enter from step 1 and follow the general PLAY **whatever their TRIGGER is**; the preset is not changed. **LIVE** parts (the others): off = they ignore the keyboard; notes already held go on until released.

### Lower row: sequences of the selected part
- **One touch**: **LOOP** on, from the next change; it brings the part in if it was off. **One more touch**: **OFF**, the part leaves at the next change. A pad that blinks is called off.
- **Two quick touches**: **1×**, the sequence plays a single time, then all is as it was: the sequence before, or the part off.
- Light orange = in use. On the **DRUMS** pad the lower row has the patterns **A–H** (1× = one bar).
- A single time shorter than a bar, or not a whole number of bars, is followed by silence up to the next bar, so everything stays together.

### Stages
A **stage** keeps a combination: which of the pads 1–8 are on, and with which sequence or drum pattern. Eight of them, in the last row of the page, under the faders, as on the Launchkey.

- **STORE**, then a stage: writes it, over what was there. STORE again calls it off. While something waits for the change, what is coming is stored.
- **A touch** on a stage recalls it: all the parts change together, at the next change. What is already so goes on undisturbed. With the transport stopped it arms the pads for PLAY.
- Violet = stored, bright = the pads are like that now, blinking = from the next change. Blinking slowly between bright and violet = the last one recalled, with a pad, an encoder, a pan or a volume changed since: touch it to go back to it, or **STORE** and touch it to keep the changes.
- Right-click (or a long touch): MIDI Learn (STORE too), **Empty the stage** and its **Name** (*Intro*, *Drop*…), up to 24 characters: Enter keeps it, Esc calls it off. Writing the stage again with STORE leaves the name.
- A stage remembers the **places** of the sequences (pads 9–16), not the notes: if you put another sequence there, the stage plays that one.
- It keeps the **controllers** too: the three encoders, the pan and the volume of each pad, and the preset of the played part. They change with the sequences, at the next change; touch the active stage again to put them back after moving them. The master volume is not in it.
- Stages stored before this version have no controllers: store them again.
- Stages are saved with the performance: use SAVE to keep them.

### Takes: what you play, with its stage
A **take** is what you play on the keyboard on the played part (MIDI channel 1), recorded for a stage. It comes back with that stage, with your own timing: notes, bend, wheel, pedal, pressure, and the presets touched on pads 9–16.

1. Have a stage on: touch one, or STORE it.
2. **● TAKE**, beside STORE, or **`C`**: it blinks, and waits for you: with the transport playing, recording begins with the **first note** you play, from the beginning of its bar, so the take stays in time. Empty bars before it are not recorded, and the old take is heard until then. In a stage you go to, the same. Red = it records; pressed while it blinks, it is called off.
3. Play. Go to other stages if you like: each gets its own take, in a single pass. A stage recorded in this pass is not written again when you come back to it: you hear it.
4. **● TAKE** again: it ends with the bar. **STOP** ends it at once.

- A take is as long as the bars it was recorded on, up to 64, and plays in **loop**. A new recording takes the place of the old one; a stage where you played nothing keeps the one it had.
- A **●** on the stage: it has a take (**○** = it is off). Right-click on the stage: take **ON / OFF**, **LOOP / ONCE**, **Quantize** (it changes only how it plays, not what was recorded), **Undo take**, **Delete take**.
- **On the pad 9–16 that is on** (the preset you are playing), with the part selected: **one touch** puts the **take OFF**, always, and you play alone: the pad is **orange**, still. **Two quick touches**: the take plays **once**, the pad **blinks orange**. **Three**: in **loop**, it **blinks white**. So you can take turns with it: two touches and it answers once, then it is up to you again. From the next change, as the sequences; with the transport stopped, at once. With the take off already, one touch switches the part off or on, as without takes. Another preset pad only changes the sound. A part without presets has all this on its own pad (1–8). The same from the pads of a MIDI keyboard. **SAVE** keeps the choice.
- The pad of the part shows where the take is, with a bar that advances as for the sequences, and *TAKE 2/4*: the second bar of four. *1× 2/4*: it is playing once; *TAKE OUT 3*: it goes off in three beats. While it records, *● REC* with the bar.
- Play over it as you like: the take goes on, and a note that you both hold ends when the last one lets it go.
- The encoders and volumes you move are not in the take: they are in the stage.
- Fade in and fade out hold for the take, and for what you play on that part with it.
- Takes are saved with the performance: **SAVE**. Version 1.1.1 and earlier open the file without them, and lose them if they save it.
- MIDI Learn: right-click on **● TAKE**.

### Piano roll of a take
Right-click on a stage, **Piano roll…**; or **EDIT**, the pad of the played part, **TAKES · PIANO ROLL**. On a stage without a take it begins empty. The stage plays each change at once, also while it goes: the red line says where it is.

- **Click** on an empty place: a note. **Drag** a note: it moves; its **right end**: longer or shorter. **Drag on an empty place**: selects; with **Shift** a click adds to the selection. The bars at the bottom are the **velocity**: drag on them.
- **`Del`**, **`Ctrl+A`**, **`Ctrl+Z`** / **`Ctrl+Y`**, **arrows** (Shift + ▲ ▼: an octave), **`Space`** PLAY / STOP. Wheel: up and down; with Shift, or with the bar under the notes, sideways; with Ctrl, zoom.
- **FOLLOW**: while it plays the page turns with the red line. If you scroll elsewhere it stays there, until the line comes back in sight; off, it never moves by itself.
- **GRID**: where notes go when moved; *OFF* leaves them free. **QUANTIZE** puts on it the beginnings of the selected notes, or of all; each keeps its length. This changes the take; *Quantize* in the menu of the stage changes only how it plays.
- **BARS**: 1–64. Fewer: the notes after the end go away.
- Above the notes: the pedal (violet), the presets (*P9*…), bend and wheels (dots). **CLEAR CONTROLLERS** takes them away, not the presets.
- **EXPORT MIDI** writes a `.mid` as you hear it, with bend, wheel, pedal and pressure; the presets are not in it. **IMPORT MIDI** puts the notes of a file in place of these: of its track with the most notes, up to 64 bars.
- **Undo take**, in the menu of the stage, goes back to before the piano roll was opened.

### Presets of the played part
On the part played from the keyboard (MIDI channel 1) the pads **9–16** change its sound. In EDIT, touch a free one and choose a preset of the active bank (list with names and categories, *Find by name* and a menu to see one category), or the sound the part has now, with your changes.

To change the preset of a pad:

1. Touch the pad, then **EDIT** (or touch it in EDIT). It has a white border, and its sound is in the display below.
2. **▲ ▼** of the display (`Q` / `W`) put the preset before or after on the pad, and you hear it at once. A click on the **name**, or on the pad again, opens the list.
3. **`Ctrl+Z`**, or **UNDO**, takes back one change at a time, with the sound the part had: up to 50, until another performance is loaded or PERFORMANCE is switched on or off.

Changes made with the knobs go on the pad when you **save the preset**, or **STORE** a stage with that pad on; until then the pad **blinks slowly**, and touching it again after another one brings back the sound it had. The pad has one sound for all the stages: they all find it changed. To keep both, put the changed one on another pad: in EDIT open the list of a free one and choose *The sound of the part as it is now*.

- A touch puts the preset on **at once**, without waiting for the bar; the active one, touched again, switches the part off or on.
- **SEQ** is armed only if the preset was saved armed, and then it plays the preset's own sequence. With any other preset SEQ goes off, and only the sound changes: the part keeps the sequence it has.
- The preset is copied in the performance: changing it in the bank, or another bank, doesn't touch it. Samples stay where they are.
- If the part already has sequences on its pads, those stay: free them to use presets.

### SHIFT: generate
- Tap **⇧** (it stays on until tapped again), or hold it with a finger, and touch a pad **9–16**: a new sequence is written on it, with the sequencer's GENERATE; on **DRUMS**, a new pattern, with the Drum Machine's GENERATE. **Shift + click** on a pad does the same.
- Meanwhile the bar at the bottom has the settings: **STYLE**, **ROOT** (the note it is built on, with its octave: `C2` for a bass, `C4` for an arpeggio) and scale, **CHORDS** (*OFF*, *CHORDS*, or *ALT*: a chord and a single note in turn), **NOTES** (how many) and **STEPS** for a part; **STYLE** and SIMPLE / COMPLEX for the drums. **UNDO** brings back what the last GENERATE replaced.
- On a pad that is playing in loop, the new sequence takes over at the next change; a drum pattern at once. On the others it is only written: touch the pad, without SHIFT, to play it. It stays on the pad, and is saved with the performance; to have it in the Sequence Library too, open it in the Step Sequencer (`S`) and **STORE**.
- **SHIFT + pad 1–8** only selects, also a part without sequences. With MIDI Learn, SHIFT is on while its note or button is held.

### Encoders and faders (under the pads, not in EDIT)
- Under each upper pad, with the name of its part: three encoders, the **volume** of its part, with its level beside the fader, and next to it a small **PAN**. Under the PAN of the drums, **FILL** (`F`, MIDI Learn with a right-click; the same control as on the DRUMS page): it plays a fill on the next bar, or at once with *NOW* on the DRUMS page; it blinks while it waits, and pressed again it is called off; while the fill plays it blinks **amber**. Encoders: **CUTOFF**, **RESONANCE** and, for a part with a sequence and for the drums, **DENSITY**; the parts played live have **REVERB** there. DENSITY thins that part's sequence only (on top of the general SEQ DENSITY); on the drums each track loses its weakest hits first, the pattern is not changed.
- **Right-click** an encoder to choose what it moves: filter, amp envelope, oscillators, sends, inserts, compressor, gain, pan, density. Under *Modulation Matrix* there are the **MIDI A–P** controls that the sound of the part uses, with what they do (`MIDI K · REVERB`): the encoder moves them on this part only. When a preset has reverb, delay or an insert under a MIDI control, *(under MIDI K)* is written beside it: with that control at zero the send alone is not heard, so choose the control. **GAIN** is the AMP of the preset (−24…+12 dB): for a part that stays low with its volume at the top, such as the played one. The choice is kept with the pad.
- Drag up or down (**Shift** = fine), wheel or arrow keys. Double-click a fader: 100 %; the PAN: centre. Several fingers move several controls.
- On the **DRUMS** pad they act on the part the drums play (10). Moving cutoff or resonance switches the filter on if it was off, as in the drum kit.
- On the left: the filter of the selected part, the **MASTER** volume and its meter.
- These controls change the part's sound as on its own pages: the preset is marked as modified, and nothing is saved in the bank until you do it.

### EDIT
- Touch an upper pad to assign it a part, or to select it; below appears the display of the MAIN PANEL for that part. **CHANGE PART**, **FREE THE PAD**.
- On **DRUMS**, touch a lower pad to see its pattern below: a click on a step switches it, **OPEN IN DRUMS** goes to the full page. Which pattern plays doesn't change. **LIBRARY…** puts there a pattern of the [Pattern Library](DRUM_MACHINE.md#pattern-library).
- **AUTOFILL** of the pattern, beside its name: a fill by itself on the last bar of every 1–32, counted from when the pattern comes in; *Off*; or *As in DRUMS*, the AUTOFILL of that page. Each of the pads 9–16 has its own, saved with the performance, and shows it (*FILL 4*). The fill is a new one each time, or the fill pattern, as **NEW** on the DRUMS page says.
- On a part, touch a lower pad to give it a sequence: its own as it is now, or one of the **Sequence Library**: yours, those of the factory and those on the pads of any **saved performance**, from a list with names, a small drawing of the notes, steps, rate and date (a click shows it larger, a double click chooses it). **▶** lets you hear it with the sound of the part, in loop at the current tempo, until you stop it, choose another or close the list; not while the part's own sequence is playing. The menus beside *Find by name* show only one category, or only yours, the factory's or those of one performance; under the name are the performance and the sound the sequence was made for. The sequence is copied: changing or deleting that performance doesn't touch it. The part's own sequence is put on pad 9 when the part is assigned.

- **`S`**, or **SEQUENCER (S)**, opens the **Step Sequencer** on the sequence of the lower pad touched last, or of the one in use; also from the list, before choosing. On a free pad it begins empty. `S` again comes back, and what you changed is kept on that pad. The part has that sequence meanwhile: if it is playing, you hear it at once. On **DRUMS** it opens the DRUMS page on the pattern.

### MIDI Learn
Right-click (or a long touch) on a pad, a button, an encoder or a fader opens a menu: **MIDI Learn**, then play a note or move a controller (encoders and faders: a controller only, and they follow its value); **Remove MIDI**. *MIDI* on a pad says that it has a control. Two quick notes are two touches.

### Launchkey MK4
With a drawing of the controls: [Performance with a Launchkey MK4](LAUNCHKEY.md).

In the app (not in the plugin) the 16 pads of a Novation Launchkey MK4 are those of this page while **PERFORMANCE** is on (●), without any MIDI Learn: the upper row for the parts, the lower one for the sequences of the selected part, or the drum patterns. Same gestures: two quick touches of a lower pad play it a single time.

- **Upper row**: blue = off, yellow = ready, green = on. The selected part is red, dark if it is off.
- **Lower row**: dark blue = a sequence not in use, orange = in loop, white = a single time.
- A pad that waits for the change blinks. A free pad is unlit.
- **Play** starts and stops the general transport, **Stop** stops it, **Track ◂ ▸** select the pad before or after.
- **Record** is the **REC** of the page: once to begin, once more to end, with **WITH PLAY** as it is set there. Bright = recording, blinking = waits for PLAY.
- **▲ ▼** beside the encoders: the preset before or after, on the selected part, also while it plays: its sequences stay. Within the category, if one is chosen on the MAIN page. The display shows its name.
- **▲ ▼** beside the pads: the performance before or after, in the order of the list (demos included). The display shows its name while you go through them, and it is loaded when you stop for a moment. Only with the transport stopped: while it plays they do nothing. What you have not saved is lost, without a second question.
- **Buttons under the faders**: stages 1–8, and the ninth is STORE (it blinks red until you choose the stage). Dark violet = stored, bright = the pads are like that, slowly blinking between the two = the last one recalled, changed since.
- **Faders** (49 and 61): volumes of pads 1–8, the ninth is the master. A fader moves the volume only after reaching it, so the sound never jumps.
- **Encoders**, no MIDI Learn: in *Plugin* mode they are the selected part, first its three encoders of the page, then the most useful of cutoff, resonance, reverb, delay, release, attack, drive, morph and pan. In *Mixer* they are the pan of pads 1–8, in *Sends* their reverb. Change part and they are already where the sound is. In the *Custom* modes they send their CCs as always.
- **Display**: the performance, the selected part and its sequence or pattern; while an encoder or a fader moves, its name and value.
- Keys and wheels work as always, with the controls already learned. With *Shift* + a pad the keyboard goes to its other pad modes, and back with *DAW*.
- When the app closes the keyboard has its own pads again.

In **MIDI > MIDI SETTINGS** you choose when the app uses them: **OFF**, **PERFORMANCE** (while it is on) or **ALWAYS**: with PERFORMANCE off they then play the rack, as [explained here](LAUNCHKEY.md#playing-the-rack-without-performance). It shows whether the keyboard is **IN USE**. OFF leaves the pads to another program, such as a DAW open at the same time; **USED BY ANOTHER PROGRAM** means that it got there first.

**With the plugin, in Ableton Live**: in *DAW* mode the pads launch Live's clips and the plugin doesn't receive them. Use a *Custom* mode and MIDI Learn:

1. In **Novation Components** make a Custom mode whose 16 pads send a different **CC** each, momentary, and send it to the keyboard. CCs are better than notes, which could also play the part on the keyboard.
2. On the Launchkey, *Shift* + the pad of that Custom mode.
3. In Live, arm the plugin's track or set its Monitor to **In**, with the Launchkey's *MIDI* port as input, not the *DAW* one.
4. On the PERFORMANCE page, right-click a pad, **MIDI Learn**, press the pad of the Launchkey; the same for the others.

*Shift* + *DAW* goes back to the clips. The colours and the display don't show the state of the parts: that is only in the app.

### Other keyboards
In the app, a **keyboard profile** in **MIDI > MIDI SETTINGS** gives the pads, faders, encoders and buttons of another keyboard to this page and to the rack. There are some ready for Arturia KeyLab, M-Audio Oxygen and Keystation, Nektar Impact LX+ and Mackie Control, not tried yet on the real ones, and you can teach your own: [Other MIDI keyboards](KEYBOARDS.md).

### REC
Only in the app. **● REC** records what you hear in a WAV file (24 bit, stereo, at the sample rate of the audio device); touch it again to end. The button shows the time. With **WITH PLAY** on, REC waits (*WAITS*) and the recording begins exactly with PLAY, from the page or from a controller; STOP doesn't end it, so the tails are not cut.

- The name of the file has what is known of the performance: name, category, tempo, key and scale (*Neon Parade - EDM - 126 BPM - F minor.wav*). The tempo is the one when REC is touched. A recording never replaces another: the next ones are *(2)*, *(3)*…
- **FOLDER…** shows where the files go, opens the folder and lets you choose another. At the beginning it is **SY.CORE Z-16** in your music folder.
- With several outputs, all of them are in the file together, after faders and master.
- The recording ends by itself if the sample rate of the device changes, or a DAW takes the audio through the Universal Bridge; the file is saved. While the bridge is in use, record in the DAW.
- **For a master**, in *FOLDER…*: the file is 32 bit float and has the sound as it is before the limiter of the outputs, so no peak is cut however loud you play. It may go over 0 dB: it is made for **MASTER…** or for a DAW, not to be listened to as it is. Off, REC writes what you hear.
- Over 4 hours (at 48 kHz; 3 for a master) it goes on in a second file.

### MASTER
Step by step, with recipes: [Master: the guide](MASTER.md).

Only in the app. Makes a finished file of a recording. **MASTER** in the top bar, or **MASTER…** on the PERFORMANCE page, opens it on the last one, and **CLOSE** goes back; with **CHOOSE…** you take any WAV, FLAC or MP3. **MAKE THE MASTER** makes it, to be measured and listened to; **SAVE MASTER** writes the file, beside the recording and with what it is **FOR** in its name (*Neon Parade - Master CD.wav*). Until then it is only temporary: choosing another file, making another master or closing the app throws it away. The original is not touched, and no file is written over.

- **LOUDNESS** is the one of the whole piece (LUFS, EBU R 128), **TRUE PEAK** the highest point of the wave, also between the samples, **RANGE** the distance between quiet and loud parts. You see them before and after.
- **FOR** sets everything: **Streaming** (-14 LUFS), **Club** (-8), **CD** (-11, 16 bit, 44.1 kHz), all with the peaks under -1 dBTP. Change any value and it becomes *Custom*.
- The line below says how much the limiter will have to do, and afterwards how much it did. Up to about 6 dB is normal; more is heard, and a lower loudness is the better choice: a piece with strong peaks may not be made for -8.
- **▶** plays it through the output of the app, and **A · ORIGINAL** / **B · MASTER** changes which one you hear without losing the point. **SAME LOUDNESS** (on) lowers the louder one: otherwise it would always seem the better. It is not taken by REC; stop the performance, or you hear that too.
- **SPECTRUM**: how much there is of each frequency, original and master one over the other at the same loudness, and under them the difference. Where that line is flat at 0 only the level has changed. Point at it to read the values; *Table* has them by octaves. With **LIVE** on, while it plays you see the spectrum of the moment, original and master together, also the one you don't hear; those of the whole piece stay behind, faint.
- **EQUALIZER**: six bands, the blue line under the spectrum. Drag a point (frequency and gain), turn the wheel on it (**Q**, how narrow), double click to put it back to 0; or write the numbers. **AUTO** proposes a light correction towards the balance of most finished music: at most 3 dB, a place to begin and not a judgement. Each recording begins flat.
- **COMPRESSOR**: brings loud and quiet moments of **LOW** (under 120 Hz), **MID** and **HIGH** (over 2.5 kHz) nearer to each other, each on its own. It makes the sound denser and steadier; it is not the way to more loudness.
- While you move them **B** is **PREVIEW**: the sound with equalizer and compressor, not with the limiter. After **MAKE THE MASTER** it is the file; change something and it is the preview again.
- **LIMITER**: **Clean** for most music; **Loud** (the one of *Club*) lowers only the peaks and not what is round them, so a high loudness costs less, but a strong bass is a little distorted.
- You can go on playing in the meantime; **STOP** leaves no file.

### Move the parts, copy a sound
In **EDIT** (`D`), with a pad chosen:

- **◀ MOVE** / **MOVE ▶**: the pad changes places with the one beside it, and the parts with them: sound, mixer, sequences, stages and takes. The part takes the **number of its new place, and so its MIDI channel**: on pad 1 (channel 1) there is always the one you play from the keyboard. Only with the transport stopped; the same button the other way takes it back. The DRUMS change pad and stay on part 10.
- **SOUND TO PART…**: puts the sound, as it is now with your changes and its MIDI A–P, on another part too. The sequence, the volume and the rest of that part stay. It can't be undone: the list says what each part has now. Outside the performance it is **⧉** beside the name of the preset, on the MAIN page.

### NEW…
Begins a performance from nothing. It takes the place of the one that is on, so it asks for a second click; the new one has no name until you save it.

- **EMPTY**: no pads and no stages, a plain sound (*Init*) on every part, 120 BPM, no patterns in the Drum Machine, which keeps the Z16 Synth Kit on part 10. **EDIT** opens, ready to give a part to each pad. The rack is not emptied. The number of the preset is **---**: *Init* is not in the bank, and ▲ ▼ begin from its first preset.
- **A template**: *Berlin School*, *Ambient*, *Drum & Bass*, *EDM* or *Techno*, in the **KEY** and **SCALE** you choose. Sounds, volumes, encoders, tempo and eight drum patterns are of the style; on pad 9 of each part there is a sequence made now by GENERATE, different each time. Press **PLAY** and everything is in. The other pads are free: **⇧** and a touch fill them.

The templates, as the demos, have the parts in this order, and the number of the pad is that of the part:

| Pad | 1 | 2 | 3 | 4 | 5 | 6, 7 | 8 |
|---|---|---|---|---|---|---|---|
| | Solo, played by you (MIDI channel 1) | Bass | Chords | Arpeggio / sequence | Arpeggio / sequence | Free | Drums |

### SAVE / LOAD…
The list has the **category**, the **tempo**, the **key** and scale and a **description** of each performance, with *Find* and a menu for the category. You write them when you save (the tempo is the current one), and they are all optional.

**SAVE SOUNDS IN THE BANK** adds to the active bank, as presets, the sounds of the parts on the pads as they are now and the presets of the played part. A name that the bank has already is left as it is; the drum kit and the sequences are not included.

Saves the performance with a name, and loads it back: the 16 parts with their sounds and mix, the pads with their sequences, Drum Machine, keyboard split, buses and tempo. **LOAD** replaces everything there is, and asks for a second click. The files are in `performances/` in the data folder, shared with the plugin. The samples stay where they are.

**Berlin Night Train** is the demo, on when the app starts for the first time and in the list for everybody else (in the plugin too, to be loaded): press **PLAY**, then select a part (pad **2** bass, **3** strings, **4** arpeggio, **8** drums) and touch a pad **9–16** to bring it in. Six sequences each and eight drum patterns, all in C minor over the same bass note: any of them goes with any other. Pad **1** is the part to play on the keyboard (MIDI channel 1), with two sounds on pads **9–10**. Six **stages** are ready too. It is made of oscillators and of the Z16 Synth Kit only. If you delete it, it doesn't come back.

**Still Water Hours** is a second demo, slow and suspended (56 BPM, D): clouds of chords, a drone, a distant piano, glass bells and hardly any drums. The loops have different lengths, so they never line up the same way twice. The quickest way in is a **stage**: press **PLAY** and then STAGE 1, and go on to 8 taking your time. The part to play is on pad 1, with six sounds on pads 9–16.

The others are made the same way: the part to play, bass, chords, a line and an extra on pads 1–5, the drums on pad 8; eight **stages** that go from the first bars to the full arrangement and out again.

| Performance | Style | |
|---|---|---|
| **Cloud Harbour** | Ambient | 72 BPM, E♭ major |
| **Concrete Rain** | Drum & Bass | 174 BPM, F minor, changes every 2 bars |
| **Rust Cathedral** | Industrial | 118 BPM, E phrygian |
| **Skyline Lift** | EDM | 128 BPM, A minor |
| **Soft Circuits** | Electronic | 112 BPM, C♯ minor |
| **Radio Telescope** | Berlin School | 100 BPM, D minor |
| **Autumn Motorway** | Berlin School | 124 BPM, A minor |
| **Crystal Observatory** | Berlin School | 92 BPM, F♯ dorian, all in triplets |
| **Phase Garden** | Berlin School | 116 BPM, E minor, loops of 5, 7, 9 and 11 steps |
| **Glass Elevator** | Drum & Bass | 172 BPM, A minor, liquid |
| **Iron Swarm** | Drum & Bass | 176 BPM, E minor, hard |
| **Jungle Paper** | Drum & Bass | 120 BPM, G minor, chopped breaks |
| **Midnight Ferry** | Drum & Bass | 170 BPM, C minor, half-time |
| **Neon Parade** | EDM | 126 BPM, F minor |
| **Afterglow Avenue** | EDM | 122 BPM, D minor |
| **Snow on Antennas** | Ambient | 60 BPM, E major |
| **Deep Greenhouse** | Ambient | 66 BPM, G dorian |
| **Tunnel Nine** | Techno | 133 BPM, F minor |
| **Broken Barometer** | Experimental | 92 BPM, C hungarian minor |
| **Gasoline Sunset** | Rock | 132 BPM, E minor, with the acoustic kit |
| **Postcard Summer** | Pop | 104 BPM, C major, with the acoustic kit |
| **Corner Pocket** | Funk | 106 BPM, D dorian, with the acoustic kit |
| **Sunday Dub** | Reggae | 76 BPM, A minor, with the acoustic kit |
| **Night Running** | Berlin School | 100 BPM, A minor, played live: four stages, seven sounds for the part to play |

In the rock, pop, funk, reggae and techno ones, the pads with the same number go round the same chords.

The performance in use is also kept with the session, in the Multi-Setups and in the DAW project. In the plugin the DAW's PLAY starts it too, and bars are counted from where it starts: begin on a bar.

---

## 13d. Setlist

Only in the app. The **SETLIST** page plays the **tracks** of a concert one after the other (MP3, WAV, FLAC), and with each one puts on the **performance** to play over it.

- **+ TRACKS…** adds files, **+ PERFORMANCE** an entry without a track. Drag ⠿ to move an entry; its number plays it now.
- **CROSSFADE**: how many seconds a track goes into the next, up to 30; 0 = one right after the other. **FADE IN** of a track is only for the passage into it (empty = the one of the setlist). It is never more than half of either track. ⏭ uses it too.
- **PERFORMANCE**: put on just before the track begins, without interrupting the one that is ending; the sounds of the performance before go silent for a moment. **STAGE** is recalled at once: with it the pads are armed. If the performance is already on, it is not loaded again.
- **PLAY AFTER**: ticked, the performance starts with the track, so many seconds after its beginning (to put the first beat in its place), and stops with it. Not ticked, PLAY is yours. The performance keeps its tempo: it doesn't follow the one of the track.
- **AT THE END**: *NEXT* goes on, *STOP* waits for you, with the next one ready.
- **⏮** goes back to the beginning, or to the track before in the first three seconds. **❚❚** pauses the track, not the performance.
- **SAVE** keeps the setlist with a name (`setlists/` in the data folder). The one on the page is kept anyway. The audio files stay where they are.
- The tracks go to outputs 1–2, with their own volume, after the master. **REC** records them too: *FOLDER…* has a switch to leave them out.
- While a DAW has the audio through the Universal Bridge, the setlist doesn't play.

What you have not saved of a performance is lost when the setlist puts on another one.

---

## 14. MIDI Settings, MIDI Learn & Default CC Chart

Open **MIDI** to connect hardware MIDI keyboards, sequencers, or virtual MIDI ports (such as loopMIDI or IAC Driver). The page has three tabs (the last one used is remembered):

- **MIDI SETTINGS** — input devices, [keyboard profiles](KEYBOARDS.md), clock, 16-channel activity and the Live MIDI Monitor.
- **MIDI CC** — CC mapping and MIDI Learn of `MIDI A–P`, **SEQ ARM** and **DRUM PLAY**.
- **KEYBOARD SPLIT** — see [Keyboard Split](#keyboard-split).

Controls:

- **MIDI Inputs**: the list of the connected devices; any number can be used together. For each:
  - **PLAY + CONTROL** — notes, wheels, pedals, Program Change, and all the learned controls.
  - **CONTROL ONLY** — only learned controls and the `MIDI A–P` macros: a pad or key that isn't learned plays nothing.
  - **OFF**.
  - The choice is saved. A device unplugged and plugged back in works again by itself within a couple of seconds; **REFRESH PORTS** tries again those **USED BY ANOTHER PROGRAM**. Two devices of the same model are told apart as `#2` by their order.
- **MIDI CLOCK FROM**: the one input whose MIDI Clock is followed, or none. **Follow its START / STOP too**: on, that device also starts and stops the drums and the sequencers in TRIGGER TRANSPORT, with PERFORMANCE on or off. Off, only its tempo is followed: for an external sequencer that plays the sounds of Z-16 and shouldn't start what Z-16 has of its own.
- **MIDI Learn and devices**: controls learned on the PERFORMANCE page, on the DRUMS page and SEQ ARM remember their device, so the same CC of two controllers can do two things. Controls learned in earlier versions answer to any input until learned again. The `MIDI A–P` macros, SEQ DENSITY, the split LATCH and the sequencers' triggers go by CC or note on any input. In the plugin the DAW joins all the devices: tell them apart by MIDI channel.
- **16-Channel Multitimbral Receive**: By default MIDI channels 1–16 drive `CH 01` – `CH 16`. Use the **IN** column of the [Mixer](#5-16-channel-part-mixer) to move a part to another MIDI channel or to [layer](#layers-several-parts-on-one-midi-in) several parts on one.
- **Live MIDI Monitor**: Off at every launch (**MONITOR: ON / OFF**, cyan **MON** LED in the top bar while on). Shows every incoming message; **NOTES** filter and **PAUSE**. Keep it off while playing: when off, the MIDI thread formats and queues nothing.
- **INTERNAL / CLOCK BPM**: internal tempo, followed automatically from incoming MIDI clock. **MIDI PANIC** silences everything.
- **MIDI Learn (`MIDI A` – `MIDI P`)**:
  1. Click **LEARN** on any macro slot (`MIDI A` – `MIDI P`), or use **MIDI LEARN** in the top bar and click a knob.
  2. Move any physical knob, fader, or encoder on your MIDI controller.
  3. SY.CORE Z-16 binds that CC number to the macro and saves it with your Multi-Setup.
- **Per-channel macro values**: the CC ↔ macro binding is global, but the value moves only the parts listening to the MIDI channel the CC arrives on. A CC on MIDI channel 1 mapped to `MIDI K` changes `MIDI K` on the parts receiving channel 1 only; the other parts keep their own `MIDI K`. The on-screen `MIDI A–P` knobs and loading a Multi-Setup set the value on every part.
- **SEQ ARM** and **DRUM PLAY** (below the macros): type a CC number or press **LEARN** and move a controller; **×** removes it. Each press (value ≥ 64) switches the state.
  - **SEQ ARM** arms / disarms the SEQ button of the parts listening to the MIDI channel the CC arrives on (if any of them is armed, all go off). With TRIGGER **MANUAL** arming also starts the sequence, as the SEQ button does.
  - **DRUM PLAY** starts / stops the Drum Machine; it is the same assignment as the right-click MIDI Learn on the DRUMS page (which also accepts a note).
  - Both are global and saved (`drum_learn.json`). A CC assigned here no longer drives a macro or its standard function.
- **EXPORT CC .JSON**: Saves all MIDI CC assignments and their routings as a JSON file.

### Keyboard Split

The **KEYBOARD SPLIT** tab (MIDI page) divides one keyboard into up to **3 note ranges**, each playing its own parts:

- **SPLIT: ON / OFF** switches it. **KEYBOARD MIDI CH** is the keyboard's MIDI channel: its notes play by range instead of going to the parts' MIDI IN; its bend, wheel, aftertouch, sustain and CCs reach every split's parts. Other MIDI channels work as usual.
- Each **SPLIT 1–3** has an on / off box, the **lowest** and **highest** note of its range, and the **parts** it plays (click 1–16, more than one = a layer). Ranges may overlap: a note in two ranges plays both. The bar above shows the ranges over the 128 notes.
- **LATCH** per split: notes stay on after the key is released. **FIFO** = a new note releases the oldest, **BLOCK** = new notes are ignored while **HOLD** (1–5) notes are latched. LATCH OFF releases the latched notes. **LEARN** + move a controller (button, pedal) assigns a CC that switches the split's LATCH on each press (value ≥ 64); **✕** forgets it. The part's own LATCH (Mixer) still applies on top.
- The split is saved automatically (`keyboard_split.json` in the data folder) and restored at the next launch. **EXPORT** / **IMPORT** save and load it as a `.json` file.

### Standard MIDI Implementation Chart

| MIDI Message | Function |
|---|---|
| **Note On / Note Off** | Voice trigger & release on every part listening to that MIDI channel (velocity sensitive). Can drive the sequencer (TRIGGER KEY, KEY FOLLOW) or a learned sequencer trigger |
| **Pitch Bend** | Part pitch bend (`±2` semitones default) |
| **CC #1 (Mod Wheel)** | `ModWheel` source in Modulation Matrix & Preset FX sends |
| **Channel Pressure** | `Aftertouch` source in Modulation Matrix |
| **CC #0 / CC #32** | Bank Select MSB / LSB for the next Program Change |
| **CC #5 (Portamento Time)** | SLIDE time of the parts on that MIDI channel (`0` = off … `127` = 5 s), overriding the preset's SLIDE |
| **CC #7 (Volume)** | Set the volume on that MIDI channel (`0` = off … `127` = max) |
| **CC #65 (Portamento On/Off)** | `0–63` turns SLIDE off, `64–127` back on |
| **CC #64 (Sustain Pedal)** | Hold / damper pedal per part |
| **CC #120 / CC #123** | All Sound Off / All Notes Off per part |
| **Any CC mapped to `MIDI A–P`** | Macro value (default CC #20–#35) on the parts listening to that MIDI channel |
| **CC assigned to SEQ DENSITY** | Live sequencer density (`0–127` → `0–100%`) |
| **CC assigned to SEQ ARM** | Arms / disarms the SEQ of the parts listening to that MIDI channel (on each press, `≥ 64`) |
| **CC assigned to DRUM PLAY** | Drum Machine PLAY / STOP (on each press, `≥ 64`) |
| **Program Change (0–127)** | Loads a preset (with Bank Select) on every part listening to that MIDI channel whose **PC** box is ticked in the Mixer |
| **MIDI Clock (`0xF8`)** | External BPM for tempo-synced LFOs; locks the sequencers when SEQ CLOCK = AUTO |
| **Start / Continue / Stop** | Start (from step 1) / resume / stop the enabled sequencers in TRIGGER TRANSPORT |

### Default `MIDI A` – `MIDI P` Macro CC Assignments

| Macro | Default CC | Macro | Default CC |
|---|---|---|---|
| **MIDI A** | CC #20 | **MIDI I** | CC #28 |
| **MIDI B** | CC #21 | **MIDI J** | CC #29 |
| **MIDI C** | CC #22 | **MIDI K** | CC #30 |
| **MIDI D** | CC #23 | **MIDI L** | CC #31 |
| **MIDI E** | CC #24 | **MIDI M** | CC #32 |
| **MIDI F** | CC #25 | **MIDI N** | CC #33 |
| **MIDI G** | CC #26 | **MIDI O** | CC #34 |
| **MIDI H** | CC #27 | **MIDI P** | CC #35 |

---

## 15. Audio Settings & Multi-Channel Hardware I/O

Open **AUDIO** to configure your studio audio interface:

- **Audio Driver / Host**: Select between available native hosts (e.g., `WASAPI`, `ASIO` if compiled with `--features asio`, `CoreAudio`, `ALSA`, or `JACK`).
- **Output Device**: Choose any connected stereo or multi-channel audio interface. SY.CORE Z-16 automatically detects the interface's available hardware output channels.
- **Sample Rate**: Choose `44100 Hz`, `48000 Hz` (recommended), `88200 Hz`, or `96000 Hz`.
- **Buffer Size**: Choose `64`, `128`, `256` (balanced default), `512`, or `1024` samples. Lower buffers reduce playing latency; higher buffers provide extra CPU headroom for heavy 128-voice multitimbral sessions.
- **Apply Audio Configuration**: Hot-restarts the real-time audio stream cleanly without losing your loaded presets or Multi-Setup. Driver, device, sample rate and buffer are saved and restored at startup.
- **CPU & Multi-Core DSP Engine**: **Audio DSP Worker Threads** (Auto recommended), **App CPU Core Limit**, and **Idle Channel & FX Auto-Sleep** (silent parts and FX stop using CPU). Click **APPLY CPU & THREADING**; the meters show DSP load, active voices and awake channels.

---

## 16. Factory Bank Reference & Data Storage

### Built-In Factory Presets (`00_Factory_Bank`)

| # | Preset Name | Category | Highlights |
|---|---|---|---|
| **01** | **Morph Acid Lead** | Lead | Resonant `LP24` → `PHASER 6S` morph, velocity-driven bite, overdrive & tape delay |
| **02** | **Formant Choir Pad** | Pad | Vocal `FORMNT AH` → `FORMNT EE` morphing choir, lush ensemble chorus & hall reverb |
| **03** | **Analog Sub Bass** | Bass | Tight low-end `LP24` foundation with sub oscillator and punchy filter envelope |
| **04** | **Metallic FM Keys** | Keys | Bell-like FM harmonics through `METL COMB` filter morph and stereo ping-pong delay |

### Factory Pack (`Z-16 Factory 2026`)

49 presets of pure synthesis, without samples. At the first start it is installed as a bank and selected. You can edit or delete it: it is not installed again. To get it back, import `Z-16_Factory_2026.z16` with **SOUND PACK (.Z16)** in the *BANKS* tab (release page, or the *Factory Sounds* folder of the Windows installation).

### Persistent User Data Directory

SY.CORE Z-16 stores user banks, individual presets, Multi-Setups, and custom categories in its local application data folder:

```text
<AppData>/SY.CORE Z-16/
├── banks/
│   ├── 00_Factory_Bank.x3bank.json     # Built-in Factory Bank (editable/extendable)
│   └── <Custom_Bank>.x3bank.json       # User & imported .E4B banks (with embedded sample refs)
├── presets/
│   └── *.json                          # Individual channel preset JSON files
├── multis/
│   └── *.json                          # 16-channel Multi-Setup snapshots
├── categories.json                     # Persistent custom & default preset categories
├── templates.json                      # PRESET FX and Modulation Matrix templates
├── favorites.json                      # Favorite presets (star in the Bank & Preset Manager)
├── last_bank.json                      # Last active bank, restored at startup
├── last_session.x3multi.json           # The 16 parts, saved every 5 s when changed and on exit
├── seq_session.json                    # Your sequences (generated, stored, imported)
├── device_config.json                  # MIDI inputs, audio device, SEQ CLOCK / DENSITY settings
└── audio_config.json                   # Audio CPU / threading settings
```

The last session (banks, the 16 parts with their mix, MIDI IN, LATCH and sequences) is restored at every launch.

---

## 17. Troubleshooting & Performance Tips

- **No sound on a specific channel (`CH 02`–`CH 16`)**:
  - Check **MIXER** to confirm the part is not muted (`M`) and no other part is soloed (`S`).
  - Check the part's **IN** column: it may listen to another MIDI channel.
  - If its sequencer uses TRIGGER **KEY** and SEQ is enabled, the part's notes start the sequence instead of sounding directly.
  - Check **OUTPUT BUS**: if the channel is routed to `OUT 3/4`–`15/16` on a 2-channel stereo interface, enable **Force Stereo Downmix (OUT 1/2)** or route the channel to `OUT 1/2`.
- **Audio crackles or dropouts**:
  - Increase **Buffer Size** in **AUDIO** (e.g., from `128` to `256` or `512` samples) and ensure your audio driver is set to `48000 Hz`.
  - Click **STATUS** in the top bar (MIDI PANIC) if long-release ambient pads accumulate near 128 simultaneous voices.
  - Keep the **Live MIDI Monitor** off while playing.
- **MIDI controller knobs not moving `MIDI A–P`**:
  - Verify your controller is selected and active in **MIDI**.
  - Use **MIDI Learn** on each macro slot (`MIDI A`–`MIDI P`) to match your hardware controller's CC numbers.
- **Preset Prev/Next only cycling a few presets**:
  - Check the category button on the Main Panel OLED display—if it is glowing green with a `FLT x/y` badge, a category filter is active. Click the category readout and select **`All Categories`** to browse the entire bank again.
- **`.E4B` bank loads with quiet or transposed zones**:
  - Inspect individual zone **Root Key** and **Gain** values on the **KEYMAP & ZONES** page, or enable **Keep Loaded Samples** in **PRESET GEN** to wrap classic E4B samples in a fresh morph filter and FX chain.
- **A Program Change loads the same preset on every part of a layer**:
  - Untick **PC** in the Mixer on the parts that must keep their own preset.
- **The sequencer drifts against an external sequencer / DAW**:
  - Set **SEQ CLOCK** to **AUTO (MIDI CLOCK)** and send MIDI clock; **EXT** next to BPM confirms the lock.
