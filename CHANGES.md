# Changes

Every change, newest first, with date and branch.

## 2027-01-01 · main — Version 1.2.0

- The branches `controllers`, `seq-record` and `stage-takes`: takes, other keyboards, step recording, and what came after. Release notes updated.

## 2027-01-01 · stage-takes — Sequence and Pattern Library: only what is stored

- **GENERATE**, in the Step Sequencer and on the pads of PERFORMANCE, doesn't add to the library any more: **STORE** does. A sequence stored as
  generated has its style and key as name. Those kept before stay, under *Mine · generated*.
- The same in the Drum Machine: **GENERATE** and **VARIATION** don't add to the Pattern Library. *MAKE A VARIATION*, in its window, does as before.

## 2027-01-01 · stage-takes — PERFORMANCE: move the parts, a sound on another part

- EDIT: **◀ MOVE ▶** changes a pad with the one beside it, with its part: MIDI channel, sound, mixer, sequences, stages, takes, drum tracks and split.
- **SOUND TO PART…** in EDIT, and **⧉** on the MAIN page: the sound of a part, as it is now, on another one too. Its sequence and volume stay.

## 2027-01-01 · stage-takes — PERFORMANCE: D for EDIT, FILL in amber, the number of the preset

- **`D`** opens and closes EDIT. **FILL** blinks amber while the fill plays.
- The number of the preset was the one of the last preset loaded, also when NEW or a performance had put another sound: now it is that of the
  preset with that name in the active bank, or **---**, and ▲ ▼ begin from there.

## 2027-01-01 · stage-takes — Modulation Matrix: GAIN and COMP AMOUNT

- Two new **destinations**: **Gain** (±24 dB on AMP GAIN, up to +12 dB) and **Comp Amount** of the preset's compressor. From LFOs, MIDI A–P, wheel,
  aftertouch and SEQ P1–P8, without clicks; also as DEST of the sequence parameters, and in the PRESET FX templates.
- Velocity, Key and envelopes don't move them: they are of the whole part, as the effects.
- Version 1.1.1 and earlier don't know them: a preset that uses them is not for those.

## 2026-12-30 · stage-takes — PERFORMANCE: a take begins with the first note

- **● TAKE** waits for the first note played: the take begins with the bar of that note, without the empty bars before it, also in each stage of
  a pass. The take there was goes on until then. Before, it began at the next bar.

## 2026-12-30 · stage-takes — PERFORMANCE: FILL of the drums

- **FILL**, small, under the **PAN** of the pad of the DRUMS: key **`F`**, MIDI Learn with a right-click (the same control as FILL on the DRUMS page).
- FILL with no fill written (all the demos) did nothing: now it makes a new one each time, also from the DRUMS page and from MIDI.

## 2026-12-30 · stage-takes — PERFORMANCE: the take off, once or in loop from the pad

- On the **preset pad (9–16) that is on**: one touch = **take OFF**, always (orange, still: you play alone); two quick touches = **once** (blinks
  orange); three = **loop** (blinks white). To take turns with the take, on the page and on the Launchkey. From the next change, as the sequences.
- With the take off, one touch switches the part, as before. A part without presets has the same on its own pad.
- The pad of the part says what the take does (*TAKE OFF*, *TAKE 1×*, *TAKE OUT 3*).

## 2026-12-30 · stage-takes — Drum kits: the other GM notes

- The three kits also answer to the GM notes 35, 40, 41, 43, 44, 47, 48, 51 and 57, which were silent: **Tom 2 of SY.CORE Rig** (41) is heard,
  lower than its Tom 1 (45). A kit already loaded or saved keeps its zones: put it on again with **KITS…**.

## 2026-12-30 · stage-takes — MIDI: the clock without START / STOP

- MIDI SETTINGS: **Follow its START / STOP too**, under **MIDI CLOCK FROM**. Off, Z-16 follows the tempo of that device and doesn't start its own
  drums and sequencers when it plays (SY.CORE in the browser, a DAW, a hardware sequencer). On at first, as before. The monitor shows what isn't followed.

## 2026-12-30 · stage-takes — PERFORMANCE: piano roll of the takes, and pads with changes not saved

- **Piano roll** of the take of a stage (menu of the stage, or EDIT): add, move, resize and delete notes, velocity, grid and QUANTIZE, bars, undo.
  The stage plays the changes at once. A scroll bar, and **FOLLOW**: the page turns with what plays. **EXPORT MIDI** and **IMPORT MIDI**, with bend, wheel, pedal and pressure.
- A preset pad (9–16) whose sound was changed and not saved **blinks slowly**, on the page and on the Launchkey.
- The light of MIDI Learn on SOLO: it went out at once.

## 2026-12-30 · stage-takes — PERFORMANCE: a preset pad keeps the changes saved

- A sound changed on a preset pad (9–16) came back as before when the pad was touched again, also after saving the preset and storing the stage:
  the pad has its own copy. Now **saving the preset** and **STORE** put the change on the pad that is on.

## 2026-12-30 · stage-takes — PERFORMANCE: a take for each stage

- **● TAKE**: what is played on the keyboard on the played part is recorded for the stage that is on, and for each one it goes to, in a single
  pass. It comes back with its stage, in loop or once, on the exact sample. Notes, bend, wheel, pedal, pressure and the preset pads.
- **`C`** on the PERFORMANCE page is ● TAKE. The pad of the part shows where the take is, as for the sequences.
- Menu of the stage: take ON / OFF, LOOP / ONCE, Quantize (only in playback), Undo, Delete. MIDI Learn for ● TAKE.
- Saved with the performance and with the session (`MultiSetup::takes`), in the app and in the plugin. Older versions open the file without the takes.
- Code: `core/src/takes.rs`. Plan: `docs/plan/STAGE_TAKES.md`.

## 2026-12-30 · signing-text — The files stay unsigned for now

- SignPath Foundation refused the application: the project is not well known enough yet. README and release notes no longer say that it is
  applying; roles and privacy stay. `RELEASING.md` says what is needed to apply again.

## 2026-12-29 · seq-record — Sequencer: the recording goes on by itself

- Step recording from the keyboard has **AUTO** (on at first): the next step when all the keys are let go.
- The **sustain pedal**, **P**, **REST** or a pad learned with **LEARN REST PAD**: a rest with no key down, a step longer with the keys down.

## 2026-12-29 · controllers — Other MIDI keyboards

- **Keyboard profiles** (app): pads, faders, encoders and buttons of any keyboard play the PERFORMANCE and the rack. Chosen for each input in
  MIDI SETTINGS, with **EDIT** to teach the controls one after the other, **EXPORT** and **IMPORT** (`.json`).
- Ready ones, made from published information and **not tried** on the real keyboards: Arturia KeyLab, M-Audio Oxygen (Pro) and Keystation MK3,
  Nektar Impact LX49+ / LX61+, and Mackie Control for any other.
- Pots wait for the value as the faders do; relative encoders in three ways. The arrows of a keyboard without a display of ours choose the
  performance in the app, which says its name. MIDI Learn comes before the profile.
- Guide: `docs/manual/KEYBOARDS.md`. Code: `src-tauri/src/keyboards.rs`, `src-tauri/keyboards/`.

## 2026-12-29 · main — The site

- The README begins with the address of the site, <https://z16.sycore.app/>, the download and the video.

## 2026-12-29 · code-signing — Code signing policy

- README and release notes have the **Code signing policy** that SignPath Foundation asks for. The files aren't signed yet: the application is still to be sent.
- The README no longer offers a separate license for closed products: the Foundation takes only projects without one.

## 2026-12-29 · main — Version 1.1.1

- What was done after 1.1.0 was published: the encoders on the MIDI controls, the stages, Cloud Harbour. Release notes updated.

## 2026-12-29 · matrix-encoders — Cloud Harbour, a new version of the demo

- With **Phaedra Kalimba** in place of the paper bells, moving from side to side, and new volumes and filters in the stages.

## 2026-12-29 · matrix-encoders — PERFORMANCE: loaded on its stage 1

- A performance that is loaded, from the page, the Launchkey or the setlist, is on its **STAGE 1**, stopped: PLAY begins from there. Without a
  stage 1 nothing is armed, as before, and so when the app starts.

## 2026-12-29 · matrix-encoders — PERFORMANCE: a stage says when its controls were moved

- The button of the stage on blinks slowly also when an **encoder, a pan or a volume** was moved after recalling it, on the page and on the
  Launchkey: before, only when a pad was. STORE keeps the change, a touch goes back.
- With two stages that have the same pads, only the one recalled is lit.

## 2026-12-29 · matrix-encoders — PERFORMANCE: the encoders move the MIDI controls of the matrix

- *Moves* of an encoder has the **MIDI A–P** that the part's Modulation Matrix uses, with what they do, also on the display of the Launchkey.
  They are moved on that part only, are in the stages, and are saved for each part (`MultiSetup::part_macros`): before, a value that a
  controller gave to one part was lost when saving or changing audio device.
- Beside reverb, delay and the mix of the inserts it says when a MIDI control has them: with that at zero, the encoder did nothing.

## 2026-12-29 · listen-recordings — Recordings for the site

- `record_demos` can play any performance of an app folder, by name; `src-tauri/examples/site_audio.rs` makes the MP3 for the site, with the seconds
  and the shape of the sound that its player shows.

## 2026-12-29 · controller-mode — Version 1.1.0, with 26 demo performances

- Seven more in the installation: the five **songs**, **Broken Barometer** and **Night Running**. The others are as they were adjusted by playing them:
  levels, sounds and stages; **Berlin Night Train** has stages now. The factory has 604 sequences and 208 drum patterns. Release notes updated.
- The library of the MP3 (`mp3lame-sys`) goes back to 0.2.0: with 0.2.1 the app could not be linked for Intel Macs.

## 2026-12-29 · controller-mode — Release workflow ready to sign for Windows

- `release.yml` can have app, plugins, uninstaller and setup signed by **SignPath**. It is off until the project is accepted and the repository has its
  settings: `docs/dev/RELEASING.md` says how. `build-windows.ps1` has `-ToSign` and `-Signed`; the plugins have name and version in their properties.

## 2026-12-28 · controller-mode — PERFORMANCE: SOLO

- **SOLO**, beside **< >**: only the part selected is heard, and it goes with the selection (pads 1–8, **< >**, MIDI). The part
  played from the keyboard is always on and heard. The other parts play on in silence, dimmed on the page. The mixer isn't touched and nothing is saved. **`O`** on the keyboard; MIDI Learn with a right-click.

## 2026-12-28 · controller-mode — PERFORMANCE: PAN

- Every pad has its **PAN**, a small dial beside the volume: double-click for the centre, right-click for MIDI Learn. It is in the
  stages too (those stored before leave it as it is). The encoders are free for something else. What was learned before stays as it was.

## 2026-12-28 · controller-mode — PERFORMANCE: a preset doesn't take the ARM of the one before

- On the played part, after a preset saved armed, the other presets of the pads 9–16 stayed armed too, and so were they after saving, loading or turning
  PERFORMANCE on. Now SEQ is armed only with a preset saved armed, which brings its own sequence. Performances saved before are put right when loaded.

## 2026-12-28 · controller-mode — PERFORMANCE: the preset of a pad changed from the display

- In EDIT, on the played part, a touch on a pad 9–16 chooses it (white border) and its sound is in the display. There **▲ ▼**, `Q` / `W` and the name change
  the preset **of the pad**: before, only the part's. The pad touched again, or a free one, opens the list.
- **Ctrl+Z**, or **UNDO** in the bar, takes back the presets changed on the pads, one at a time, with the sound the part had.

## 2026-12-28 · controller-mode — PERFORMANCE: S opens the sequence of a pad

- **S** on the page, in EDIT and in the list of the sequences (also **SEQUENCER (S)**) opens the Step Sequencer on the sequence of the lower pad; on a
  free one, an empty sequence. **S** again comes back, and the changes are kept on the pad: before, they were only on the part.

## 2026-12-28 · controller-mode — PERFORMANCE: ROOT and CHORDS in GENERATE

- The bar of **⇧** has **ROOT**, the note with its octave (`C2`, `D#3`), in place of KEY, and **CHORDS** (OFF, CHORDS, ALT). Before, octave and chords
  could only be changed in the Step Sequencer.

## 2026-12-28 · controller-mode — PERFORMANCE: NEW…, and one order of the pads

- **NEW…** beside SAVE / LOAD…: an **EMPTY** performance (no pads, *Init* on every part; EDIT opens, and the rack keeps its sounds), or one from a
  **template**: Berlin School, Ambient, Drum & Bass, EDM, Techno, in the key and scale chosen. Sounds, mix, encoders and drum patterns come from the
  demos (`packs/Templates.zip`, `more_demos.rs --templates`), the first sequence of each part from GENERATE. It has no name until it is saved. In
  the plugin too.
- **One order for the pads**, of the templates and of the 19 demos: 1 solo, 2 bass, 3 chords, 4 and 5 arpeggios and sequences, 8 drums, each on the
  part with the same number. In the demos only the places changed. Performances already saved or installed stay as they are.
- After loading a performance, the settings and the UNDO of SHIFT + pad are no longer those of the one before.

## 2026-12-28 · controller-mode — Plan for other keyboards

- `docs/plan/OTHER_KEYBOARDS.md`: how other MIDI keyboards will get the controls of the Launchkey. Only the plan, for a later version.

## 2026-12-27 · controller-mode — Demos with any drum kit

- An installation prepares the drum kits that its demo performances use, no longer only the Synth Kit. Merged 1.0.1.

## 2026-12-27 · controller-mode — Buttons that can't be pressed look so

- In the whole app a button that is off now looks off. In MASTER, **SAVE MASTER** and **EXPORT MP3** seemed ready before MAKE THE MASTER, and did
  nothing.

## 2026-12-27 · controller-mode — MASTER: EXPORT MP3

- **EXPORT MP3** writes the master as MP3 (320, 256, 192 or 128 kbps) beside the recording, with LAME (`mp3lame-encoder`, LGPL). No silence is added at
  the ends, and its peaks are measured: if they go over 0 dBTP it is made again, lower. In it title and **ARTIST**, which the page remembers.

## 2026-12-27 · controller-mode — Five demos as songs

- `core/examples/song_demos.rs`: **Gasoline Sunset** (rock), **Postcard Summer** (pop), **Corner Pocket** (funk), **Sunday Dub** (reggae), on the Studio
  Kit, and **Tunnel Nine** (techno). Pads with the same number go round the same chords. Not in the installation yet.

## 2026-12-27 · controller-mode — Recordings of the demos for the site

- `core/examples/record_demos.rs` plays four demos from stage to stage and writes them at -14 LUFS: the *Listen* section of the site.

## 2026-12-27 · controller-mode — The rack follows the performance until it is changed

- With PERFORMANCE off, or ALWAYS, the rack came back with the sounds of the performance it was copied from the first time, also after loading
  another one. Now it takes those of the performance that is on, until something is changed in it; then it keeps its own.
- **COPY TO THE RACK** on the PERFORMANCE page (app): at any time, with a second touch if the rack has something of its own.

## 2026-12-27 · controller-mode — PERFORMANCE: the stages under the faders

- STORE and the **stages** are the last row of the page, as on the Launchkey: between the parts and their encoders they seemed to be of one
  column. Each column of encoders has the **name of its part**.

## 2026-12-27 · controller-mode — An experimental demo

- **Broken Barometer** (`core/examples/experimental_demo.rs`): loops of 5, 7, 11 and 13 steps over 16, bowed metal, glass insects, a radio between
  stations, a bass that slides away; eight stages with a name. Not in the installation yet.

## 2026-12-27 · controller-mode — The Launchkey plays the rack too

- **ALWAYS** in MIDI SETTINGS: with PERFORMANCE off, the Launchkey MK4 plays the rack. Pads for the 16 parts, faders and mutes for eight
  at a time, encoders on the part shown, presets, transport, names on the display; on the DRUMS page patterns and sounds. **PERFORMANCE**
  is as before, and the default.
- The **Function** button of the Launchkey goes from PERFORMANCE to the rack and back: it turns PERFORMANCE on and off, and is pink or blue.
- **Rack and PERFORMANCE have each its own state** (app): sounds, mixer, drums, split, tempo. With ●, or Function, they change over and each is
  found as it was left, also after closing the app (`core/src/two_sides.rs`, `other_side.json`). SAVE from the rack still saves the performance;
  a performance is on when it is loaded.
- **CAT**, beside the preset arrows in the top bar: they, Q / W and the Launchkey go only through presets of the category of the part.
- **E / R**: the sequence of the library before / after on the current part, from every page, as ◀ ▶ of the Step Sequencer.
- ALWAYS turns on by itself the next one:
- **The keys play the part shown**, in MIDI SETTINGS (off at first): any keyboard on MIDI channel 1 plays the part that the page shows, with
  those layered on it. What is held while the part changes, pedal and wheels too, ends where it began. Not with a PERFORMANCE or a split on.
- What the controls do no longer depends on the keyboard: `src-tauri/src/surface.rs` and `core/src/rack_control.rs`; `launchkey.rs` has
  only its messages, lights and displays. The first step towards other keyboards.

## 2026-12-27 · release-1.0.1 — Version 1.0.1

- **MASTER**: in **B · PREVIEW**, on a recording with its peaks near 0 dB, turning up a band of the equalizer turned everything down by as much: the
  band stayed where it was and the rest went down, and **A · ORIGINAL** with it. Now nothing is turned down, and a limiter holds the peaks. The files
  made were right.

## 2026-12-27 · release-1.0.0 — Version 1.0.0

- The first complete version. What is new since 0.9.0 is in the release notes (`.github/release-notes.md`).

## 2026-12-27 · seq-arm-badge — ARM says how the sequencer is

- The **ARM** badges (display, SEQ button, Step Sequencer) show if the sequencer is armed now, and no longer if the preset was saved
  armed: with **A** or SEQ they go on and off. The preset changes only with SAVE.
- On the display the **SEQ line** is there only while the sequencer is armed, also with a sequence that comes from the preset before,
  and has **STAY / FOLLOW** (a click changes it) and the MIDI trigger, if there is one.

## 2026-12-27 · drum-tabs — DRUMS: larger patterns, with a menu

- The **cymbal** of the Synth Kit is much shorter and about 9 dB lower: it was the loudest sound of the kit. That of the Studio Kit even more.
- The patterns A–H have a row of their own, larger, with their names. **Right-click**: a menu as the one of the stages, with name,
  library, copy, empty and MIDI Learn. Fixed: a double click didn't rename them any more.

## 2026-12-27 · drum-kits — Two new drum kits

- **Z16 Studio Kit** (acoustic) and **Z16 Percussion Kit** (surdo, cajon, congas, shaker, cabasa, triangle, claves, agogo…), synthesized
  by modes as the real instruments vibrate (`core/src/drum_voices.rs`), as loud in a pattern as the Synth Kit.
- **KITS…** on the DRUMS page, in the place of SYNTH KIT: which kit, and on which part. The tracks take the names of the sounds.

## 2026-12-27 · drum-library — Pattern Library of the Drum Machine

- Drum patterns are managed as the sequences are: a **library** with yours (`drum_patterns.json`), about 150 of the factory (those of
  the demos), and those of the saved performances and drum presets. Search, category, style, sorting, listening, names, JSON and
  MIDI, in and out (`core/src/drum_library.rs`). GENERATE keeps there what it makes; STORE, **◀ ▶** and LIBRARY… over the grid.
- **VARIATION**: another pattern with the same backbone, how different is up to you, with UNDO; also in the library's window.
- PERFORMANCE, EDIT, DRUMS: **LIBRARY…** puts a pattern on a pad.
- Listening doesn't touch the Drum Machine (`AudioCommand::DrumAudition`). In a MIDI file rolls inside a 16th become ratchets.

## 2026-12-27 · key-follow-hotkey — DRUMS: PLAY for the drums alone

- **+SEQ**, beside TRANSPORT on the DRUMS page: off, its PLAY / STOP are for the drums only and no longer start the armed
  sequences, such as those left by a performance. On by default, as it was; with PERFORMANCE on nothing changes. Saved with
  the drum settings and presets.

## 2026-12-27 · key-follow-hotkey — A and K for the sequencer

- **A** arms the sequencer of the current part, as the SEQ button; not for the parts on the pads of a PERFORMANCE that is on.
- **K** changes the KEY of the sequence of the current part, STAY or FOLLOW, from every page.

## 2026-12-26 · mastering — Guides, and the documents in order

- New guides: **Performance**, **Performance with a Launchkey MK4** (with a drawing of the controls) and **Master**.
- `docs/manual/`: the user manual, that was in the root, and the guides. `docs/dev/`: what is for developers. The
  mockups and the plans of what is done are deleted (they are in the history). The app (**?**) and the release files take the manual from its new place.

## 2026-12-26 · mastering — MASTER in the top bar, SAVE MASTER

- **MASTER** has its button in the top bar (only in the app) and its key, **Shift+F4**: it is of use without PERFORMANCE too. The
  other keys are the same.
- **MAKE THE MASTER** no longer leaves a file at every try: the master is temporary until **SAVE MASTER**, and the name says
  what it is for (*Name - Master Streaming.wav*, *Club*, *CD*, *Custom*).

## 2026-12-26 · mastering — MASTER is a page

- A page and no longer a window: listening and settings of the master on the left, the spectrum as large as there is room for,
  equalizer and compressor under it. Leaving it stops the listening; a master being made goes on.
- **LIVE**: the spectrum of the moment while it plays, of original and master together, over those of the whole piece.
- Pointing at the spectrum no longer moves it: its values have a line of their own, always there.

## 2026-12-26 · mastering — PERFORMANCE panel in order, Q / W for the presets

- How PLAY and STOP begin and end is under **< >**, beside the pads, and no longer in the line of the name, that was cut off by
  it. **CHANGE** and **BAR** are under the filter.
- **Launchkey**: ▲ ▼ beside the encoders load the preset before / after on the selected part, whose sequences stay.
- **Q** / **W** load the preset before / after, as PageUp / PageDown do: on some keyboards those need Fn.

## 2026-12-26 · mastering — MASTER: equalizer and compressor in three bands

- **Equalizer** of six bands on the spectrum: points to drag, or numbers. **AUTO** proposes a light correction, never over 3 dB.
- **Compressor** in three bands (120 Hz, 2.5 kHz) that sets itself on the levels of the recording, and gives each band its level
  back (`core/src/master_tone.rs`).
- **B · PREVIEW**: what they do is heard at once, while they are moved, at the same loudness, without making the file.
- **LIMITER Loud**, the one of *Club*: quicker, for the same loudness it takes away much less (-8 LUFS on a test piece: 9.6 dB
  instead of 14.1). The price is a little distortion of a strong bass; *Clean* is as before.

## 2026-12-26 · mastering — MASTER: A/B, spectrum, exact peaks

- **A/B**: original and master play together, in step, through the output of the app; the change from one to the other is at
  once, and with **SAME LOUDNESS** they are equally loud. REC doesn't take it (`src-tauri/src/compare.rs`).
- **Spectrum** of both, one over the other at the same loudness, with the difference under it and a table by octaves.
- Fixed: the limiter read the true peak up to 0.6 dB low with loud high notes, so a master pushed hard went over its ceiling.
  Now the peaks are measured at eight times the sample rate with a longer filter, and 0.2 dB are left under the ceiling. After a
  peak on its own the gain comes back quicker, so less of it is needed for the same loudness. Masters made before are better made again.

## 2026-12-26 · mastering — MASTER of a recording, and REC for a master

- **MASTER…** beside REC (app only): a recording, or any WAV, FLAC or MP3, brought to a loudness (LUFS, EBU R 128) under a
  true-peak ceiling, in a new WAV beside it; the original is not touched. For streaming, clubs, CD or custom; 16 bit (with
  dither) or 24, and another sample rate if wanted. Loudness, true peak and range are shown before and after.
- The limiter looks 5 ms ahead and is tried on the whole file until the loudness is the one asked for (`core/src/mastering.rs`,
  `src-tauri/src/master.rs`). The file is never held in memory.
- **REC for a master** (in *FOLDER…*, off by default): 32-bit float, before the soft limiter of the outputs, which cuts what is
  over about -1.4 dBFS. The engine and the setlist player give apart what they limit (`EngineRenderer::render_over`).

## 2026-12-26 · main — PERFORMANCE: the stage you are in

- A pad changed after recalling a stage no longer makes the stage look inactive: it blinks slowly, on the page and on the
  Launchkey, until it is recalled again, stored, or the pads are like another stage.

## 2026-12-26 · main — PERFORMANCE: how PLAY and STOP begin and end

- **FADE IN** (0-5 s) for PLAY; **AT MEASURE END** (after 1-8 measures) or **FADE OUT** (0-5 s) for STOP, saved with the performance. STOP pressed again
  stops at once. The parts played from the keyboard are not faded; DAW, MIDI clock and setlist act at once as before.

## 2026-12-26 · main — New Step Sequencer panel, recording from the keyboard

- One top bar: play, EDIT, duplicate, clear, record, trigger, previous / next of the library, STORE, LIBRARY. The library no
  longer has its own panel; MIDI LEARN of the trigger is a click on what is written beside TRIGGER.
- The steps are numbered and can be changed only with **EDIT** on.
- The notes of a step are shown like a VU meter: a segment for each note of the range, lit those that play, only outlined
  those of a muted step.
- The page fits in one screen: tighter panels, and the steps take the height that is left. It scrolls only with the parameter shown.
- STEP panel: the selected step (open by default) and the parameter P1-P8 chosen, each with its icon.
- **RECORD**: play the note or chord of each step, **N** goes to the next. The notes of MIDI CH 1 (or another) sound on the part
  recorded whatever its MIDI IN (`seq_record`, `midi_parser.rs`); if the window is closed meanwhile, the keyboard comes back.

## 2026-12-26 · main — Sequence Library

- The Sequence Session is now a **library**: search, categories, styles, sorting, selection of many, listening, names and
  categories that can be changed. The list for the pads of the PERFORMANCE page has the same sequences, and a category menu.
- **450 factory sequences**: those of the demos, read from the pack inside the program (`factory::sequences`), so also
  installations that exist have them, and nothing made by the user gets among them.
- **MIDI**: export (one file, or a folder with a file each) and import of `.mid` files, with rate, swing and ties found from the
  notes (`midi_file.rs`, `seq_library.rs`). JSON export of what is selected; import of more files at once.
- With 500 sequences only the oldest generated ones make room for new ones; before, the oldest of all were lost.

## 2026-12-25 · main — SAVE on every page

- **SAVE** beside the preset name in the top bar, and **Ctrl+S**: no need to go back to MAIN from VOICE & FILTER, FX, MOD
  MATRIX... It is lit when the preset has changes not saved. In the window Enter saves and Esc closes.
- The `*` of a modified preset is now shown at once in the top bar too.

## 2026-12-25 · main — Version 0.10.1

- All that is below, down to 0.9.0: 0.10.0 was never published. Release notes updated.

## 2026-12-25 · main — The tempo from the top bar

- **BPM** in the top bar can be changed there: a click or the **B** key to write it, the wheel for ±1 (with Shift ±0.1).
  Not with an external clock, nor in the plugin: there it says whose the tempo is.

## 2026-12-25 · main — A key for the Step Sequencer

- **S** opens the Step Sequencer of the current part from every page; once more, it goes back.

## 2026-12-25 · main — The MIDI monitor shows the learned controls

- A CC or note learned for the PERFORMANCE page worked but was not written in the Live MIDI Monitor, as if nothing arrived.
  Now it is, with its value and what it moves.

## 2026-12-25 · main — What starts a sequence, from the MAIN page

- Beside **SEQ** on the display, a button (and the **T** key, from every page) goes through MANUAL, TRANSPORT and KEY for the
  current part. It stops what plays, and keeps the part armed.

## 2026-12-25 · main — Keys for the presets

- **PageUp / PageDown**: previous / next preset of the current part, from every page, within the chosen category. They no
  longer move an encoder of the PERFORMANCE page that has the focus: the arrows do.
- The hints of the two arrows in the top bar were exchanged.

## 2026-12-25 · main — GAIN on the encoders of the performance

- An encoder under the pads can move **GAIN**: the AMP of the part's preset, from -24 to +12 dB, for a part that stays low
  with its volume at the top. As the other encoders, it is kept by the stages and followed by the Launchkey MK4.

## 2026-12-25 · main — Thirty different keys, bells and plucks in the demos

- The keys, the pluck and the bell of the played part were the same three sounds, with other names, in ten demos. Now each
  demo has its own (`core/examples/common/sounds.rs`), and its played part is 3 dB louder. Sequences, stages and drums are
  the same. Performances already saved are not touched: the demos are written only by a new installation.
- `core/examples/sound_banks.rs` makes banks of the thirty sounds and measures how far they are from each other.

## 2026-12-25 · main — Manual: Launchkey with the plugin

- How to use the pads of a Launchkey MK4 on the PERFORMANCE page of the plugin in Ableton Live: a Custom mode and MIDI Learn.

## 2026-12-25 · main — Version 0.10.0

- Performance page, Launchkey MK4, setlist, REC and all that is below, down to 0.9.0. Release notes updated.

## 2026-12-25 · main — Launchkey MK4: Record

- The **Record** button begins and ends REC, as the one on the PERFORMANCE page does; its light says it.

## 2026-12-25 · main — Autofill of each drum pattern in the performance

- PERFORMANCE, EDIT on DRUMS: every pattern on pads 9–16 has its own **AUTOFILL**, on or off and every how many bars, or the
  one of the DRUMS page. Saved with the performance.

## 2026-12-25 · setlist — Silence outside the zones

- A preset that plays samples is silent on the keys and velocities its zones don't cover; the oscillators were heard
  there. A zone whose file is missing still sounds with them.

## 2026-12-25 · setlist — Oscillator controls off with samples

- VOICE & FILTER: when a preset plays samples, the oscillator controls, which do nothing there, are disabled. Their
  values are kept.

## 2026-12-25 · setlist — Shorter names in the top bar, a key for each page

- MAIN, PERFORMANCE, FX, BANKS, OUTPUT BUS and **?** (the manual) in place of the longer names: the buttons no longer
  overlap.
- **F1–F12** open the pages in the order of the bar, **Shift+F1–F3** MIDI, AUDIO and the manual.

## 2026-12-25 · setlist — Setlist

- New page **SETLIST** (app only): MP3, WAV and FLAC tracks one after the other with a crossfade (general and per
  track), each with a performance, a stage and the start of its PLAY. Setlists are saved by name.
- `src-tauri/src/player.rs` (reading, sample rate, mix in the callback) and `setlist.rs`; new library: `symphonia`.
- REC takes the tracks too, or leaves them out.

## 2026-12-25 · setlist — A preset doesn't take the sequence away

- PERFORMANCE on: loading a preset (page or Program Change) on a part with sequences on its pads changes only the
  sound; the sequence in use stays. Elsewhere the preset's sequence comes with it, as before.

## 2026-12-25 · setlist — Launchkey MK4: change performance

- **▲ ▼** beside the pads go through the saved performances, with the name on the display; the one chosen is loaded
  after a moment. Not while playing.

## 2026-12-25 · setlist — Names for the stages

- PERFORM: right-click on a stage gives it a **name**, shown on its button and saved with the performance.

## 2026-12-25 · setlist — REC

- PERFORM (app only): **● REC** records what is heard in a 24-bit stereo WAV; **WITH PLAY** waits for PLAY.
  All the outputs are summed. `src-tauri/src/recorder.rs`.
- The file is called after the performance: name, category, tempo, key and scale. **FOLDER…** opens or changes the
  folder of the recordings (at first *SY.CORE Z-16* in the music folder).

## 2026-12-25 · launchkey — Twelve more demo performances

- Berlin School: **Radio Telescope**, **Autumn Motorway**, **Crystal Observatory**, **Phase Garden**. Drum & bass:
  **Glass Elevator**, **Iron Swarm**, **Jungle Paper**, **Midnight Ferry**. EDM: **Neon Parade**, **Afterglow Avenue**.
  Ambient: **Snow on Antennas**, **Deep Greenhouse**. Nineteen in all at the first start.
- They are in one file, `packs/Demo_Performances.zip` (176 KB in place of 1.8 MB for seven). `core/examples/more_demos.rs`.
- In the demos plucks and bells of the played part no longer jump out: their level follows the peak.

## 2026-12-25 · launchkey — Launchkey MK4: encoders and display

- The eight encoders move the selected part (*Plugin*), or the pan (*Mixer*) or reverb (*Sends*) of the eight pads,
  from where the sound is; *Custom* modes are left alone. The display has names and values.

## 2026-12-24 · launchkey — What a performance is, in the list

- *SAVE / LOAD…*: category, tempo, key and scale, and a description for each performance, written when saving; find and
  category menu. **SAVE SOUNDS IN THE BANK** adds the sounds of the performance to the active bank.
- PERFORM: name, category and key of the performance are in a thin row at the top, with *SAVE / LOAD…*; the text at the bottom is
  gone, and the pads get lower in windows that are not tall.

## 2026-12-24 · launchkey — Five demo performances, one per style

- **Cloud Harbour** (ambient), **Concrete Rain** (drum & bass), **Rust Cathedral** (industrial), **Skyline Lift**
  (EDM), **Soft Circuits** (electronic): each with 24 sequences, eight drum patterns, six sounds for the played part
  and eight stages. Original notes, oscillators and the synthesized kit only.
- `core/examples/style_demos.rs`; the gains are set by measuring every part (`examples/common`).

## 2026-12-24 · launchkey — A second demo performance

- **Still Water Hours**, slow ambient: 24 sequences of different lengths, eight drum patterns hardly there, six
  sounds for the played part and eight stages ready. Installed with the first one, at the first start.
- `core/examples/still_demo.rs`; what the demos share is in `core/examples/common`.

## 2026-12-24 · launchkey — Controllers in the stages, presets for the played part

- A stage keeps the encoders and the volume of every pad too, and brings them back at the change.
- The part on MIDI channel 1 is the one played from the keyboard: its pads 9-16 are presets, changed at once,
  chosen from a list with the category and a filter for it. They
  are saved in the performance (`MultiSetup::perf_presets`) and kept in the stages.

## 2026-12-24 · launchkey — Stages

- PERFORM: eight **stages** keep which parts are on and with which sequences or patterns; one touch brings them
  all back at the next change. STORE + a stage writes it. Saved with the performance; MIDI Learn on each.
- Launchkey MK4: the buttons under the faders are the stages and STORE, with lights; the faders are the volumes of
  the pads and the master, without jumps.
- The selected part's pad is red, on the page and on the keyboard.
- The drum pattern chosen with the transport stopped is shown at once on pads 9-16.

## 2026-12-24 · launchkey — Pads 1-8 only select

- In PERFORM a pad of the upper row selects the part and no longer switches it off: that is done with its
  sequence, on pads 9-16. A part without sequences is still switched by its pad, touched when already selected.
  The same on the screen, from MIDI and on the Launchkey.
- A performance begins with no sequence armed, when it is loaded and when the app starts: they come in from
  pads 9-16. A part put on a pad with a sequence starts off too. DAW projects keep the pads as saved.

## 2026-12-24 · launchkey — Launchkey MK4: the pads of the performance

- App only: while PERFORMANCE is on, the 16 pads of a Launchkey MK4 are those of the page, with their colours,
  and its Play, Stop and Track buttons work the transport and the selection. Nothing to learn; ON / OFF in
  *MIDI SETTINGS*. Knobs and faders are not changed. `src-tauri/src/launchkey.rs`, `core/src/perf_view.rs`.
- Its control port is no longer among the MIDI inputs.

## 2026-12-24 · performance — Sequences of the saved performances

- The list to choose a pad's sequence also has those on the pads of every saved performance, with the
  performance and the sound they were made for, and a menu to see one source only. The same sequence in
  several places is one row. `performance_store::sequences`.

## 2026-12-24 · performance — Demo performance

- **Berlin Night Train**, in the style of the Berlin School: chords, bass, arpeggio (six sequences each), eight
  drum patterns and a lead for the keyboard. Original notes, no samples but the synthesized kit.
- The app starts with it the first time; who has a session already, and the plugin, find it in
  *SAVE / LOAD…*. Deleted, it doesn't come back. `core/src/factory.rs`.
- `core/examples/berlin_demo.rs` composes and measures it, and with `--pack` makes the file in `packs/` from a
  performance saved in the app.

## 2026-12-24 · performance — Several MIDI inputs

- *MIDI SETTINGS* lists the devices: each one can play and control, only control, or be off. Any number
  together; a device unplugged and plugged back in works again by itself, and no note is left hanging.
- MIDI Learn (performance, Drum Machine, SEQ ARM) remembers the device: the same CC of two controllers can
  move two things. Controls learned before answer to any input until they are learned again.
- MIDI Clock and Start / Stop come from one input, chosen there.

## 2026-12-24 · performance — Performance page

- **PERFORM** (`docs/performance_panel.md`): general PLAY, 8 pads for the parts and 8 for the sequences of
  the selected part (patterns for the drums), changes on the next bar, beat, 2 / 4 bars or at once.
- A sequence pad: one touch = in loop, or off; two = a single time, then as it was. Sequences are chosen from a list
  with full names, a drawing of the notes and **▶** to hear them with the part's sound; the Sequence Session window shows the names in full too.
- Under the pads, three encoders for each part (cutoff, resonance, density of its sequence or of the drums, or any of 20
  parameters) and its volume; filter of the selected part, master volume and meter.
- MIDI Learn on pads, buttons, encoders and faders with a right-click menu, also to remove it.
- **SAVE / LOAD…**: performances with a name, with parts, sounds, pads, drums, split and tempo.
- The pads look like those of a hardware controller: rubber lit from below, that goes down when pressed.
- **SHIFT** + pad 9-16 generates a sequence for the part, or a drum pattern, with style, key and length at
  hand and UNDO. In EDIT, a pad of the DRUMS shows its pattern, to look at and correct.
- In EDIT the page shows the MAIN PANEL display of the pad's part.
- The performance's parts follow the transport whatever the TRIGGER of their sequence; presets are not
  changed. A live part whose pad is off ignores the keyboard. `core/src/performance.rs`.
- The general PLAY and MIDI Start begin from the drum pattern selected, also after a restart (it was A).
- MANUAL ↗ is a **?** in windows up to 1340 px wide.

## 2026-12-24 · screenshots-fixes — Plugin: no clock pulse is lost

- With some block sizes a rounding error in the DAW's position could skip clock pulses, and sequencers and
  drums fell behind.

## 2026-12-24 · screenshots-fixes — Plan: Performance view

- `docs/PERFORMANCE_VIEW_PLAN.md`: proposal for a page with a general PLAY and touch pads that bring parts
  in and out in time. Nothing implemented.

## 2026-12-24 · screenshots-fixes — Compressor in PRESET AMP

- A compressor on the whole preset, after the inserts and before gain and limiter: no slot used, off by
  default, saved with the preset. An older version opens these presets and ignores it.

## 2026-12-24 · screenshots-fixes — PRESET FX in columns

- One vertical column per stage, left to right: insert 1, insert 2, master sends 1 and 2, amp and limiter
  last. Everything is visible without scrolling at the default size.

## 2026-12-24 · screenshots-fixes — Compressor

- New insert effect: 4:1, soft knee, stereo-linked, automatic make-up, AMOUNT / ATTACK / RELEASE and a
  gain reduction meter. Existing presets don't change. Presets that use it need this version or later.

## 2026-12-24 · screenshots-fixes — Rename a preset

- **✎** in the preset list. Before, the only way was to save under a new name and delete the old preset.

## 2026-12-24 · screenshots-fixes — Release workflow: Intel Mac

- The macOS app (still universal) is built on GitHub's Intel machines: no Apple Silicon one was free.

## 2026-12-24 · screenshots-fixes — Default window size, intro text

- KEYMAP & ZONES: zone parameters on two lines and, under them, the waveform on the whole width. It is
  drawn from the sample itself (`zone_waveform`, one column per pixel) instead of 128 bars.
- DRUMS: tools and footer fit on one line at the default size.
- Intro, README and manual: the matrix has 24 slots (they said 16); the intro names .SF2 too.

## 2026-12-23 · factory-sounds — Release workflow

- Moving a tag before its release is published replaces the draft instead of adding a second one.

## 2026-12-23 · factory-sounds — BANKS & PRESETS in two tabs, page bar

- **PRESETS**: bank, search and filters, assign / move / copy, list. **BANKS**: list of the banks and
  what acts on them, imports, categories, data folder. The preset list has columns for category, type
  and zones. Larger text. After an import the PRESETS tab opens.
- Importing a sound pack opens a window that asks for the name of the new bank (it was an easily missed
  field); creating one has its own window too.
- The page bar fits down to the smallest window (1180 px): OUTPUT & BUS MATRIX covered MIDI below about
  1270 px, and always in the plugin. The button is now **OUTPUT & BUS**.
- Preset generator: two menu entries no longer name another maker's instrument.

## 2026-12-23 · factory-sounds — Manual: Modulation Matrix lists

- The manual gave 25 sources and 33 destinations; they are 33 and 74. The missing ones are listed.

## 2026-12-23 · factory-sounds — Sounds and drums ready at the first start

- A new installation (app or plugin) starts with the factory pack as a bank, already selected
  (`core/src/factory.rs`; the pack is inside the program). Once: if you delete it, it doesn't come back.
- With no saved session, part 10 holds the **Z16 Synth Kit**, so the Drum Machine sounds at the first
  PLAY; the same for every new plugin instance. No recordings: the kit is synthesized by Z-16.
- The kit's WAV files are written only when they change, so instances don't disturb each other.

## 2026-12-23 · main — Link to the manual

- **User manual** on the intro screen and **MANUAL ↗** in the page bar (app and plugin) open the
  manual of the installed version in the browser.

## 2026-12-23 · plugin-native — Fonts included

- The interface's fonts are in the program (`web/fonts`, SIL Open Font License) instead of downloaded
  from Google at every start: same look offline, no server contacted.

## 2026-12-23 · plugin-native — License: GNU GPL v3 or later

- Copyright (C) 2026 Antonio Nardone, creator and developer.
- `LICENSE`, license section in the README (music made with Z-16 is free of obligations, no closed
  versions, the name is not included), `THIRD-PARTY-NOTICES.txt` with the libraries' licenses
  (`scripts/notices.mjs`), both installed with the programs.

## 2026-12-23 · plugin-native — Windows setup and release workflow

- `installer/`: one Windows setup with app, VST3 and CLAP to choose from (English / Italian), update
  and uninstall that keep sounds and settings, WebView2 installed if missing.
- The plugins no longer need the Visual C++ runtime (on a clean Windows they would not have loaded).
- One GitHub workflow instead of three: Windows setup, macOS and Linux app; a tag makes a draft release.
  The Windows app has ASIO, under the GPL v3. `scripts/version.mjs` keeps one version everywhere.
  See `docs/RELEASING.md`.

## 2026-12-23 · plugin-native — Own names, licenses

- UI, manual, window title and factory presets: "Z-Plane" is now **Morph Filter** / **Morph**, "E-MU"
  is no longer used as a label (`.E4B` alone). The generator and the factory pack no longer use names
  of other makers' instruments (14 presets of the pack renamed, same sounds), e.g. *Rd EP 73*,
  *Reed EP*, *FM Tine*, *SolStrings*, *Concert Grand*. Names inside the saved
  files are unchanged: presets, sessions and DAW projects open as before.
- README: users answer for the samples they load and share; trademarks; how to get the ASIO SDK.
- The Steinberg ASIO SDK is out of the repository (also on `main`): the Windows workflows download it
  from Steinberg, local builds keep it in `src-tauri/vendor/asio_sdk`, ignored by git.

## 2026-12-23 · plugin-native — Preset list refreshed after an import

- Banks & Presets (app and plugin): merging an E4B / SF2, importing several SF2 or saving a preset
  with the page open now updates the list at once; imports also clear the filters.
- E4B / SF2 / SFZ / WAV folder / bank / pack / Multi: a "choose it, then wait while it is read" box
  stays on from the click until the file is loaded, instead of a few seconds of nothing.

## 2026-12-23 · plugin-native — Plugin: presets, banks, imports and files

- The plugin's window now does everything the app's does (`core/src/commands_files.rs`): saving
  presets, banks, categories, packs, zones, SFZ / WAV / E4B / SF2 imports, templates, sequence session,
  drum presets and samples, multis, with native file dialogs. The banks folder is still chosen in the app.
- Macro knobs moved in the page move the host's Macro parameters.
- App and plugin can be open together: bank files are replaced in one step, templates and the sequence
  session are merged when saved (`core/src/shared_file.rs`). An instance never changes the app's bank.

## 2026-12-23 · plugin-native — Plugin window (webview trial)

- The plugin opens the app's page (`web/`) inside the DAW: resizable, scaled to the window, meters and
  playheads live, reloaded when the DAW restores a state.
- `core/src/commands.rs`: the UI's calls on a plugin instance (about 50 commands). Saving presets,
  bank editing and file dialogs still need the app.
- `probe --gui`: opens, resizes, closes (also half-way) and unloads the window.

## 2026-12-23 · plugin-native — Native VST3 / CLAP plugin (no GUI yet)

- Step 2: `plugin/` builds **SY.CORE Z-16** as VST3 and CLAP: 16 parts by MIDI channel, 8 stereo outs
  (or stereo), tempo / transport for sequencers and drum machine, macros A–P as parameters, Program
  Change (CLAP). A new instance starts from the app's last session; the DAW project then keeps parts,
  buses, split, drums and learned controls. Several instances can run together.
- `core/src/host.rs`: rendering on the host's clock, now also used by the Universal Bridge.
- `probe` example: a small CLAP host that plays the built plugin and checks save / restore.
- Fix (app too): after a restart, parts using a sampled bank preset were silent: their sample paths
  are relative to the banks folder and were looked up in the app's folder. Old sessions and
  Multi-Setups are found too; banks still store relative paths.

## 2026-12-23 · plugin-native — Engine extracted to `z16-core`

- Step 1 of the native VST3 / CLAP plugin (`docs/VST_PLUGIN_PLAN.md`): DSP, sequencer, drum machine,
  MIDI parser, presets / banks and importers moved to `core/` (`z16-core`), with no audio device, MIDI
  port or Tauri. The app keeps `cpal`, `midir`, CPU affinity, the UI commands and the bridge.
- New `EngineCore` / `EngineRenderer` (host-driven rendering) and `session.rs`. The rendered audio is
  bit-identical to before (new fingerprint test).
- Fix: debug builds (`tauri dev`) crashed when the engine started (integer overflow in the sequencer
  seed; release builds were not affected, same value now).

## 2026-12-23 · main — OLED filter: ON/OFF, random types, UNDO

- OLED filter header: **ON / OFF** (bypass) and **UNDO** (the preset's filter as loaded or last saved,
  kept by the engine side: `filter_origin`, `channel_filter_origin`).
- **Double-click** on the curve / spectrum: random filter types for Frame A and B.
- A plain click on the curve no longer moves Cutoff / Resonance: drag (over 3 px) to set them.

## 2026-12-22 · main — MIDI page in three tabs

- **MIDI SETTINGS** (input port, clock, activity, monitor), **MIDI CC** (macros, SEQ ARM, DRUM PLAY)
  and **KEYBOARD SPLIT**, full width; the last tab is remembered. The top-bar MON LED opens
  MIDI SETTINGS.

## 2026-12-22 · main — MIDI CC: SEQ ARM and DRUM PLAY

- MIDI page: two new assignable CCs (number, LEARN, ×). **SEQ ARM** arms / disarms the SEQ of the
  parts listening to the CC's MIDI channel; **DRUM PLAY** = Drum Machine PLAY / STOP (same assignment
  as the MIDI Learn on DRUMS). Saved in `drum_learn.json`, included in EXPORT CC .JSON.
- Fix: a learned drum CC sent by a knob / fader triggered on every value ≥ 64; now once per press.
- Tests added for the MIDI parser.

## 2026-12-22 · main — Categories and styles in alphabetical order

- Preset categories (Preset Generator, SAVE dialog, bank assign list, Category Manager), sequencer
  styles (the bass ones stay together under `Bass · …`) and drum machine styles are listed A–Z.

## 2026-12-22 · main — Matrix templates add to the existing cords

- Applying a Modulation Matrix template (**ADD TO CH**) now adds its cords to the free slots instead
  of replacing the matrix: cord-to-cord targets are remapped, identical cords are not doubled, and
  nothing is added when the free slots are not enough. CLEAR MATRIX first = the old replace.

## 2026-12-22 · main — Templates: OVERWRITE

- PRESET FX and Modulation Matrix templates: **OVERWRITE** replaces the selected template with the
  current settings (second click confirms; name and DEFAULT mark kept). SAVE CURRENT on an existing
  name now asks for the same confirmation instead of overwriting silently.
- The template last applied / saved on the part is preselected when the window opens (until another
  preset is loaded or the app restarts).

## 2026-12-22 · main — Drum Machine: PLAY drives the transport

- With **TRANSPORT** on, the sync is two-way: the drum PLAY / STOP (button, MIDI Learn, STOP@END at
  the bar end) also starts / stops the parts' sequencers in Transport trigger mode (SEQ armed),
  from step 1 on the drums' downbeat. MIDI Start / Stop and the DAW still drive both.

## 2026-12-22 · main — Drum Machine: TIE, usable track volume

- Per-step **TIE** (`DmStep.tie`, 16ths, shown in beats ¼–4): the note is held that long (last
  ratchet hit); a new hit of the same part / note cuts the held one first (choke). Popover slider,
  a hold bar over the tied steps in the grid, step tooltips. Test added.
- Track **volume** was squeezed to a few pixels: fixed-width thin slider with fill, % readout,
  mouse wheel ±2 %, double-click = 85 %; track controls column widened.

## 2026-12-22 · main — Drum Machine: GROOVE / HUMANIZE

- Generation now humanizes musically (`dmHumanize`): metric velocity dynamics (hats alternate
  more), backbeat push, per-track phrasing walk, style jitter; accents on downbeats / backbeats and
  rare syncopated hat accents (max 4 per bar); in COMPLEX, ghost notes placed where a drummer plays
  them (snare around the backbeat and on the "a", hat ghosts in 8th-note gaps, rare kick ghosts),
  density by style.
- **GROOVE** amount (0–100 %, `DrumConfig.humanize`, saved) and a **HUMANIZE** button for the shown
  pattern / fill. SIMPLE gets velocity and accents (no ghosts); EUCLIDEAN gets velocity and accents.

## 2026-12-22 · main — DRUM MACHINE (workstation)

- New **DRUMS** page: 11 tracks x 16 steps (velocity, accent, ratchet 1–4, per-track length /
  polymetry), 8 patterns A–H (quantized switch with SYNC RETRIG, names, copy / clear / init),
  CHAIN (8 slots), FILL (NOW / BAR, edit, 6 archetypes, save range to pattern), AUTOFILL every N
  bars (new fill each time), STOP@END (+FILL), REPEAT ÷2/÷3/÷4, SWING, MASTER, TRANSP,
  mute / solo / volume, velocity randomize, preview.
- Sound: each track plays a note on a part (default part 10, GM map). **SYNTH KIT** renders the
  procedural Z16 Synth Kit (11 one-shots -> WAV in `kits/`, one key zone per track); **⤓** loads a
  sample per track as a key zone.
- Engine: `drum_machine.rs` (config, allocation-free sample-accurate runtime on the internal / MIDI
  clock, fill generator, follows MIDI Start / Stop and the DAW transport); commands
  `SetDrumPlay` (old box to a GC thread), `DrumTransport/Toggle/StopAtEnd/Fill/Select/RepeatHold`;
  telemetry for the playhead.
- `drum_kit.rs`: synth kit rendering, MIDI file (SMF 0/1) import quantized to 16ths (up to 8 bars).
- Generators in the UI: 20 styles (Simple / Complex with family enrichment), Euclidean (Bjorklund,
  per-track variation, REGEN).
- Presets (`drum_presets/`), autosave (`drum_machine.json`), MIDI Learn of PLAY, FILL, REPEAT
  (hold) and tabs A–H (`drum_learn.json`).
- Fix: a new audio renderer (device change, DAW bridge attach) started with the default
  KEYBOARD SPLIT; it now restores the last split (and the Drum Machine).
- Docs: `docs/DRUM_MACHINE.md` rewritten for Z-16 (the original brief kept as
  `docs/DRUM_MACHINE_SPEC.md`), MANUAL section 13b. 10 new Rust tests.

## 2026-12-22 · main — MIDI: KEYBOARD SPLIT

- New **KEYBOARD SPLIT** panel on the MIDI page: up to 3 note ranges of one keyboard MIDI channel,
  each to one or more parts (ranges may overlap). The keyboard channel's notes go through the
  splits; its other messages reach every split's parts; other channels unchanged.
- Per-split **LATCH**: FIFO / BLOCK, HOLD 1–5, LATCH off releases; **MIDI Learn** of a CC that
  toggles it (rising edge >= 64). LATCH state and CCs shown live (telemetry), MIDI Monitor logs.
- Saved in `keyboard_split.json` (restored at launch); **EXPORT / IMPORT** `.json`.
- Engine: `keyboard_split.rs` (config + allocation-free LATCH runtime), commands
  `SetKeyboardSplit` / `SplitNoteOn` / `SplitNoteOff` / `SplitLatch`; parser routes the keyboard
  channel and the LATCH CCs. Tauri: `split_get/set/latch/arm_learn/export_dialog/import_dialog`.
- 5 new tests (ranges, layers, FIFO, BLOCK + HOLD cap, old JSON defaults).

## 2026-12-22 · main — Preset Generator: ORGAN and DRUM/PERC categories

- **Organ**: drawbar layout (OSC A 8' Sine / Square, OSC B sine at +12 / +19 / +24 st, SUB 16'),
  narrow WIDTH, gate envelopes (2 ms attack = key click, full sustain, short release), LFO 1 ->
  Pitch vibrato ~10 ct at 6–7 Hz, low resonance 12 dB LP12 / Ladder -> Peak Tilt, organ FX pools.
- **Drum/Perc** (same name as the bank category): tone (Sine kick / tom, ENV 3 -> Pitch drop),
  noise (hats / snares through HP24 / BP12), metal (inharmonic FM); one-shot envelopes scaled by
  ENV LENGTH, ENV 2 -> cutoff, dry sends; the preset name follows the sound (Kick, Hat, Cowbell...).

## 2026-12-22 · main — Preset Generator: LADDER 24 in Z-PLANE MORPH FOCUS

- New focus **Analog Ladder 24**: frame A = LADDER 24, B = ladder or a touch of LP12 / Peak Tilt
  (morph kept on the ladder side), resonance +0.15 (the ladder compresses it).
- **Auto** now uses the ladder too: Bass / Dark (2 in 3), Acid (1 in 2), Warm / Vintage (mostly),
  other sounds (1 in 3). RANDOMIZE can pick the ladder focus.

## 2026-12-22 · main — Synth: 4-point PolyBLEP (less aliasing on high notes)

- Saw, Square / PWM and the saw of `Sub` use a 4-point PolyBLEP (`poly_blep4`, integrated cubic
  B-spline residual, 2 samples on each side of the edge) instead of the 2-point one. Alias power
  of a 2.5 kHz saw (folded harmonics 10–19) drops below 25 % of before (test); the fundamental is
  unchanged (< 0.5 dB). Slight roll-off of the top octave of the edge spectrum (~-1 dB at sr/8).
  Above sr/4 it falls back to 2-point. Same cost class, no oversampling.
- Narrow PW is clamped so the two edges' 4-sample corrections do not overlap.
- 2 new tests (edge values / continuity, alias reduction vs 2-point).

## 2026-12-22 · main — UI: filter header, default PRESET FX template, LOAD MULTI in the mixer

- VOICE & FILTER: the graph header is now **FILTER WAVEFORM** with only the effective cutoff
  (the 6 / 12-pole readout is in the POLES selector); no wrapping, no page scroll.
- PRESET FX **TEMPLATES**: **SET DEFAULT** / UNSET DEFAULT (one default, `is_default` in
  `templates.json`, kept when the template is overwritten). The PRESET GENERATOR applies the
  default template (FX + FX controllers) to every generated preset. Shared helper
  `applyFxTemplateToProgram` (APPLY uses it too).
- MIXER: **LOAD MULTI** next to SAVE MULTI (same loader as AUDIO > LOAD MULTI-SETUP).

## 2026-12-22 · main — Synth: oscillator stereo WIDTH

- OSC A / OSC B were always split 90 / 10 left / right: with OSC B on its own wave or semitones the
  two oscillators sounded like two separate instruments, one per side. New **WIDTH**
  (`SynthConfig.stereo_width`): 0 = both in the center (unison), 1 = the old split.
- Default / older presets: 1 (unchanged; keeps same-wave detune free of tremolo, test pinned).
  In the UI, giving OSC B its own wave or semitones on a 100 % patch sets WIDTH to 25 %.
  Generator: 15–40 % on Saw + Pulse layers.
- OSC encoders in KNOBS mode: 2 rows of 5.

## 2026-12-22 · main — Synth: independent OSC B + PWM

- **OSC B** gets its own waveform (`= A` / Saw / Square / Sine; applies when OSC A is Saw, Square or
  Sine), **B LEVEL** (0–100 %) and **B SEMI** (−24..+24 st, on top of DETUNE).
- **PW** pulse width for the Square oscillators (5–95 %, DC-free, band-limited edges kept apart on
  high notes). New mod destinations **Synth Pulse Width** (±45 %, LFO → PWM) and **Synth OSC B Level**.
- Older presets load as before (OSC B = A, level 100 %, 0 st, PW 50 %: identical Square).
- UI: OSC A / OSC B selectors side by side; OSC sliders in one 3-column grid (SUB NOISE DRIFT /
  DETUNE FM AMT FM RATIO / PW B LEVEL B SEMI), so the panel does not grow. The preset generator
  sometimes layers Saw + Pulse on pads / strings / leads.
- 4 new tests (PW 50 % = old Square, no DC on narrow pulses, old-preset defaults, OSC B rules).

## 2026-12-21 · main — Voice page: SLIDE row under the Z-Plane graph

- VOICE / SLIDE MODE / CURVE and the SLIDE control moved from the OSC panel to one row under
  the Z-Plane graph, so the Voice & Filter page fits without scrolling. SLIDE stays a compact
  knob in KNOBS mode. Same controls and IDs, no behavior change.

## 2026-12-21 · main — Synth: ANALOG DRIFT

- New OSC control **DRIFT** (`SynthConfig.analog_drift`, 0..1): per voice, each oscillator's
  pitch wanders on smoothed random targets (0.2–0.6 s, up to ±6 ct, A and B independent), a
  per-note tuning tolerance (±3 ct), and a per-voice cutoff offset (±0.15 oct, voice-card spread).
  Sub and FM follow osc A. Internal synth only (not samples). Updated at control rate, no extra
  per-sample cost.
- Presets without the field load with 0 (sound unchanged); `SynthConfig::default()` (new
  sounds, factory presets) = 0.25; the preset generator picks 0.1–0.7 by mood / category.
- 2 new tests (off at 0, bounded wander, A/B independent).

## 2026-12-21 · main — Filter: LADDER 24 (analog ladder, ZDF)

- New filter model **LADDER 24** (`FilterModel::Ladder`): 4-pole transistor ladder, zero-delay
  feedback (TPT), `tanh` inside the feedback loop. High resonance compresses and blooms instead
  of the linear biquad "whistle", and self-oscillates at the top, bounded. Half the bass loss is
  given back. Cutoff and resonance ramp per sample (no 32-sample steps), 2x oversampled.
- POLES 6 = 2-pole tap (12 dB/oct); DRIVE = input saturation. Morph to / from any Z-Plane frame
  crossfades the two filters. Existing presets are unchanged.
- UI: in the A/B frame list, with its own curve in the filter graph. 5 new tests (slope, 12 dB
  tap, resonance peak, bounded self-oscillation, morph).

## 2026-12-21 · main — Universal Bridge: Macro A–P scoped to a MIDI channel

- Plugin Macro A–P reached all 16 channels. New plugin parameter **Macro CH** (All / CH 1–16):
  *CH n* sends the macros only to the parts MIDI channel n reaches. Default All (as before).
- IPC: the reserved `Request` word is now `param_channel` (0 = all). Layout unchanged, still v2.
- MIDI Monitor now logs plugin macro changes (`DAW  Plugin Macro A = 64 -> MIDI A (CH 6 / all CH)`),
  once per 7-bit value step. Note: Live device parameters carry no MIDI channel; for per-track
  macros use the MIDI track's clip envelope *MIDI Ctrl → CC 20–35* (default CCs of MIDI A–P).

## 2026-12-21 · main — Universal Bridge: Macro A–P parameters, Multi-Out default, MIDI IN paused

Feedback from the first test in Ableton Live:
- Plugin parameters **Macro A … Macro P** (automatable / MIDI-mappable in the DAW) → Z-16 macros
  MIDI A–P on all parts. Only moved parameters are sent, so Z-16 keeps its values until then.
  Protocol **v2**: `Request.params[16]` + `params_changed` mask (a v1 app is refused).
- **Multi-Out 16** is now the default layout (Live has no layout choice): Out 1-2 + 7 stereo aux
  ports, picked on other tracks with *Audio From → bridge track → Out 3-4 …*.
- While the DAW is attached, Z-16 **ignores its hardware MIDI IN** (a keyboard reaching both Z-16
  and Live could play twice, on its own channel as well as the routed one); it resumes on detach without
  reselecting the port. MIDI Monitor logs the pause / resume.
- Docs (`bridge/README.md`): Ableton Live multitimbral setup. Set the bridge track's Monitor to Off,
  otherwise Live also feeds that track's input to the plugin on CH 1 (confirmed in test).

## 2026-12-21 · main — Universal Bridge plugin (VST3 / CLAP) + Z-16 integration

- New self-contained workspace `bridge/`: **Universal Bridge**, one VST3 + CLAP plugin (nice-plug)
  built once and shipped with any standalone app. The plugin sends host MIDI, transport and
  optional audio in over shared memory; the app renders each block **synchronously** (zero added
  latency, offline bounce works). Layouts: Stereo, Multi-Out 16, Stereo In/Out.
  Build: `cd bridge && cargo xtask bundle universal-bridge --release`.
- `bridge/ipc` (`ubridge-ipc`): versioned `#[repr(C)]` protocol, app registry (16 slots, dead
  pids reclaimed), app side `BridgeServer` + `BridgeHandler`, plugin side `Connection`.
  Windows named mappings + events, Linux futex, macOS polling. Example `probe` acts as a host.
  Docs: `bridge/README.md`.
- Z-16 registers as `sycore-z16` (16 outputs) at start-up (`daw_bridge.rs`). On attach the own
  audio stream closes and the engine renders on the DAW's clock; on detach (or host crash) the
  last device reopens. Device changes made while attached are stored and applied on detach.
- DAW MIDI goes through the same parser as MIDI IN (`MidiParser`, extracted from the midir
  callback in `midi_router.rs`) and is sample-accurate: each block is split at every event.
  Host tempo → BPM; host play/stop → MIDI Start/Stop + Clock (24 PPQN) for the sequencers.
- Tests: `ubridge-ipc` round trip (events, transport, busy, detach, reconnect),
  `daw_bridge::tests::clock_pulses_land_on_24ths_of_a_beat`.

## 2026-12-21 · main — Local `--features asio` build uses the vendored SDK

- `src-tauri/.cargo/config.toml` sets `CPAL_ASIO_DIR` to `vendor/asio_sdk`, so asio-sys no
  longer downloads its own SDK into `%TEMP%`.
- Vendored SDK: root-relative includes (`host/…`, `common/…`, `host/pc/…`) reduced to bare
  file names, because asio-sys only puts `host`, `common` and `host/pc` on the include path
  (fixes `C1083: Cannot open include file: 'host/pc/asiolist.h'`). CI's `CL=/I…` workaround is
  no longer required but harmless.
  
> **Local prerequisite: LLVM (`libclang.dll`) for bindgen, e.g. `winget install LLVM.LLVM`**.

## 2026-12-20 · main — MIDI A..P per channel; Master FX 1 = Reverb, FX 2 = Chorus/Delay

- Fix: a CC mapped to a `MIDI A–P` macro moved that macro on **every** part (one global value
  per letter), e.g. `MIDI K → Master FX 2` sent on CH 1 also changed CH 2. Each part now has its
  own macro values (`ChannelCtrl::macros`); `SetMacroValue` carries a part mask: a CC reaches
  only the parts listening to its MIDI channel (like the other CCs), the UI knobs and Multi-Setups
  reach all parts. MIDI Learn stays global (letter ↔ CC#).
- Master FX swapped: **FX 1 (send A) = Algorithmic Reverb**, **FX 2 (send B) = Chorus + Delay**.
  Default sends 18 % / 12 %. Bus settings renamed by effect (`rev_*`, `dly_*`) with serde
  aliases for the old `aux_a_*` / `aux_b_*` names; UI labels, bus page (reverb first), mixer
  send presets and SF2 import (reverb → FX 1, chorus → FX 2) updated.
- Migration: banks and Multi-Setups carry `fx_layout`; files without it (layout 0) swap their
  sends and the `AuxA/BSend(Scale)` cords on load, so old presets sound the same. Factory
  presets and built-in templates swapped accordingly. Single-preset `.json` files have no marker
  and are read as the new layout.
- Tests: `fx_layout_tests::old_bank_sends_follow_their_effect`,
  `fx_layout_tests::old_bus_config_names_map_to_their_effect`.

## 2026-12-20 · main — Fix: image leaning right (Master FX 1)

- Every sound leaned slightly right, even with no preset FX: each preset sends 12 % to
  Master FX 1 by default, and its delay had the right tap at 75 % of the left time, so the first
  echo hit the right side ~87 ms earlier (precedence effect) and the right got +0.3 dB.
  Now both sides use the same base time; width comes from the opposite-phase chorus modulation
  and the cross feedback. Measured on a centered burst: L/R −0.03 dB (was −0.29), first echoes
  within 2 ms (was 87 ms). Master FX 2 (reverb) was already balanced (−0.02 dB).
- Test: `aux_balance_tests::master_fx_keep_a_centered_sound_centered`.
- Not changed: the preset insert **Delay** still uses the 1 : 0.75 L/R times (ping-pong
  character), which leans right the same way when used.

## 2026-12-19 · main — Mod matrix: SLIDE time destination

- New destination `SlideTime` ("Slide Time (0..5 s)"): offset on the SLIDE knob curve
  (±100 % = OFF..5 s), so presets with SLIDE OFF can glide through a cord. Evaluated at note-on
  (decides whether the note glides: Velocity / Key / macros / wheel / aftertouch / SEQ) and per
  voice while gliding (LFOs, envelopes, wheel change the speed). CC 65 Off still wins.
- Available in CLASSIC, PATCH BAY and PIN MATRIX; mod dot on the SLIDE knob.
- Test: `slide_time_cord_enables_and_scales_slide`.

## 2026-12-19 · main — Docs: VST3 / CLAP plugin plan

- `docs/VST_PLUGIN_PLAN.md`: plan to ship the engine as a VST3 / CLAP plugin with nice-plug
  (NIH-plug successor): framework notes and licensing, `z16-core` workspace split, minimal
  plugin, host integration, egui GUI, real-time constraints. Planning only, no code changes.

## 2026-12-19 · main — MOD MATRIX: PIN MATRIX view

- New PIN MATRIX view (`web/pin_matrix.js`) next to PATCH BAY and CLASSIC: sources × destinations
  grid (S/D codes, cord-to-cord `C01…` columns), pin size = depth, hollow = negative. Click
  crossing = patch, click = select, double-click = unpatch, drag / wheel / footer slider =
  depth, 0 / invert / unpatch buttons, SHOW USED / ALL; cascade removal of cords targeting a
  removed cord.
- Header buttons PATCH BAY / PIN MATRIX / CLASSIC on both MOD MATRIX pages; visual mode kept in
  localStorage. Patch bay and pin matrix share one edit path (`applyVisualMatrix`) and the
  catalog (`window.Z16ModCatalog` exported by `patch_matrix.js`).

## 2026-12-19 · main — Bank manager: preset source filter

- New SOURCE dropdown next to the category filter: All / Synth / E4B / SF2 / SFZ / WAV (only
  sources present in the bank, with counts); colored source tag on each preset row.
- `ChannelProgram.source` (saved with the preset) set by the E4B, SF2, SFZ and WAV-folder
  importers and the factory presets; older presets derive it from `#S` sample references /
  import category (`preset_source_kind`, mirrored in JS for browser mode).
- `PresetSummary.source` sent to the UI. Test: `source_kind_tests`.

## 2026-12-19 · main — Sound packs (.z16)

- Bank manager: **CREATE PACK** builds a `.z16` (zip: `manifest.json` + `bank.x3bank.json` +
  `bank_samples/`) from the active bank, with pack name / author / description; all samples
  collected (E4B/SF2 rendered to WAV), missing ones counted in the toast.
- **IMPORT PACK** reads the manifest first, then imports as a new bank with an editable name
  (amber warning + ` (2)` suffix when taken); samples copied to `banks/<id>_samples/`, unknown
  categories added. Zip-slip safe extraction to a temp folder.
- New `zip_writer.rs` (deflate/stored, CRC32, no new dependency); Tauri commands
  `bank_pack_export_dialog`, `bank_pack_pick_dialog`, `bank_pack_import`.
- Sample collection no longer overwrites two different samples with the same file name
  (numeric suffix).
- Tests: zip writer round trip, pack export → import with rename, archive path safety.

## 2026-12-18 · main — OLED: SPECTRUM & HARMONICS view

- SPECTRUM button in the OLED filter display header: the canvas shows the preset's spectrum +
  harmonics 1–32 (offline engine render, `channel_analyze`, same note as PRESET GEN) instead
  of the Z-Plane curve; header shows note / f0 / centroid. Re-analysis debounced (350 ms) and
  only when synth / filter / envs / LFOs / matrix / FX / zones change. AMP ENV preview still
  overrides it while ENV knobs move. Cutoff/res drag disabled in this view; state kept in
  localStorage.
- Spectrum drawing shared between PRESET GEN and the OLED (`paintSpectrum`).

## 2026-12-18 · main — EXPORT LIST: Program Change list format

- EXPORT LIST (bank manager) now writes, per preset,
  `{ "category", "no", "name", "msb", "lsb", "bank", "program" }` instead of
  `{ pc, name, category }`: `no` = progressive number in the bank (1..N), `bank` = page of
  128 (0-based), `program` = Program Change as numbered on hardware (1..128 = MIDI value + 1),
  `msb` / `lsb` = raw Bank Select CC#0 / CC#32 values to send first (MSB = bank, LSB 0;
  14-bit split only past bank 127). Same rows in the browser preview export. Unit test
  `compact_list_tests`.

## 2026-12-18 · main — SEQ button follows the preset; OLED shows the preset's sequence

- Loading a preset (bank list, .json, MIDI Program Change) now sets the SEQ button exactly as
  saved: armed only if the preset was saved armed, otherwise disarmed (before: left as it was).
- New preset field `seq_inherited` (serde default false): true when the loaded preset had no
  sequence of its own and the previous one was kept; cleared by sequence edits / GENERATE and
  on save.
- OLED: under the category a SEQ line (step icon + `SEQ` + length, `ARM` badge if saved
  armed) when the preset carries its own step sequence.
- Removed stray text accidentally typed into `index.html` (`stopBrowserDrone();il pulsa`),
  which broke the whole script.

## 2026-12-18 · main — Preset remembers SEQ armed; MOD table moved into MOD MATRIX (CLASSIC)

- New preset field `seq_armed` (serde default false, old presets load unchanged): set on save
  (bank SAVE, COPY, export .json) from the channel's SEQ button state. Loading the preset
  (bank list, .json, MIDI Program Change) arms SEQ again (`apply_loaded_preset`); a preset
  saved without it leaves SEQ as it is.
- SEQ display: `ARM` badge next to SEQ ▸ on the main panel rail and `PRESET SEQ ARMED` in
  the Step Sequencer header when the current preset carries the armed state (shown even if
  SEQ is currently off).
- Nav button MOD removed: the table view is now CLASSIC inside MOD MATRIX (with
  ◀ PATCH BAY to return; MOD MATRIX stays highlighted). Main-panel MATRIX button and
  PRESET FX "OPEN MOD MATRIX" now open the patch bay.

## 2026-12-18 · main — MOD MATRIX patch bay writes data; BANKS & PRESETS as a page view

- Patch bay (`web/patch_matrix.js`, MOD MATRIX page): edits never reached the preset / engine —
  the glue script ran outside the main script and could not see `rackState` / `selectedCh`, so
  `onChange` always returned early. Now wired inside the main script (`initPatchBay`,
  `setModSlot`, `syncPatchBay`): every cable / amount / remove goes to the program,
  `channel_set_mod_slot` and the MOD table rows; table edits, CLEAR, example patch, templates
  and channel change refresh the bay.
- Patch bay destinations used wrong ids `SynthSubLevel` / `SynthNoiseLevel` (engine: `SynthSub` /
  `SynthNoise`); sources and destinations now come from the app's MOD_SOURCES / MOD_DESTS
  (adds LFO rate scale / delay and envelope destinations).
- BANKS & PRESETS is now a page view (nav button, OLED chip, mixer CH open) instead of a modal;
  loading a preset or starting an import keeps the view open; BACK returns to the previous page;
  changing CH while on the view retargets it.

## 2026-12-18 · main — Modulation Matrix: 24 cords in 3 columns with encoders

- MOD_SLOTS 16 -> 24, cord-to-cord destinations Coord 17-24. Presets / banks / templates
  saved with 16 cords load into 24 (extra slots empty; `de_mod_matrix`); longer lists cut.
  E4B: all 20 EOS cords now fit. Unit test for the 16 -> 24 loading.
- MODULATION MATRIX page: 3 columns of 8 cords; AMOUNT on an encoder (drag, Shift fine,
  wheel, double-click 0) instead of a slider. Templates hold the 24 cords.

## 2026-12-18 · main — PRESET FX and Modulation Matrix templates

- TEMPLATES… on PRESET FX and on MODULATION MATRIX: save the current settings under a user
  name (same name = update), apply to the current part's preset (button or double-click),
  delete (confirm). Kept in `templates.json` (commands `templates_load`, `templates_save`).
- PRESET FX template: Master FX sends, both insert slots, AMP & LIMITER and the controller
  cords on the FX destinations (scale and additive); applying replaces the preset's FX and
  FX cords, the other cords stay (a full matrix is reported).
- Matrix template: the 16 cords (cord-to-cord included); applying replaces the matrix.

## 2026-12-18 · main — PRESET FX controllers scale the base level

- The controllers of the Master FX 1 / 2 sends and of the insert FX mixes now SCALE the
  preset's base level instead of adding to it: AMOUNT +100% -> controller 0 = no effect,
  max = BASE; +50% -> at 0 half the BASE; negative = inverted. Before, effective = BASE +
  controller x AMOUNT, so an FX could not be brought to zero with the controller unless the
  BASE was 0 (and a negative AMOUNT worked backwards).
- New matrix destinations AuxASendScale, AuxBSendScale, InsertFx1MixScale,
  InsertFx2MixScale (factors multiply; LFOs taken over their full swing); the additive ones
  remain in the matrix. Rows still holding an additive cord show "ADD (old)" and are
  converted when edited. LIVE EFFECTIVE SEND computes BASE x CONTROLLER.
- Generator and preview presets: MIDI K / L (sends) and MIDI E / F (insert mixes) as scale
  cords at +100% (with K / L at 0 a generated preset is dry). Unit test for the scale math.

## 2026-12-17 · main — Favorite star on the main panel

- OLED: ☆ / ★ next to the preset name shows whether the part's preset is a favorite in the
  active bank and toggles it (`bank_toggle_favorite`); found by index, else by name; dimmed
  with an explanation when the preset isn't in the active bank. Kept in sync with the
  stars of the Bank & Preset Manager.

## 2026-12-17 · main — Sequencer: clickable headers, P1–P8 window, session navigation

- STEP editor and PARAMETER LANE open / close by clicking anywhere on their header (bigger
  arrow, hover highlight); the header's own controls (lane selector) keep working.
- STEP PARAMETERS P1–P8 in a window (bar click or SET P1–P8…), 4 x 2 cards; REGEN Pn
  regenerates one parameter alone (ticked or not) and shows it in the lane; REGENERATE
  TICKED for all ticked; the closed bar summarises the active Ps and their destinations.
- SEQUENCE SESSION: ◀ / ▶ load the previous / next sequence of the session on the part, with
  position and name; EXPORT / IMPORT of the whole session (.json; duplicates skipped on
  import; commands `seq_session_export`, `seq_session_import`); session limit 100 -> 500.
  OPEN SESSION… unchanged.

## 2026-12-17 · main — Added Modulation Generation
- Preset Gen: added to generation `virus_hypersaw, virus_acid, emu_vocal, emu_comb` in `index.html`

## 2026-12-17 · main — Move / copy presets to another bank

- Bank & Preset Manager: target bank selector + MOVE / COPY for the selected presets
  (multi-selection as for ASSIGN CAT). Name clashes in the target get " (2)", " (3)"...;
  favorites follow moved presets; sample paths stay valid (relative to the banks folder,
  made absolute if the two banks are in different folders). Works in the browser preview
  too.
- `BankManager::transfer_presets`, command `bank_transfer_presets`; unit test (move with a
  name clash and a favorite, copy, same-bank and out-of-range errors).

## 2026-12-17 · main — Batch import of .sf2 and .zip

- BATCH .SF2 / .ZIP (KEYMAP & ZONES, Bank & Preset Manager): several .sf2 and / or .zip
  files at once; every .sf2 inside the zips is extracted to a temp folder (removed
  afterwards). One bank per .sf2 or all into one new bank; all presets merged with samples
  extracted to WAV; progress per file / preset; summary with presets, banks, failures.
- `zip_reader.rs`: minimal zip reader (stored + deflate via flate2, already in the
  dependency tree; ZIP64 / encrypted reported as errors). Commands `sf2_pick_files`,
  `sf2_import_files`.
- Tests: zip round trip (stored + deflated), and a zip holding the choir .sf2 twice plus
  junk: both extracted and parsed, junk skipped.

## 2026-12-17 · main — SoundFont 2 (.sf2) import

- IMPORT .SF2 (KEYMAP & ZONES, Bank & Preset Manager): `sf2_importer.rs` parses RIFF sfbk
  (INFO, smpl, pdta hydra) into the same bank model as .E4B, so the bank browser,
  load-to-channel and MERGE TO BANK (WAV extraction) work unchanged; samples referenced as
  `<file>.sf2#S<id>` are reloaded from the .sf2 like E4B ones.
- Zones: instrument generators layered with the preset's (additive), key / velocity ranges
  intersected, root key / overriding root, coarse / fine tune + pitch correction,
  attenuation, pan, sample start and loop offsets, sample modes; linked L/R samples merged
  into one stereo buffer.
- Articulation from the zone playing middle C: volume env -> ENV 1, mod env -> ENV 2 / ENV 3,
  filter -> LP12 CLSC (cutoff / Q), mod LFO -> LFO 1, vibrato LFO -> LFO 2 with their pitch /
  filter / volume routings, chorus / reverb sends. SF2 default modulators: velocity ->
  cutoff (a file's own velocity -> cutoff modulator replaces it; amount 0 switches it off),
  mod wheel and pressure -> vibrato (cord-to-cord). Simple custom modulators translated, the
  rest reported as warnings.
- Test on docs/554-Flobakks Choir Aahs: 8 zones with loops, rendered in the engine on 5 keys:
  audible and in tune (each key fits its own harmonic series better than a semitone off).

## 2026-12-17 · main — LP24 resonance without the metallic peak; analyzer fixes

- Z-Plane LP24 RES: three resonances at 0.96x / 1x / 1.03x of the cutoff stacked into a
  narrow double peak, up to ~+22 dB over the fundamental at resonance 0.6 (a ringing,
  metallic tone in the 500-2000 Hz region where the cutoff usually sits). Now one resonant
  pole pair, a flat one and a gentle peak, all at the cutoff (ladder-like): at resonance 0.8
  the harmonic at the cutoff is -5 dB under the fundamental instead of +21 dB over.
  Presets using LP24 RES with high resonance sound less whistling.
- Analyzer: the whole preset is analysed (insert FX, AMP, LIMITER included); left and right
  are analysed apart and their power added (the mono sum showed the beating of detuned
  oscillators as false notches); the SUB oscillator no longer counts as inharmonic; amber
  ticks mark the note's harmonics on the spectrum; ODD/EVEN turns red above +15 dB (hollow).
- Generator: Brass and Strings use Saw only (Square gave odd-only, hollow / nasal tones).
- `report_brass_case` (ignored test) prints the measurements.

## 2026-12-16 · main — DETUNE fixed; SAVE on PRESET GEN

- DETUNE 0: the two oscillators started a quarter cycle apart, cancelling harmonics 2, 6,
  10... in mono. They now start in phase (a saw has all its harmonics again: h2 -6 dB).
- DETUNE > 0: osc A and osc B were mixed 65/35 in both channels, so their beating was an
  LFO-like tremolo of 6-8 dB on each side even at 2 cents. Now A is mostly left and B mostly
  right (90/10): ~2 dB per side, the detune is heard as width / movement. Levels unchanged.
  Measured offline (analyzer render): unit test + `report_detune_wobble` (ignored) report.
- PRESET GEN: the SAVE JSON button is now SAVE (bank with category, .json or 16-CH multi,
  same as SAVE on the main panel).

## 2026-12-16 · main — Preset AMP and LIMITER

- PRESET FX: new PRESET AMP & LIMITER panel, saved with the preset (PresetFxConfig):
  AMP GAIN -24..+12 dB after the insert FX (not CC 7), LIMITER on by default with CEILING
  -24..0 dBFS (default -1). Old presets load with 0 dB and the limiter on.
- Look-ahead peak limiter per channel (64 samples, stereo-linked, 120 ms release) plus a
  final clamp: the ceiling is never exceeded; NaN / infinite samples are muted. A channel
  that skipped a chunk restarts with a clean delay line (no stale audio).
- GAIN REDUCTION meter (telemetry `channel_gr_db`), AMP / LIM in the FX chain banner.
- Unit tests: loud input never exceeds the ceiling, quiet input passes unchanged.

## 2026-12-16 · main — Preset generator: analog character, spectrum & harmonics

- SPECTRUM & HARMONICS on PRESET GEN: one note (C2–C5) of the CH program is rendered offline
  in the engine (oscillator / samples + Z-Plane filter + envelopes, before insert FX) and
  analysed in its sustained part: spectrum (log, 20 Hz–20 kHz), harmonics 1–32 (odd amber /
  even cyan), BRIGHTNESS (spectral centroid), HARMONICS within 40 dB, ODD/EVEN balance,
  INHARMONIC % (noise / FM / comb partials). Runs after every generate / mutate, on ANALYZE
  and when the page opens. New command `channel_analyze` (analyzer.rs, unit tests).
- Generator more analog: FM Bell only for keys / EP / piano / metallic / FX (and Cyber keys,
  plucks, leads), integer FM ratios outside metallic / FX; low-pass filter pairs by default
  (comb / phaser / formant colours only for metallic, FX, choir and a few moods); resonance
  and DRIVE lower (max ~0.8 / 0.6), detune 3–24 ct instead of up to 48; Velocity -> cutoff
  ~1–1.5 octaves instead of up to 3.6, softer Env 2 sweep; no Bitcrush / Flanger outside FX
  and metallic. MUTATE ranges tightened the same way.

## 2026-12-16 · main — Fewer crackles while playing

- Voices are packed into the first DSP shard (up to 24 voices) instead of spread over all
  shards: with a few notes held every block was split across worker threads and the audio
  callback had to wait for them each time; a worker waking late (UI / WebView busy) gave
  sporadic crackles. Normal playing now renders on the audio thread alone; heavy load still
  goes multi-core.
- DSP worker threads run at time-critical priority on Windows, like the audio thread.
- Unit test for the packed allocation.

## 2026-12-16 · main — OSC / SAMPLER: compact encoders

- KNOBS mode: the OSC / SAMPLER encoders are compact (52 px, like ENV / LFO); VOICE, SLIDE MODE
  and CURVE selectors on one row, so VOICE & FILTER fits without scrolling.

## 2026-12-16 · main — SLIDE: 5 s range, curve, MIDI CC 5 / 65

- SLIDE up to 5 s on a knob that is fine at short times (~7 ms at 10/127, ~117 ms at 30,
  ~440 ms at 50, ~1.5 s at 80); shown in ms / s.
- SLIDE CURVE: EXPONENTIAL (TB-303 / Minimoog) or LINEAR (constant speed over SLIDE ms).
- MIDI CC 5 Portamento Time sets the SLIDE time of the parts on that channel (same scale),
  CC 65 Portamento On/Off turns it off / on; shown in the MIDI monitor.

## 2026-12-16 · main — Sequencer TIE length in steps

- Step editor: TIE is now a number of STEPS (0 = off). The notes are held through that many
  steps (the covered steps don't play) and overlap the step after them (legato / slide).
  Old presets: TIE on = 1 step.
- Step columns: covered steps are dashed with the tied note continuing, the tied step shows
  `~N`.

## 2026-12-16 · main — VOICE POLY / MONO and SLIDE

- OSC / SAMPLER panel: VOICE (POLY / MONO), SLIDE (portamento, OFF–2000 ms) and SLIDE MODE
  (ALWAYS / LEGATO); saved with the preset (SynthConfig, old presets: POLY, no slide).
- MONO: one voice per part, last-note priority; a note played while another is held moves
  the voice without retriggering (legato), releasing it returns to the key still held; a new
  phrase fades the previous voice out quickly. Works with samples too.
- SLIDE: exponential glide (~95 % in the set time). LEGATO slides only overlapping notes,
  so tied sequencer steps slide (acid lines).
- Unit tests for mono legato, slide modes and poly.

## 2026-12-16 · main — Sequence generator: CHORDS / ALT on every style

- Arpeggio, Berlin School and the bass styles (Root-5-Oct, Offbeat, Acid Slide, Walking)
  ignored CHORDS: they now turn each played note into the scale chord stacked in thirds on it
  (VOICES notes); ALT does it on every other note. The other styles keep the progression
  chords.

## 2026-12-16 · main — SYNTH parameters in the Modulation Matrix

- New destinations: Synth Sub Level, Synth Noise Level, Synth Detune (±50 ct), Synth FM Amount,
  Synth FM Ratio (±7.5x). They add to the OSC knobs (also as sequence P1–P8 DEST); SUB,
  NOISE, DETUNE, FM AMT and FM RATIO on VOICE & FILTER show the routed dot.

## 2026-12-16 · main — Less aliasing in SYNTH mode

- FM Bell: the modulation index is limited per note so the FM sidebands stay below
  ~0.9 x Nyquist (Carson's rule); low and mid notes are unchanged, high notes / high FM RATIO
  no longer fold back into inharmonic noise.
- Z-Plane DRIVE: the inter-stage tanh saturation uses first-order antiderivative
  anti-aliasing (ADAA), removing most of the aliasing heavy DRIVE produced.
- Unit tests for both.

## 2026-12-16 · main — MANUAL.md updated

- New sections: Step Sequencer (trigger / key, clock & density, steps, generator, P1–P8,
  session) and Layers (MIDI IN in the Mixer).
- Updated: top bar (STATUS / PANIC, MON, MIDI LEARN, BPM + EXT), navigation order, main panel
  (LAYER line, VOL, parameter + MIDI A–P knobs, rail with SAVE / COPY / MATRIX / SEQ / LATCH),
  Mixer columns (IN, M, S, PC), KNOBS / SLIDERS, SEQ P1–P8 sources, MIDI chart (as
  implemented: layers, Bank Select, PC, clock, Start / Stop), audio CPU settings, data files,
  troubleshooting. Sections renumbered (6 → Step Sequencer).

## 2026-12-16 · main — Main panel shows the layer

- Main panel: when the selected part shares its MIDI IN with other parts, "LAYER > 1-2-3"
  appears under the category (current part underlined, MIDI IN shown beside it).

## 2026-12-16 · main — Narrower MIXER columns; smaller VOICE encoders

- MIXER: MUTE / SOLO buttons and the MIDI IN combo narrower (headers M / S / IN).
- VOICE & FILTER (KNOBS): encoders 62 px (52 px on ENV / LFO) and tighter rows, so the page
  fits without scrolling.

## 2026-12-16 · main — VOICE & FILTER: large encoders (KNOBS mode)

- KNOBS mode on the VOICE & FILTER page: encoders much larger (76 px, 64 px on ENV / LFO),
  each with the parameter name above and its value below.
- Packed in grids: FILTER MORPH / CUTOFF / RESONANCE / DRIVE on one row; OSC SUB / NOISE /
  DETUNE / FM AMT / FM RATIO in 3 columns; ENV 3 x 2; LFO RATE + DELAY side by side.
  SLIDERS mode unchanged. MORPH label shortened to "MORPH A↔B".

## 2026-12-16 · main — Layers: several parts on one MIDI IN

- MIXER: new MIDI IN column. Each part (CH 1..16) chooses the MIDI channel it listens to
  (default: its own). Parts set to the same MIDI IN play together as a layer, e.g.
  CH 1 + CH 2 + CH 3 on MIDI IN 1. Layered parts are highlighted, rerouted ones in cyan.
- Notes, pitch bend, aftertouch, mod wheel, sustain, All Notes Off and Program Change go to
  every part on that MIDI IN (untick PC on the layer parts to keep their presets).
  Saved with the channel mix; changing it releases the part's held notes.

## 2026-12-16 · main — SEQ enable/disable; notes play normally again

- The SEQ button on the main panel enables / disables the channel's sequencer (MANUAL: starts
  it; TRANSPORT / KEY: armed, outlined until it plays); the "SEQ ▸" label opens the page.
  PLAY on the page enables it too. Saved with the channel mix, off by default.
- Fix: MIDI notes were taken by the sequencer whenever KEY FOLLOW was set (also with the
  sequence stopped, and FOLLOW stays with a sequence across presets), so they didn't sound.
  Now FOLLOW takes notes only while the sequence plays and TRIGGER KEY only when the
  sequencer is enabled; a note off goes where its note on went (no stuck notes).
- Transport Start / Stop acts only on enabled sequencers.

## 2026-12-16 · main — Sequencers follow external MIDI clock

- SEQ CLOCK (SEQ page, saved): AUTO locks the sequencers to incoming MIDI clock (24 PPQN):
  every step is placed on the clock grid (swing and all rates included), so they don't drift;
  without clock (1/4 s) they run on the internal clock. INTERNAL ignores the clock timing.
- MIDI Start resets the clock count (step 1 on the downbeat); Continue resumes.
- EXT next to BPM in the top bar while the external clock drives.

## 2026-12-16 · main — Sequence P1–P8 routes

- Each P1–P8 has its own DEST (any Modulation Matrix destination) and DEPTH, saved with the
  sequence: they keep working when presets change and come back with sequences reloaded from
  the session. They add to the preset's matrix (SEQ P1–P8 remain available as matrix sources).
- The PARAMETER LANE shows each P's destination; VOICE & FILTER dots include these routes.

## 2026-12-15 · main — MIXER: Program Change per channel

- PC checkbox per channel in the MIXER (on by default): unticked, MIDI Program Change on that
  channel is ignored (logged as "PC OFF" in the MIDI monitor). Saved with the channel mix.

## 2026-12-15 · main — BPM in the top bar

- The top bar always shows the current tempo in BPM (from the engine: internal BPM or the
  tempo followed from MIDI clock).

## 2026-12-15 · main — Sequence session window

- OPEN SESSION opens a window with the stored / generated sequences: select one to preview it
  (mini piano roll, velocities, rate, style, key), RELOAD it on the current channel
  (double-click works too) or DELETE it (confirm).

## 2026-12-15 · main — LATCH on the main panel

- LATCH per MIDI CH (main panel rail): notes stay on after the keys are released, HOLD 1–6
  notes; FIFO releases the oldest for a new note, BLOCK ignores new notes while full.
  Playing a latched note retriggers it; LATCH off or PANIC releases all. Works with MIDI,
  the app keyboard and the sequencer's KEY / FOLLOW modes; saved with the channel mix.

## 2026-12-15 · main — Velocity generation, lane position, scrollbars

- Generator VELOCITY: RANDOM / RAMP UP / RAMP DOWN / TRIANGLE / SINE between VEL MIN and
  VEL MAX (was random in each style's range); REGENERATE VELOCITY changes only velocities.
  Accents still add to the velocity when the step plays.
- PARAMETER LANE moved right before the STEP PARAMETERS generation.
- Minimal dark scrollbars (thin, low contrast) everywhere.

## 2026-12-15 · main — Sequencer page: collapsible sections, direct audition

- PARAMETER LANE, STEP editor and STEP PARAMETERS generation are collapsible, collapsed by
  default; clicking a note name opens the step editor.
- Step audition (dragging a note, AUDITION, note name) plays the note directly: in KEY /
  FOLLOW mode it no longer starts or transposes the sequence (it played the first steps).

## 2026-12-15 · main — Sequencer RATE values

- RATE from 1/128 to 4/1 with triplets (T) and dotted (.) values: 1/128, 1/64T, 1/64, 1/64.,
  1/32T, 1/32, 1/32., 1/16, 1/16T, 1/16., 1/8, 1/8T, 1/8., 1/4, 1/4T, 1/4., 1/2, 1/2., 1/1,
  2/1, 3/1, 4/1 (exact fractions; existing presets keep their rate).

## 2026-12-15 · main — Generator: Berlin School and bass styles

- New GENERATE styles ported from sycore-refactor seq-gen: Berlin School (a running line,
  root pedal under a repeated 3–8 step cell that phases against the bar) and the bass lines
  Root-5-Oct, Offbeat, Acid Slide (accents and slides) and Walking (quarter-note walk).

## 2026-12-15 · main — SEQ DENSITY

- Global, live SEQ DENSITY (SEQ page) with a MIDI CC (number or LEARN): lower values thin
  the weakest active steps of each bar out (16ths first, then 8ths, beats, half bar); the
  pattern and the generator's DENSITY are unchanged. Value and CC kept in device_config.json.

## 2026-12-15 · main — Sequencer: step columns, carry-over, session, step parameters

- Step columns as in docs/sequencer-steps.png: draggable note bar on an auto-scaled range
  (active steps), note name, velocity bar (red = accent), M mutes the step, pages A–D.
- A loaded preset without an active sequence keeps the channel's sequence.
- Sequence session (`seq_session.json`): every GENERATE is kept, STORE CURRENT keeps the
  edited one, RECALL brings it back (trigger / modes stay the channel's).
- 8 parameters per step (P1–P8): parameter lane to draw them, generated with GENERATE
  (shapes random / ramps / triangle / sine, base, amount) or alone with REGENERATE
  PARAMETERS; new Modulation Matrix sources SEQ P1–P8.

## 2026-12-15 · main — Sequencer trigger and key modes; CHANGES.md as UTF-8

- TRIGGER: MANUAL (PLAY / learned trigger), TRANSPORT (MIDI Start/Continue/Stop),
  KEY (plays while a note is held on the channel).
- KEY: STAY (fixed key) or FOLLOW (the received note transposes the sequence from ROOT;
  Generate sets ROOT to the generated key). In KEY / FOLLOW the channel's notes drive
  the sequence and don't sound on their own.

## 2026-12-15 · main — Step sequencer

- Per-preset step sequencer (SEQ button on the main panel rail): up to 64 steps in pages
  of 16, up to 4 notes per step, velocity, gate, probability, accent, tie; length, rate,
  direction, swing, transpose. Saved with the preset.
- Played sample-accurately in the audio engine; start / stop from the page or a learned
  MIDI CC / note (MIDI LEARN, any or one MIDI channel).
- Sequence generator ported from sycore-refactor seq-gen: styles, keys, scales, density,
  Weighted / Euclid / Random rhythm, melodic line with motif, chords / alt, arpeggio.

## 2026-12-15 · main — Banks, presets and main panel

- Main panel: FILTER (cutoff, resonance) and ENV 1 (attack, sustain) knobs plus all 16
  MIDI A–P controllers on two rows, sized to the window; the display shows the AMP ADSR
  while the ENV knobs move. PAGE A/B removed; SAVE, COPY and MATRIX on the bottom rail.
- BANKS & PRESETS button in the toolbar; double-click a preset to load it; favorites
  (star per preset, `favorites.json`) and a FAVORITES filter.
- The last active bank (`last_bank.json`) and the 16 channels (`last_session.x3multi.json`,
  saved every 5 s when changed and on exit) are restored at startup.
- Unsaved preset changes marked with `*`; a blocking modal while presets are saved;
  COPY saves the current state as "<name> COPY"; SAVE asks for the category.
- VOICE & FILTER parameters routed in the Modulation Matrix show a dot; MIDI A–P already
  used are marked in the matrix source lists; larger matrix text.
- EXPORT CC .JSON: all MIDI CC assignments and their routings as a JSON file.
- E4B MERGE TO BANK shows a progress modal (preset n / total, sample extraction).

## 2026-12-15 · main — MIDI and audio devices

- The audio driver / device / sample rate / buffer and the MIDI input are saved
  (`device_config.json`) and restored at startup, the MIDI port by name
  (tolerant to case and the Windows "2- " prefix).
- Live MIDI Monitor off by default and at every launch (MONITOR: ON/OFF); when off the
  MIDI thread formats and queues nothing. Cyan MON LED in the top bar while it is on.

## 2026-12-15 · main — Sample engine: FLAC and seamless loops

- Samples can be `.flac` as well as `.wav` (SFZ import, WAV/FLAC folder import, ADD ZONE).
- Loop points are read from the RIFF `smpl` chunk of WAV files and from FLAC files that
  keep it (`riff` metadata); SFZ `loop_start` / `loop_end` still win.
- Fixed the loop crossfade: it blended into the audio *after* `loop_start` and then jumped
  back, clicking on every pass (a buzz on short loops). It now blends the audio before
  `loop_start`; `loop_end` is inclusive.
- SFZ import reports why samples fail instead of skipping them silently.
