# Master: from a recording to a file to publish

The **MASTER** page (`Shift+F4`, only in the app) takes a recording and makes the finished file: right loudness for where it goes, peaks under control and, if you want, equalizer and compressor. You can hear and see each choice before writing anything, and the recording is never touched.

- [The short way](#the-short-way)
- [A good recording first](#a-good-recording-first)
- [The numbers](#the-numbers)
- [Listening: A and B](#listening-a-and-b)
- [The spectrum](#the-spectrum)
- [Equalizer](#equalizer)
- [Compressor](#compressor)
- [Loudness and limiter](#loudness-and-limiter)
- [Making and saving](#making-and-saving)
- [Recipes](#recipes)
- [When something isn't as expected](#when-something-isnt-as-expected)

## The short way

1. Record a performance, then **MASTER** in the top bar. The page opens on the last recording; **CHOOSE…** takes any other WAV, FLAC or MP3.
2. **FOR**: where it goes, *Streaming*, *Club* or *CD*.
3. **MAKE THE MASTER**. It takes from some seconds to a few minutes.
4. **▶**, and change between **A · ORIGINAL** and **B · MASTER**.
5. **SAVE MASTER**. The file is beside the recording: *Neon Parade - Master Streaming.wav*.

## A good recording first

- On the PERFORMANCE page, **FOLDER…**, turn on **For a master** before recording. The file is then 32 bit float, taken before the limiter of the outputs: no peak is cut. Without it, what is played very loud is already squashed, and no master can bring it back.
- **Balance is made before, not here.** If the kick covers the bass, change the volumes of the pads and record again: the master works on all the sound together.
- Leave some seconds after the last note, for the echoes.

## The numbers

| | |
|---|---|
| **LOUDNESS** | How loud the whole piece is to the ear, in LUFS. Nearer to 0 = louder |
| **TRUE PEAK** | The highest point of the wave, in dBTP, also between the samples. Under -1 there is room for the conversion to MP3 or AAC, that raises it a little |
| **RANGE** | The distance between quiet and loud parts, in LU |

**NOW** is the recording, **MASTER** what was made.

## Listening: A and B

A and B play together, in step: the change is at once and you don't lose the point.

- **SAME LOUDNESS** (on) makes them equally loud: if you turn up a band that is a large part of the sound, as the bass, the rest goes down a little. Leave it on: the louder of two sounds always seems the better, and here you want to judge the sound.
- **B · PREVIEW**: you have changed equalizer or compressor, and hear them while you move them. A limiter only holds the peaks that would distort: loudness and limiter of the master are not in it.
- **B · MASTER**: the master as it was made, limiter included.
- Stop the performance before, or you hear that too. REC doesn't take this listening.

## The spectrum

Orange is the original, green the master (dashed: what the equalizer will make of it), at the same loudness. Low notes are on the left. Under them: blue, the equalizer; white, the difference between master and original. Flat at 0 = only the level has changed.

Point at it to read the values. **LIVE** shows the spectrum of the moment while it plays, original and master together, with those of the whole piece faint behind.

## Equalizer

Six bands: a low cut, a low and a high shelf, three bells.

- **Drag** a point: right and left for the frequency, up and down for the gain.
- **Wheel** on a point: **Q**, how narrow it is. **Double click**: back to 0.
- Or write the numbers under the spectrum.
- **AUTO** proposes a light correction, never over 3 dB, towards the balance of most finished music. It doesn't know your intentions: listen to it with A / B, keep it or press **FLAT**.

| If it sounds | Try |
|---|---|
| Boomy, confused in the lows | 1–3 dB less between 150 and 300 Hz |
| Thin | 1–2 dB more at 80–120 Hz |
| Boxy, nasal | 1–3 dB less between 400 and 1000 Hz |
| Harsh, tiring | 1–2 dB less between 2.5 and 5 kHz |
| Dull | 1–2 dB more from 8–10 kHz up |
| It rumbles, or the speakers move without a sound | The **LOW CUT** at 25–30 Hz |

In a master 1 dB is heard. If you need more than 4, the place to work is the performance.

## Compressor

It brings quiet and loud moments nearer to each other, in **LOW** (under 120 Hz), **MID** and **HIGH** (over 2.5 kHz) on their own. *Gentle* gives some glue, *Medium* is heard, *Strong* is an effect.

It sets itself on the levels of the recording and gives each band its level back, so the balance stays. It makes the sound denser; **it is not the way to more loudness**, that is the limiter's work.

## Loudness and limiter

| FOR | Loudness | Ceiling | File | Limiter |
|---|---|---|---|---|
| **Streaming** | -14 LUFS | -1 dBTP | 24 bit | Clean |
| **CD** | -11 LUFS | -1 dBTP | 16 bit, 44.1 kHz | Clean |
| **Club** | -8 LUFS | -1 dBTP | 24 bit | Loud |

Change any value and it becomes *Custom*.

- Many streaming services play everything at about the same loudness: a louder master is turned down there, and has only lost its punch.
- The note under the buttons says how much the limiter has to take from the peaks. **Up to about 6 dB** is normal. Over 8 it is heard: try 2 or 3 LU less.
- **Clean** keeps the bass pure. **Loud** lowers only the peaks and not what is round them: much less is lost at -8 or -10, but a very strong bass is a little distorted.

## Making and saving

**MAKE THE MASTER** goes through the file several times, until the loudness is the one asked for. You can go on playing in the meantime; **STOP** calls it off.

The master is **temporary** until **SAVE MASTER**: make as many as you like, compare, and save the one you choose. It is lost if you make another one, open another file or close the app. The button is lit only when the master you have is that of the settings on the page.

**EXPORT MP3** makes an MP3 of the same master beside the recording, to send or to put on a site; also after SAVE, and in more than one quality. The title in it is the name of the recording; **ARTIST** is what you write there, and is kept for the next ones.

| | |
|---|---|
| **320 kbps** | The best: about 2.4 MB a minute |
| **256**, **192** | Hard to tell from it on most music. 192 is about 1.4 MB a minute |
| **128** | Small, and it can be heard on cymbals |

The MP3 raises the peaks a little. The app listens to it again, and if they go over 0 dBTP it makes it a little lower: the note says how much. For the streaming services give the **WAV**: they make their own.

A file is never written over: the next one is *(2)*. **OPEN THE FOLDER** shows it.

## Recipes

**For the streaming services.** *Streaming*, AUTO, listen, save.

**For a DJ set.** *Club*. Listen to kick and bass with A / B. If the note says *Pushed hard*, write -10 in LOUDNESS: in a club the difference is a touch of the volume, and the punch stays.

**Ambient, quiet pieces.** *Streaming*, and if the limiter has to work write -16 or -18: the silences are part of the music.

**All the pieces of an album.** The same FOR and the same loudness for all, so nobody has to touch the volume. If one is meant to be quieter, give it 1–2 LUFS less.

## When something isn't as expected

| | |
|---|---|
| A and B sound the same | The recording was already at that loudness: see NOW. Only the level could change |
| The master is less loud than asked | The limiter can't go further on this piece. A lower loudness, or *Loud* |
| The kick has lost its punch | Too much loudness: 2 or 3 LU less |
| The bass is dirty | LIMITER *Clean*, or less loudness |
| SAVE MASTER is off | It is saved already, or you have changed something since: make it again |
| It plays distorted already in A | It was recorded too loud without **For a master**. Record it again |
| *There is only silence in this file* | The performance was not playing, or the parts were off |
| MASTER is not in the top bar | You are in the plugin: it is only in the app |
