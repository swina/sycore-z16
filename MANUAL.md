# SY.CORE Z-16 — User Manual & Sound Design Guide

**16-Channel Multitimbral · 128-Voice Z-Plane Sampler & Synthesizer**  
*19" 2U Hardware Rack Architecture · Native Rust Real-Time DSP · Morphable 6/12-Pole Z-Plane Filters · E-MU `.E4B` / `.SFZ` / `.WAV` Sampler*

---

## Table of Contents

1. [Instrument Overview & Signal Flow](#1-instrument-overview--signal-flow)
2. [Installation, Launch & System Requirements](#2-installation-launch--system-requirements)
3. [Interface Navigation & Top Hardware Strip](#3-interface-navigation--top-hardware-strip)
4. [Main Panel & OLED Display](#4-main-panel--oled-display)
   - [Recessed OLED Display & Category Filter](#recessed-oled-display--category-filter)
   - [Interactive Z-Plane Filter Graph](#interactive-z-plane-filter-graph)
   - [8 Hardware Rotary Knobs (Page A & Page B — MIDI A–P)](#8-hardware-rotary-knobs-page-a--page-b--midi-ap)
   - [Bottom Hardware Control Rail](#bottom-hardware-control-rail)
5. [16-Channel Part Mixer](#5-16-channel-part-mixer)
6. [Voice, Synth & Z-Plane Filter Editor](#6-voice-synth--z-plane-filter-editor)
   - [Internal Synthesizer & Sample Engine](#internal-synthesizer--sample-engine)
   - [Z-Plane Morphable Filter Models](#z-plane-morphable-filter-models)
   - [3 × 5-Stage DADSR Envelopes & Dual LFOs](#3--5-stage-dadsr-envelopes--dual-lfos)
7. [Preset FX & Master FX Sends](#7-preset-fx--master-fx-sends)
   - [Per-Preset Master FX Sends (Aux A & Aux B) with MIDI A–P Control](#per-preset-master-fx-sends-aux-a--aux-b-with-midi-ap-control)
   - [Dual Per-Preset Insert FX Slots (Slot 1 → Slot 2)](#dual-per-preset-insert-fx-slots-slot-1--slot-2)
8. [16-Slot Modulation Matrix & Cord-to-Cord Routing](#8-16-slot-modulation-matrix--cord-to-cord-routing)
9. [Output & Multi-Out Bus Matrix](#9-output--multi-out-bus-matrix)
10. [Keymap & Sample Zones (`.E4B`, `.SFZ`, `.WAV`)](#10-keymap--sample-zones-e4b-sfz-wav)
11. [Bank, Preset & Category Manager](#11-bank-preset--category-manager)
12. [Parametric Z-Plane Preset Generator](#12-parametric-z-plane-preset-generator)
13. [MIDI Settings, MIDI Learn & Default CC Chart](#13-midi-settings-midi-learn--default-cc-chart)
14. [Audio Settings & Multi-Channel Hardware I/O](#14-audio-settings--multi-channel-hardware-io)
15. [Factory Bank Reference & Data Storage](#15-factory-bank-reference--data-storage)
16. [Troubleshooting & Performance Tips](#16-troubleshooting--performance-tips)

---

## 1. Instrument Overview & Signal Flow

**SY.CORE Z-16** is a standalone 16-channel multitimbral polyphonic sampler and synthesizer built on a zero-allocation, lock-free native Rust audio engine (`cpal`, `midir`, `crossbeam-channel`, `hound`) inside a Tauri v2 desktop chassis. Inspired by the classic **E-MU Emulator X3 / E4 Ultra** hardware rack architecture, it combines real-time 6-to-12-pole Z-Plane spectral morphing filters, dual per-preset insert effects, a 16-slot Cord-to-Cord modulation matrix, multi-out studio bus routing, and native `.E4B`, `.SFZ`, and `.WAV` multisample playback.

### Core Specifications

| Specification | Value |
|---|---|
| **Multitimbral Parts** | 16 independent MIDI Channels (`CH 01` – `CH 16`) |
| **Shared Polyphony** | 128 voices dynamically allocated with smart voice stealing |
| **Sound Sources** | Multi-zone 4-point Hermite sample playback + 6-waveform internal synth |
| **Z-Plane Filter** | 6-pole (12 dB/oct) or 12-pole (24 dB/oct) stereo biquad cascade morphing continuously between 2 of 10 spectral models |
| **Envelopes** | 3 × 5-stage **DADSR** per channel (`Env 1 Amp`, `Env 2 Filter`, `Env 3 Aux`) |
| **LFOs** | 2 × multi-waveform LFOs per channel (Free Hz or MIDI Clock synced) |
| **Modulation Matrix** | 16 bipolar slots (`-100%` to `+100%`) including **Cord-to-Cord** (`Coord 01`–`Coord 16`) |
| **Macro Controllers** | 16 global hardware macros (`MIDI A` – `MIDI P`, default CC#20–CC#35) with MIDI Learn |
| **Per-Preset Insert FX** | 2 serial stereo insert slots per channel (8 DSP algorithms + Bypass) |
| **Master Aux FX Buses** | 2 global stereo sends: **Master FX 1 (Aux A — Stereo Chorus/Delay)** & **Master FX 2 (Aux B — Algorithmic Reverb)** |
| **Output Routing** | 8 stereo buses (`OUT 1/2` – `OUT 15/16`) + 8 mono direct outs (`MONO 1` – `MONO 8`) + optional 2-ch downmix |
| **Sample Formats** | Native E-MU `.E4B` (EOS big-endian & Emulator X little-endian), `.SFZ`, and `.WAV` folders |
| **Audio Backends** | WASAPI (Windows default), ASIO (optional build), CoreAudio (macOS), ALSA / JACK (Linux) |
| **Window Size** | 1200 × 800 default (resizable, minimum 1180 × 740) |

### Audio Signal Flow

```text
[ Per-Channel Sound Source (CH 01–16) ]
  Multisample Zones (.E4B / .SFZ / .WAV)
       OR Internal Synth (Saw / Square / Sine / Sub / Noise / FM Bell)
                    │
                    ▼
[ Stereo Z-Plane Filter (6-Pole / 12-Pole) ]
  Frame A ◄── MORPH (-100%..+100%) ──► Frame B
  Cutoff (20 Hz–20 kHz) · Resonance · Nonlinear Drive
                    │
                    ▼
[ Per-Voice Amp Envelope (Env 1) & Pan ] ──► Summed per MIDI Channel
                    │
                    ▼
[ Per-Preset Insert FX Chain ]
  Insert FX Slot 1  ──►  Insert FX Slot 2
  (Chorus / Phaser / Flanger / Delay / Drive / Tilt EQ / Tremolo / Bitcrush)
                    │
                    ├──► Dry Channel Mix (Volume / Pan / Mute / Solo)
                    │        └──► Assigned Output Bus (OUT 1/2..15/16 or MONO 1..8)
                    │
                    ├──► Master FX 1 Send (Aux A) ──► Stereo Chorus / Delay ──► Selectable Return Bus
                    └──► Master FX 2 Send (Aux B) ──► Algorithmic Reverb    ──► Selectable Return Bus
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
npx @tauri-apps/cli@2 build --features asio

# Linux with JACK Audio Connection Kit support
npx @tauri-apps/cli@2 build --features jack
```

### Welcome Splash Screen
On launch, SY.CORE Z-16 displays its hardware power-on splash screen. Click **POWER ON** (or press `Enter` or `Space`) to enter the main rack faceplate. Enable the **Skip intro on next launch** option if you prefer to boot directly into the Main Panel. You can reopen the splash/about screen at any time by clicking the **SY.CORE Z-16** brand badge in the top-left corner.

---

## 3. Interface Navigation & Top Hardware Strip

The top rack strip stays visible across all pages and provides immediate control over global transport, channel focus, and safety functions:

- **SY.CORE Z-16 Brand Plate** — Click to view the hardware welcome screen.
- **Channel Selector (`CH 01` – `CH 16`)** — Selects the active editing channel. All Main Panel, Voice & Filter, Preset FX, Modulation Matrix, Keymap, and Preset Generator edits apply to the currently selected channel.
- **BPM / Tempo Field** — Sets the internal master tempo used by tempo-synced LFOs. Automatically follows incoming external MIDI Clock when connected.
- **Master Output Gain** — Global master output level trim before the bus soft-limiter.
- **PANIC (`ALL NOTES OFF`)** — Immediately silences all active voices, releases stuck MIDI notes, and clears sustaining tails across all 16 channels.
- **PART MIXER Button** — Jumps straight to the 16-Channel Multitimbral Part Mixer.
- **LIVE TELEMETRY** — Displays real-time DSP CPU load, active voice count (`voices / 128`), and active hardware output channel count.

### Navigation Bar Pages

| Page | Purpose |
|---|---|
| **MAIN PANEL** | Classic rack faceplate with recessed OLED display, live Z-Plane response curve, stereo meters, 8 LED-ring rotary knobs (`Page A`/`Page B`), and hardware switches |
| **VOICE & FILTER** | Oscillator/sample mode settings, full Z-Plane Frame A/B filter parameters, 3 DADSR envelopes, and 2 LFOs |
| **PRESET FX** | Per-preset Master FX 1/2 sends with direct `MIDI A–P` controller assignment + 2 serial per-preset insert FX slots |
| **MODULATION MATRIX** | 16-slot bipolar modulation matrix with Cord-to-Cord routing and macro mapping |
| **OUTPUT & BUS MATRIX** | Multi-out bus routing per channel, Master FX A & FX B parameters/returns, and 2-channel stereo downmix |
| **KEYMAP & ZONES** | Sample zone editor (key ranges, velocity ranges, root note, tuning, loop points) and `.E4B` / `.SFZ` / `.WAV` import tools |
| **PRESET GEN** | Parametric Z-Plane Preset Generator with 14 instrument categories, 9 moods, mutation, and patch history |
| **MIDI SETTINGS** | MIDI input device selection, active port monitor, and 16-slot `MIDI A–P` CC mapping & MIDI Learn |
| **AUDIO SETTINGS** | Audio driver/host selection, hardware output device, sample rate, buffer size, and Multi-Setup save/load |

---

## 4. Main Panel & OLED Display

The **Main Panel** reproduces a dedicated 2U studio hardware faceplate engineered for fast live performance and hands-on sound sculpting.

### Recessed OLED Display & Category Filter

The left side of the OLED shows the active channel's preset number, preset name, active bank, output bus, sound mode (`SYNTH` or `SAMPLE (nZ)`), live `MORPH`, `CUTOFF`, and `RES` readouts, and the preset category.

- **Preset Prev (`▲`) / Next (`▼`)** — Steps through presets in the active bank and loads them onto the currently selected MIDI channel.
- **Click Preset Title** — Opens the **Bank & Preset Manager** modal for the current channel.
- **Click Category Readout (Inline Category Filter)** — Clicking the category name in the lower-left corner of the OLED opens the **Preset Category Filter** dropdown menu:
  - Choose **`All Categories`** to clear any active filter and browse every preset in the active bank.
  - Choose any category present in the active bank (each displays its preset count, e.g. `ELECTRIC PIANO (4)`, `PAD (6)`).
  - When a category filter is active, the OLED category button illuminates in phosphor green with an active position badge (for example, `FLT 2/5`), and clicking **Preset Prev / Next** cycles exclusively through presets matching that category.
  - Selecting a category automatically loads its first matching preset if the current channel's preset does not belong to that category.
  - Press `Escape` or click outside the menu to dismiss it.
- **OLED Quick-Action Chips**:
  - **AUDITION C3** — Hold to trigger a C3 audition note on the selected channel; release for note-off.
  - **PRESET FX** — Jumps directly to the channel's Preset FX & Master FX Send page.
  - **PRESET GEN** — Opens the Parametric Z-Plane Preset Generator targeted at the selected channel.
  - **IMPORT .E4B** — Launches the native E-MU `.E4B` Bank Browser.
  - **BANKS & PRESETS** — Opens the full Bank & Preset Manager.

### Interactive Z-Plane Filter Graph

On the right of the OLED, a real-time spectral curve plots the interpolated 6/12-pole Z-Plane frequency response between Frame A and Frame B, flanked by a stereo segmented OLED peak meter.

- **Click and drag horizontally** across the filter canvas to sweep **Filter Cutoff** (`20 Hz – 20 kHz` logarithmic).
- **Click and drag vertically** across the filter canvas to adjust **Resonance** (`0% – 95%`).

### 8 Hardware Rotary Knobs (Page A & Page B — MIDI A–P)

Below the OLED sit 8 precision rotary knobs with amber LED position rings:

- **PAGE A** maps the 8 knobs to **`MIDI A` – `MIDI H`**.
- **PAGE B** maps the 8 knobs to **`MIDI I` – `MIDI P`**.
- Drag **vertically** on any knob to adjust its value; **double-click** to reset.
- Each knob label dynamically shows the modulation destination(s) currently patched to that macro on the active channel (for example, `CUTOFF`, `MORPH`, `FX1 SND`, `PFX1 MIX`).
- Moving an external hardware MIDI controller mapped to `MIDI A`–`MIDI P` animates the corresponding LED ring in real time.

### Bottom Hardware Control Rail

- **PAGE A / PAGE B** — Switches the 8 rotary knobs between `MIDI A–H` and `MIDI I–P`.
- **WAVEFORM (`◀` / `▶`)** — Cycles the internal oscillator waveform (`Saw`, `Square`, `Sine`, `Sub`, `Noise`, `FmBell`) or toggles Sample Mode when zones are loaded.
- **FILTER (`A` / `B`)** — Quickly cycles the Z-Plane **Frame A** and **Frame B** spectral models right from the front panel.
- **24dB / 12dB Toggle Switch** — Flips the Z-Plane filter topology between **12-Pole (24 dB/oct)** and **6-Pole (12 dB/oct)**.
- **POLY / DRONE Toggle Switch** — Switches between normal polyphonic playback and a latched C3 drone preview for hands-free Z-Plane morph and FX tweaking.

---

## 5. 16-Channel Part Mixer

Click **PART MIXER** in the top strip to view all 16 multitimbral MIDI channels (`CH 01` – `CH 16`) simultaneously:

- **MIDI CH & Activity LED** — Displays live MIDI note activity and per-channel audio peak metering. Click any row to focus that channel.
- **MUTE (`M`) / SOLO (`S`)** — Instantly mute or isolate channels in a multitimbral arrangement.
- **PRESET NAME & OPEN** — Shows the loaded patch per channel; click **OPEN** to browse banks and load a different preset directly onto that channel.
- **VOLUME & PAN** — Continuous channel fader and stereo panorama control.
- **AUX SENDS** — Quick per-channel send levels to Master FX 1 (Aux A) and Master FX 2 (Aux B).
- **EDIT** — Selects that channel and opens the Main Panel for immediate sound editing.
- **SAVE MULTI** — Saves the complete 16-channel arrangement—including every channel's preset, mix level, pan, mute/solo state, output bus assignment, Master FX settings, and `MIDI A–P` CC assignments—as a `.json` Multi-Setup file.

---

## 6. Voice, Synth & Z-Plane Filter Editor

### Internal Synthesizer & Sample Engine

Each channel operates either in **Internal Synth Mode** or **Sample Mode** (automatically engaged when `.E4B`, `.SFZ`, or `.WAV` zones are loaded, and manually switchable at any time):

- **Waveforms**: `Saw`, `Square`, `Sine`, `Sub`, `Noise`, `FmBell`
- **Oscillator / Voice Controls**:
  - **Detune / Unison Spread** — Thickens leads, pads, and basses with stereo detuned oscillators.
  - **Sub Oscillator Level** — Blends a warm one-octave-down fundamental sub layer.
  - **FM Index / Ratio** — Controls frequency-modulation harmonic brightness (key for metallic bells, chimes, and Electric Piano tines).
  - **Coarse Tune / Fine Tune** — Global pitch transposition in semitones and cents.
  - **Portamento / Glide** — Smooth pitch glide time between played notes.
  - **Polyphony / Voice Mode** — Polyphonic or monophonic legato lead/bass operation.

### Z-Plane Morphable Filter Models

SY.CORE Z-16's signature Z-Plane filter continuously interpolates pole/zero filter coefficients between **Frame A** (`Morph = -100%`) and **Frame B** (`Morph = +100%`) across 6 or 12 cascaded stereo poles with nonlinear inter-stage **Drive**:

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

> **Sound Design Tip:** Assign `LFO 1` or `MIDI B` to **Filter Morph** (`FilterMorph`) with `FORMNT AH` on Frame A and `FORMNT EE` or `PHASER 6S` on Frame B to create classic E-MU evolving vocal and spectral sweeps.

### 3 × 5-Stage DADSR Envelopes & Dual LFOs

Each channel includes three full **5-stage DADSR envelopes** (`Delay → Attack → Hold → Decay → Sustain → Release`):

- **Env 1 (Amp)** — Shapes overall voice loudness contour.
- **Env 2 (Filter)** — Modulates Z-Plane cutoff, morph, or any destination in the Modulation Matrix.
- **Env 3 (Aux)** — Dedicated auxiliary contour for pitch envelopes, hammer transients, FM bursts, or delayed vibrato swells.

Each channel also provides **LFO 1** and **LFO 2**:

- **Waveforms**: `Sine`, `Triangle`, `Saw`, `Square`, `SampleHold`
- **Sync Modes**: Free-running frequency (`Hz`) or **MIDI Clock Sync** divisions: `4/1`, `2/1`, `1/1`, `1/2`, `1/4`, `1/8`, `1/8T`, `1/16`, `1/16T`
- **Fade-In / Delay** — Gradually introduces vibrato or filter motion after note-on.

---

## 7. Preset FX & Master FX Sends

Open the **PRESET FX** page to configure each preset's own Master FX send routing and up to two dedicated serial insert effects. All Preset FX settings are stored directly inside the preset when saved to a bank or JSON file.

### Per-Preset Master FX Sends (Aux A & Aux B) with MIDI A–P Control

Every preset stores its own base send levels into the two global Master FX processors:

- **Master FX 1 Send (Aux A — Stereo Chorus / Delay)**: `0% – 100%`
- **Master FX 2 Send (Aux B — Algorithmic Reverb)**: `0% – 100%`

Both sends feature an instant **Controller Assignment** selector (`MIDI A` – `MIDI P`, `ModWheel`, `Aftertouch`, `Velocity`, `LFO 1`, `LFO 2`, `Env 3`, or `Off`) plus a bipolar modulation depth slider (`-100%` to `+100%`).

- Example: Set **Master FX 1 Send Controller** to **`MIDI K`** (`+75%`). Moving knob **K** (Page B, knob 3) or your mapped MIDI CC#30 smoothly sweeps the preset's delay/chorus send live on stage.
- These assignments automatically synchronize with the channel's **Modulation Matrix** (`AuxASend` / `AuxBSend`).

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
| **3-Band Tilt EQ** | Low Shelf (`±9.0 dB`) | High Shelf (`±9.0 dB`) | Mid Body (`±7.0 dB`) |
| **Stereo Tremolo / Auto-Pan** | Rate (`0.25–12.00 Hz`) | Depth (`0–100%`) | Stereo Spread (`0–100%`) |
| **Vintage 12-Bit / Lo-Fi Crush** | Bit Depth (`16 → 2 bit`) | Downsample (`1x–20x`) | LPF Tone (`0–100%`) |

---

## 8. 16-Slot Modulation Matrix & Cord-to-Cord Routing

Each channel has a **16-slot Modulation Matrix** (`Coord 01` – `Coord 16`) modeled directly on the E-MU Emulator Cord engine. Every slot links a **Source** to a **Destination** with a bipolar **Amount** (`-100%` to `+100%`).

### Available Sources (25)
- **Performance**: `Velocity`, `KeyTrack`, `ModWheel CC1`, `Aftertouch`
- **Envelopes**: `Env 1 (Amp)`, `Env 2 (Filter)`, `Env 3 (Aux)`
- **LFOs**: `LFO 1`, `LFO 2`
- **Hardware Macros**: `MIDI A` through `MIDI P` (16 global macros)

### Available Destinations (32)
- **Voice & Pitch**: `Pitch (±12 st)`, `Amp Level`, `Pan`, `Sample Start`
- **Z-Plane Filter**: `Filter Cutoff`, `Filter Resonance`, `Filter Morph`, `Filter Drive`
- **LFOs**: `LFO 1 Rate`, `LFO 2 Rate`
- **Effects**: `Master FX 1 Send (Aux A)`, `Master FX 2 Send (Aux B)`, `Preset FX 1 Mix`, `Preset FX 1 Param 1`, `Preset FX 2 Mix`, `Preset FX 2 Param 1`
- **Cord-to-Cord**: `Coord 01 Amt` through `Coord 16 Amt`

### How Cord-to-Cord Modulation Works
Any slot can modulate the **depth (`Amount`) of another slot**. For example:
1. **Coord 01**: `LFO 1` → `Pitch` (`Amount: 0%`)
2. **Coord 02**: `ModWheel CC1` → `Coord 01 Amt` (`Amount: +22%`)

Now pushing the Mod Wheel smoothly scales the amount of LFO 1 vibrato without needing a hardwired vibrato bus. You can apply the exact same technique to scale filter morph depth with Aftertouch, or scale FX send motion with Env 3.

---

## 9. Output & Multi-Out Bus Matrix

The **OUTPUT & BUS MATRIX** page controls studio multi-channel audio routing and the two global Master Aux FX engines:

- **16-Channel Bus Assignment**: Route each of the 16 MIDI channels independently to:
  - **8 Stereo Buses**: `OUT 1/2`, `OUT 3/4`, `OUT 5/6`, `OUT 7/8`, `OUT 9/10`, `OUT 11/12`, `OUT 13/14`, `OUT 15/16`
  - **8 Mono Direct Outputs**: `MONO 1` through `MONO 8`
- **Stereo Downmix Mode**: When using a standard 2-channel laptop or headphone interface, enable **Force Stereo Downmix (OUT 1/2)** to fold all active buses cleanly into stereo `MAIN 1/2` without losing channels assigned to `OUT 3/4`–`15/16`.
- **Master FX 1 (Aux A — Stereo Chorus / Delay)**: Adjustable delay/chorus time, feedback, modulation depth, return level, and selectable stereo return bus (`MAIN 1/2` through `SUB 15/16`).
- **Master FX 2 (Aux B — Algorithmic Reverb)**: Adjustable room size/decay, high-frequency damping, return level, and selectable stereo return bus.
- **Per-Bus Meters & Soft Limiter**: Each stereo bus has independent L/R level metering and a transparent soft-clipping limiter to prevent harsh digital overs.

---

## 10. Keymap & Sample Zones (`.E4B`, `.SFZ`, `.WAV`)

The **KEYMAP & ZONES** page lets you inspect, edit, and build multisampled instruments with up to 4-point cubic Hermite interpolation and click-free crossfaded looping.

### Importing Samples & Banks

1. **E-MU `.E4B` Banks (`IMPORT .E4B`)**:
   - Opens the native binary **E-MU `.E4B` (FORM/E4B0 IFF)** parser supporting both classic big-endian EOS hardware banks and little-endian Emulator X conversions.
   - Extracts preset tables (`TOC1` / `E4P1`), key/velocity splits, root keys, loop markers, and 16-bit PCM sample audio (`E4S1`).
   - Inside the `.E4B` Bank Browser, you can audition and load a single preset onto the selected channel **or** import the entire `.E4B` bank directly into a new or existing SY.CORE Z-16 bank.
2. **`.SFZ` Instruments (`LOAD .SFZ`)**:
   - Imports standard `.sfz` multisample definitions including `<group>` and `<region>` key ranges, velocity layers, `pitch_keycenter`, tuning, and loop tags.
3. **`.WAV` Multisample Folder (`LOAD .WAV FOLDER`)**:
   - Scans a folder of `.wav` files and automatically detects pitch note names (e.g. `Piano_C3.wav`, `Bass_F#2.wav`, `60_Lead.wav`) to build a full chromatic keyboard map automatically.

### Zone Editing Parameters
Select any zone in the keymap table or interactive keyboard split bar to edit:
- **Key Range**: `Low Key` – `High Key` (`C-1` to `G9`)
- **Velocity Range**: `Low Vel` – `High Vel` (`0` – `127`)
- **Pitch**: `Root Key`, `Fine Tune (cents)`
- **Playback & Loop**: `Gain`, `Pan`, `Sample Start`, `Loop Enable`, `Loop Start`, `Loop End`

---

## 11. Bank, Preset & Category Manager

Click **BANKS & PRESETS** (or the OLED preset title) to open the full **Bank & Preset Manager** modal.

### Bank Management
- **Active Bank Selector**: Switch instantly between the **Factory Bank** and any custom user or imported `.E4B` banks.
- **Create / Rename / Delete Banks**: Organize presets into dedicated project or genre banks (stored as `.x3bank.json` files).
- **Import / Merge Banks**: Import external `.x3bank.json` or `.E4B` banks as a new bank or merge them into an existing bank.
- **Save Preset to Bank**: Store edited or newly generated patches into the active bank with a custom name and category.

### Search, Category Filter & Bulk Category Assignment
- **Find Search Input (Min. 3 Characters)**: Type 3 or more characters to instantly filter the preset list by preset name or category; click **Clear (`×`)** to reset.
- **Category Filter Dropdown**: Filter the bank list to show **All Categories** or only presets matching a specific category. Works in combination with the text search.
- **Multi-Selection (`SELECT ALL` / `DESELECT ALL`)**:
  - Check individual presets, or hold **`Shift` + Click** to select a contiguous range.
  - **SELECT ALL** selects every preset currently visible under the active search/category filter.
  - **DESELECT ALL** clears the current selection.
- **Bulk Assign Category (`ASSIGN CAT`)**: Pick a target category and click **ASSIGN CAT** to reclassify all selected presets at once (persisted immediately to disk).

### Category Management (`MANAGE CATEGORIES`)
Click **MANAGE CATS** inside the Bank & Preset Manager to open the inline Category Manager:
- **Add Category**: Create new custom categories (immediately available in filters, preset saving, and assignment menus).
- **Rename Category**: Rename an existing category—automatically updates every matching preset across all saved banks and refreshes the live channels.
- **Delete Category**: Remove an unused or unwanted category; any presets using that category are safely reassigned to `User`.
- All custom categories persist in `categories.json`.

---

## 12. Parametric Z-Plane Preset Generator

The **PRESET GEN** page generates complete, musical, stage-ready Z-Plane patches tailored to the currently selected channel—including oscillator/FM synthesis, Z-Plane Frame A/B morph pairs, tailored DADSR envelopes, dual LFOs, automatic `MIDI A–H` + Cord-to-Cord modulation, and matched dual Preset Insert FX + Master FX sends.

### 14 Instrument Categories

| Category | Synthesis & Shaping Profile |
|---|---|
| **Pad** | Lush slow-swell stereo layers, vocal/analog Z-Plane morphing, chorus/reverb |
| **Lead** | Cutting resonant solos, expressive velocity/modwheel vibrato, tape delay/drive |
| **Bass** | Tight sub-reinforced foundations, punchy filter envelopes, controlled low-end drive |
| **Keys** | Classic polyphonic synth keys, clavinets, and bright harmonic bells |
| **Electric Piano** | Rhodes / Wurlitzer / DX tine FM synthesis, velocity-to-bark & brightness, auto-pan/tremolo, phaser/chorus, Cmaj9 auditioning |
| **Piano** | Acoustic grand/upright hammer transient + harmonic body, velocity-scaled spectral tilt EQ, natural string decay & hall reverb, Cmaj9 auditioning |
| **Pluck** | Percussive fast-decay envelopes, ping-pong delay, snappy resonant filter |
| **Drone** | Long evolving harmonic beds, slow multi-bar LFOs, deep Z-Plane spectral drift |
| **Arp/Seq** | Tempo-synced rhythmic sequences and tight gated envelopes |
| **Brass** | Polyphonic analog brass swells with delayed pitch/filter bloom |
| **Choir** | Vocal Formant (`Ah` / `Ee` / `Oo`) Z-Plane morph beds |
| **Strings** | Ensemble detuned saw layers with slow bow attack and stereo chorus |
| **FX/Atmos** | Experimental soundscapes, metallic comb sweeps, sample-and-hold motion |
| **Metallic** | Inharmonic FM bell and comb-resonator percussion/textures |

### 9 Character Moods
`Dark` · `Bright` · `Warm` · `Aggressive` · `Ethereal` · `Acid` · `Vintage` · `Cyber` · `Hypnotic`

### Generator Controls
- **Z-Plane Morph Focus**: `Auto`, `Analog LP24 → Peak Tilt`, `Vocal Formant Morph`, `Acid Resonant → Phaser Notch`, `Metallic Comb → Bandpass`, or `HP24 Air → Classic LP12`.
- **Macro DNA Sliders**: **Evolving / Movement**, **Brightness / Cutoff**, **Resonance & Drive**, **Harmonic Density / FM**, and **Envelope Length**.
- **Options**:
  - **Keep Loaded Samples** — Generates fresh Z-Plane filter, envelope, modulation, and FX architecture *on top of* your currently loaded `.E4B` / `.SFZ` / `.WAV` multisamples.
  - **Auto MIDI A–H + Cord-to-Cord** — Automatically wires expressive front-panel macros and Cord-to-Cord depth routings.
  - **Auto-Audition** — Plays a musical preview phrase immediately after generating or mutating.
- **Actions**:
  - **RANDOMIZE DNA** — Picks a fresh random category, mood, and DNA balance.
  - **GENERATE PATCH** — Synthesizes a brand-new preset onto the selected channel.
  - **MUTATE ±18%** — Creates subtle musical variations of the current patch without losing its core identity.
  - **AUDITION** — Triggers a category-appropriate preview (e.g., rich Cmaj9 voicings for Piano / Electric Piano, basslines for Bass, chords for Pads).
  - **SAVE JSON** — Saves the generated preset directly to your bank or disk.
  - **Recent History**: Click any recently generated patch in the history list to recall it instantly.

---

## 13. MIDI Settings, MIDI Learn & Default CC Chart

Open **MIDI SETTINGS** to connect hardware MIDI keyboards, sequencers, or virtual MIDI ports (such as loopMIDI or IAC Driver):

- **MIDI Input Port**: Select an available hardware or virtual MIDI input and click **REFRESH** if you connect a device after startup.
- **16-Channel Multitimbral Receive**: Incoming MIDI messages on Channels 1–16 automatically drive `CH 01` – `CH 16` independently.
- **MIDI Learn (`MIDI A` – `MIDI P`)**:
  1. Click **LEARN** on any macro slot (`MIDI A` – `MIDI P`).
  2. Move any physical knob, fader, or encoder on your MIDI controller.
  3. SY.CORE Z-16 immediately binds that CC number to the macro and saves it with your Multi-Setup.

### Standard MIDI Implementation Chart

| MIDI Message | Function |
|---|---|
| **Note On / Note Off** | Polyphonic voice trigger & release per channel (velocity sensitive) |
| **Pitch Bend** | Channel pitch bend (`±2` semitones default, per-voice smooth) |
| **CC #1 (Mod Wheel)** | `ModWheel` source in Modulation Matrix & Preset FX sends |
| **Channel Pressure** | `Aftertouch` source in Modulation Matrix |
| **CC #7 (Channel Volume)** | Channel mixer volume |
| **CC #10 (Pan)** | Channel stereo pan |
| **CC #64 (Sustain Pedal)** | Hold / damper pedal per channel |
| **CC #91 / CC #93** | Aux B (Reverb) / Aux A (Chorus/Delay) send control |
| **CC #120 / CC #123** | All Sound Off / All Notes Off per channel |
| **Program Change (0–127)** | Loads preset index from the active bank onto that MIDI channel |
| **MIDI Clock (`0xF8`)** | Automatic external BPM synchronization for LFOs |

### Default `MIDI A` – `MIDI P` Macro CC Assignments

| Page A (Knobs 1–8) | Default CC | Page B (Knobs 1–8) | Default CC |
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

## 14. Audio Settings & Multi-Channel Hardware I/O

Open **AUDIO SETTINGS** to configure your studio audio interface:

- **Audio Driver / Host**: Select between available native hosts (e.g., `WASAPI`, `ASIO` if compiled with `--features asio`, `CoreAudio`, `ALSA`, or `JACK`).
- **Output Device**: Choose any connected stereo or multi-channel audio interface. SY.CORE Z-16 automatically detects the interface's available hardware output channels.
- **Sample Rate**: Choose `44100 Hz`, `48000 Hz` (recommended), `88200 Hz`, or `96000 Hz`.
- **Buffer Size**: Choose `64`, `128`, `256` (balanced default), `512`, or `1024` samples. Lower buffers reduce playing latency; higher buffers provide extra CPU headroom for heavy 128-voice multitimbral sessions.
- **Apply Audio Config**: Hot-restarts the real-time audio stream cleanly without losing your loaded presets or Multi-Setup.

---

## 15. Factory Bank Reference & Data Storage

### Built-In Factory Presets (`00_Factory_Bank`)

| # | Preset Name | Category | Highlights |
|---|---|---|---|
| **01** | **Z-Plane Acid Lead** | Lead | Resonant `LP24` → `PHASER 6S` morph, velocity-driven bite, overdrive & tape delay |
| **02** | **Formant Choir Pad** | Pad | Vocal `FORMNT AH` → `FORMNT EE` morphing choir, lush ensemble chorus & hall reverb |
| **03** | **Analog Sub Bass** | Bass | Tight low-end `LP24` foundation with sub oscillator and punchy filter envelope |
| **04** | **Metallic FM Keys** | Keys | Bell-like FM harmonics through `METL COMB` Z-Plane morph and stereo ping-pong delay |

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
└── categories.json                     # Persistent custom & default preset categories
```

---

## 16. Troubleshooting & Performance Tips

- **No sound on a specific channel (`CH 02`–`CH 16`)**:
  - Check **PART MIXER** to confirm the channel is not muted (`M`) and no other channel is soloed (`S`).
  - Check **OUTPUT & BUS MATRIX**: if the channel is routed to `OUT 3/4`–`15/16` on a 2-channel stereo interface, enable **Force Stereo Downmix (OUT 1/2)** or route the channel to `OUT 1/2`.
- **Audio crackles or dropouts**:
  - Increase **Buffer Size** in **AUDIO SETTINGS** (e.g., from `128` to `256` or `512` samples) and ensure your audio driver is set to `48000 Hz`.
  - Use **PANIC (`ALL NOTES OFF`)** if long-release ambient pads accumulate near 128 simultaneous voices.
- **MIDI controller knobs not moving `MIDI A–P`**:
  - Verify your controller is selected and active in **MIDI SETTINGS**.
  - Use **MIDI Learn** on each macro slot (`MIDI A`–`MIDI P`) to match your hardware controller's CC numbers.
- **Preset Prev/Next only cycling a few presets**:
  - Check the category button on the Main Panel OLED display—if it is glowing green with a `FLT x/y` badge, a category filter is active. Click the category readout and select **`All Categories`** to browse the entire bank again.
- **`.E4B` bank loads with quiet or transposed zones**:
  - Inspect individual zone **Root Key** and **Gain** values on the **KEYMAP & ZONES** page, or enable **Keep Loaded Samples** in **PRESET GEN** to wrap classic E4B samples in a fresh Z-Plane filter and FX chain.
