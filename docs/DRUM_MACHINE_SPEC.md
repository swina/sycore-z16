# Drum Machine

The **Drum Machine** is 

- **11-tracks · 16-steps pattern sequencer** built for live performance. Each track holds a loaded sample and an independent step sequence with per-step velocity, accent, and ratchet. 
- **8 pattern banks** (A–H) let you switch between arrangements on the fly, 
- **Chain Mode**: chain up to 8 patterns with autofill support
- **Fill & Autofill**: system overlays a 1-4 bars variation without interrupting the main loop, can be automated every N bars
- **Generate**: engine produces style-aware patterns in one click (11 styles)
- **Euclidean**: Bjorklund-algorithm rhythm generator with per-track randomization (Steps/Pulses/Rotation)
- **Import**: MIDI
- **Presets**: save your pattern banks for immediate recall (unlimited)
- **MIDI Learn** available on almost all controls

---

## Opening the Panel

| Method | Action |
|--------|--------|
| **Toolbar** | "Drum Machine" |

---

## Interface Layout

| Area | Content |
|------|---------|
| **Header** | Title · BPM · Style picker · Generate · Import · **Euclidean · Regen** · Presets · Kits · **Bass** · Init · minimize/close |
| **Step ruler** | Step numbers 1–16 grouped in four beats of four |
| **Track grid** | 12 track rows — label, load, preview, mute, solo, randomize velocity, step count, 16 step buttons |
| **Transport bar** | Sequence tabs A–F · Play/Stop (with Stop@end + Fill) · REC SYNC (with bar multiplier) · Sync Retrig toggle · Chain toggle · Autofill toggle · active preset name |
| **Footer** | Swing · Master Volume · Repeater (÷2/÷3/÷4) · Fill (trigger / Gen / step range / Save) · sequence position display |

---

## Sequences A–F

Eight independent pattern banks share the same 8 tracks but hold separate step data and sound assignments.

| Action | Result |
|--------|--------|
| Click a tab (A–H) while **stopped** | Switches immediately |
| Click a tab (A–H) while **playing** | Switch is **quantized** — applied at the next bar boundary (step 1). The tab pulses until the switch fires |
| **Copy pattern** (header) | Copies the active sequence into a chosen target bank |
| **Clear pattern** (header) | Erases all steps in the active sequence |

### Sound inheritance

If a slot in sequence B (or C, D, E, F, G, H) has no sample loaded, it falls back to the nearest earlier sequence that does. The sample label displays in **purple** when it belongs to the current sequence, or **grey** when inherited from a previous one.

---

## Track Controls

Each row exposes the following controls from left to right:

| Control | Description |
|---------|-------------|
| **Preview (▶)** | Plays the sample once at full volume for quick auditioning |
| **M** | Mute this track. Red when active |
| **S** | Solo this track. Amber when active. Multiple solos stack |
| **Volume slider** | Per-track gain (0–1). Right-click to MIDI-learn |
| **Shuffle icon** | Randomizes velocity of all active steps in this row (70–127 range) |
| **Step count** | Sets the track's active step length (1–16). Click to increment, right-click to decrement, scroll to adjust. Tracks can have different lengths for polyrhythmic patterns. Highlighted purple when shorter than 16 |

---

## Step Grid

### Step ruler

A numbered ruler above the grid shows steps **1–16** grouped into four beats of four (matching the visual gap between columns). The current playhead step turns **white** while playing.

### Step button states

| State | Appearance |
|-------|------------|
| **Inactive** | Dark grey |
| **Active** | Purple glow |
| **Active + accent** | Yellow glow |
| **Active + ratchet** | Purple with a small number badge (2/3/4) in the top-right corner |
| **Current step** | White ring overlay |
| **Beyond track length** | Dimmed, not clickable |

A faint white line marks the first step of each beat group (steps 1, 5, 9, 13).

### Velocity transparency

Active steps reflect their velocity visually:

| Velocity | Opacity |
|----------|---------|
| 1–30 | 30% |
| 31–50 | 50% |
| 51–100 | 75% |
| 101–127 | Full |

### Right-click step context menu

Right-clicking any active drum step opens a popover with:

- **Velocity** — drag slider (0–127)
- **Accent** — toggle yellow boost
- **Ratchet** — 1 / 2 / 3 / 4 hits per step slot


## Polymetry — Per-Track Step Count

Each track wraps independently at its configured step count. A track set to 12 steps cycles through steps 1–12 while other tracks complete their full 16. The global 16-step clock still governs the bar boundary (used for quantized sequence switching, Fill auto-stop, and REC SYNC).

---

## Transport Bar

Located between the track grid and the footer, the transport bar holds the main playback controls:

| Control | Description |
|---------|-------------|
| **Sequence tabs A–H** | Switch patterns. Respects **Sync Retrig** (checkbox in transport bar): ON = quantized to bar boundary while playing; OFF = immediate switch. MIDI-learnable |
| **▶ / ■** | Start / Stop the sequencer. BPM syncs from the global arpeggiator BPM on open. **Stop@end** checkbox arms a pending stop at the next bar boundary; **+Fill** plays a fill on the final bar |
| **Chain** | Toggle button to enable pattern chain playback. When active, a chain editor row appears below the transport bar with 8 slots. Click a slot to cycle through A–F (or null). The sequencer advances through the filled slots sequentially, wrapping at the end |
| **Autofill** | Automatically triggers a fill every N bars. Toggle on/off and set the interval (1–128 bars) via the input field next to the toggle |
| **Sync Retrig** | Checkbox. When ON (default), sequence tab clicks while playing are quantized to the next bar. When OFF, they switch immediately |
| **Preset name** | Displays the currently loaded preset name (right side, truncated) |

**Slot names**: each slot A–H can have a name (up to 16 characters), shown as `Verse-A` in the app, the Songs view and on the Launchpad. A GEN names the slot with its style; a name you write stays. Rename: double-click the slot (a sequence tab; a bassline slot).

---

### MIDI Transpose

In EDIT, **Transp**, from **−24 to +48** semitones, added to every drum track's MIDI note — set it to how your device maps its drum kit. 

---

## Generate

Select a style from the dropdown next to the header, then click **Generate**. The pattern replaces the active sequence's steps with a style-aware pattern — **every track** is rewritten (Rim Shot, Cowbell and Tambourine too): nothing of the pattern before stays (it's kept in History). **Simple / Complex** (the button next to the style, in EDIT and in the play view; remembered): **Simple** writes the style's basic groove — Kick, Snare, hats, Clap and Cymbal as the style has them, without its ghost notes, ratchets, toms or random variation; **Complex** (default) writes the full style with its variation and enriches it with more drum elements by the style's family — tambourine and rim on the four-on-the-floor styles, cowbell and clave-like rim on Latin, rim / cowbell / tambourine on the groove styles (Funk, Hip Hop, Reggae…), crash and tom pickups on Rock / Industrial / Drum&Bass, cross-stick on Jazz, soft toms on Ambient — added only on steps the style left empty. The Rig's GEN on the Drum row and Generate song use the same setting. The **→Fill** toggle (small button next to Generate) redirects the output to the fill pattern instead. **Right-click** the style picker (header, or the play view's): MIDI Learn `dm_style` — a knob sweeps the styles, a note or pad steps to the next one; Generate and the Rig's GEN on the Drum row then write in it.

### Styles

`House` · `Techno` · `HipHop` · `Trap` · `Acid` · `Funk` · `Jazz` · `Ambient` · `Drum&Bass` · `Minimal` · `Latin` · `Industrial` · `Reggae` · `Pop` · `Rock` · `Electronic` · `EDM` · `Urban` · `Arpeggio` · `Berlin School`

The same styles as the Sequencer 

Each style has multiple variants; one is chosen randomly on each press so repeated generates produce unique results within the genre feel. After the base variant is applied, **style-aware variation** adds musical unpredictability — ghost notes on empty steps, accent promotion/demotion, ratchet subdivision, and velocity jitter — all tuned per style (e.g., Jazz gets high ghost-note density and wide velocity jitter; EDM stays tight with minimal variation).

---

### Voice Controls

| Control | Description |
|---------|-------------|
| **Slot label** | Shows the assigned drum track name and loaded sample name. Click to open the **Sound Folder Browser** and assign a different sample. Click the ▶ button to preview |
| **M** | Mute this bassline voice. Also mutes the corresponding drum track slot |
| **S** | Solo this bassline voice. Also solos the corresponding drum track slot |
| **Pitch** | Semitone offset (0–24) applied to all notes of this voice |
| **Tone** | Low-pass filter cutoff (200 Hz – 20 kHz) per voice |
| **Vol** | Per-voice volume (0–1) |
| **Steps** | Active step length (1–16). Click to cycle |

### Step Grid

Each voice has 16 step buttons. Click to toggle a step on/off. Right-click for velocity, accent, and ratchet settings. When a step is activated for the first time, it receives a default MIDI note (C3 = 36).

**MIDI Note Capture:** Click a step button to arm it for MIDI note capture (it turns orange). Play a note on your connected MIDI controller — the captured note is assigned to that step and the step activates.

**Scroll to adjust:** Hover over a step and scroll to cycle its pitch up/down.

---

## Euclidean Generator

The Euclidean generator creates rhythms using the Bjorklund algorithm, which distributes `pulses` evenly across `steps` positions — similar to the Euclidean rhythm found in many hardware sequencers (e.g., Elektron, Korg volca).

### Opening the Dialog

Click the **Euclidean** button in the header. A dialog opens with the following controls:

| Control | Range | Description |
|---------|-------|-------------|
| **Steps** | 1–64 | Total number of steps in the generated pattern |
| **Pulses** | 0–steps | Number of active hits distributed evenly across steps |
| **Rotation** | 0–(steps-1) | Shift the pattern forward by N positions |
| **Velocity** | 1–127 | Velocity applied to active steps |
| **Accent** | ON/OFF | Apply accent flag to active steps |
| **Apply to tracks** | 11 checkboxes | Select which tracks receive the generated pattern |

Click **Generate** to apply. Each selected track receives its own unique Euclidean pattern with randomized pulse density and rotation, creating varied interlocking rhythms rather than identical patterns across all instruments.

### Regen

After the first Euclidean generation, a **Regen** button appears next to the Euclidean button. Click it to re-run the Euclidean generator with the **same settings** (steps, pulses, rotation, velocity, accent, track selection) without reopening the dialog — each click produces a fresh randomized variation.


## Fill

A one-bar overlay pattern that temporarily replaces (or augments) the main sequence for exactly one bar, then auto-stops.

| Control | Description |
|---------|-------------|
| **Fill button** | Triggers the fill. Pulses cyan while active (blinking softer while armed for the next bar). MIDI-learnable |
| **Now / Bar** | When the Fill plays: **Now** = at once, to the end of this bar (late in a bar: a few steps); **Bar** = armed, then the whole next bar (pressed again while armed: cancelled; dropped at a stop). The Rig Controller's Fill follows it. Remembered per user |
| **Gen** | Generates a new random fill pattern using one of 6 musical archetypes (snare roll, tom cascade, kick frenzy, HH frenzy, broken/syncopated, crash & build) |
| **Step range inputs** | Two number fields (default 1–16). Defines which steps are written when saving |
| **Save icon** | Writes the fill steps within the configured range into the current active sequence |

> Use the step range to blend fill elements into your pattern — set `13–16` to replace only the last beat, leaving the rest of the sequence unchanged.

---

## Stop@end

Located next to the Play/Stop button, two checkboxes control end-of-bar stop behavior:

| Control | Description |
|---------|-------------|
| **Stop@end** | When checked, pressing stop arms a pending stop that fires at the next bar boundary. The button label changes to "ENDING…" while armed. Pressed again: stops at once; Play (a Rig pad) calls it off |
| **+Fill** | Only visible when Stop@end is active. The ending is a new fill, following the Fill's **Now / Bar** switch: **Now** — the fill plays the rest of this bar, then the stop; **Bar** — this bar ends as it is, the whole next bar is the fill, then the stop. A fill already playing is the ending |

---

## Chain Mode

Chain mode lets you sequence up to 8 pattern slots in order for continuous playback.

Enable chain mode by clicking the **Chain** toggle in the transport bar. When active, a chain editor row appears below the transport bar showing 8 clickable slots.

| Action | Result |
|--------|--------|
| **Click a slot** | Cycles through `null → A → B → C → D → E → F → G → H → null` |
| **Right-click a slot** | Clears the slot to null |
| **Clear all button** | Empties all 8 slots |

While chain mode is active and the sequencer is playing, each slot is played for one bar before advancing to the next filled slot. Empty slots are skipped. A blue highlight on the slot indicates the currently playing position.

Chain configuration (slots and autofill settings) is saved and restored with presets.

---

## Autofill

When enabled, automatically triggers a generated fill at a regular interval.

| Control | Description |
|---------|-------------|
| **Autofill toggle** | Enables/disables automatic fill generation |
| **Interval input** | Number of bars between fills (1–128, default 4). A fill is triggered every N bars while the sequencer plays |

Autofill works independently of manual fill triggering — both can operate simultaneously.

---

## Repeater

When **Repeat** is active (orange), every playing step is retriggered at a sub-step division:

| Division | Effect |
|----------|--------|
| **÷2** | Two hits per step |
| **÷3** | Three hits per step |
| **÷4** | Four hits per step |

Velocity tapers per retrigger (each hit is slightly softer) for a natural machine-gun feel. Repeater overrides the per-step ratchet setting while active. It works in **MIDI OUT ONLY** too (each hit with its own note-off). The Rig Controller's **Repeat (hold)** turns it on while held.

> **Performance workspace**: the Drum Machine shows its play view (sequences, beat bar, the pattern); its header has **EDIT** (the full panel; **Play view** goes back) and the **style** menu — the style Generate and the Rig's GEN write.

---

## Presets

Click the **Presets** button in the header to open the preset drawer.

| Action | How |
|--------|-----|
| **Save new** | Type a name and press Enter or click Save |
| **Load** | Click a preset row |
| **Overwrite** | Hover a preset row → click the amber save icon. A **PRESET SAVED** toast confirms the write |
| **Delete** | Hover a preset row → click the red trash icon |

Presets store all eight sequences (A–H) including step data, per-track sound assignments, per-track FX settings, and the active sequence at save time.

---

## Init

The **Init** button in the header clears all eight sequences and all sound assignments, resetting the Drum Machine to a blank state. An inline confirmation ("Clear all? Yes / No") must be acknowledged before the data is erased.

---

## MIDI Learn Reference

Right-click any labelled control to open the MIDI Learn context menu. An orange dot pulses on the target while learning.

    ---
