# SY.CORE Z-16 — Guida all'embedding (MIDI In + Audio Out)

Come integrare il motore di SY.CORE Z-16 (`sycore-z16`) in un'altra applicazione:
un host Rust, un'app Tauri diversa, un host C/C++ (JUCE, plugin wrapper) o l'host RackSynth.

> **Stato attuale:** il motore è nel crate **`z16-core`** (`core/`), senza Tauri, `cpal` né `midir`.
> L'app standalone (`src-tauri/`) lo usa con un device audio e le porte MIDI. Un host che possiede già
> audio e MIDI usa solo `z16-core` (sez. 5.4). Le sezioni marcate **[DA AGGIUNGERE]** non esistono ancora.

---

## 1. Architettura in breve

```
 MIDI device ──midir──▶ MidiRouter (callback thread midir)
                          │  parse 0x80/0x90/0xA0/0xB0/0xC0/0xD0/0xE0/0xF8
                          ├──▶ cmd_tx : Sender<AudioCommand>  (bounded 2048, lock-free)
                          └──▶ pc_tx  : Sender<(ch, bank, pc)> (bounded 64)
                                          │
                                          ▼
                              PC worker thread ── BankManager::load_preset_by_pc
                                          │
                                          └──▶ AudioCommand::SetChannelProgram
                                                        │
 Control plane (UI / host) ──AudioEngine::send()────────┤
                                                        ▼
                         RtDspState (thread audio cpal) ── drain_commands()
                           ├─ VoicePool 128 voci, sharded su N DSP worker
                           ├─ 16 canali: Z-Plane filter, insert FX, mix
                           ├─ Aux A (chorus/delay), Aux B (reverb)
                           └─ 8 bus stereo ──▶ buffer f32 interleaved ──▶ cpal ──▶ device
                                                        │
                         SharedTelemetry (atomics) ◀────┘  peaks, CPU, voci, log MIDI
```

| File | Ruolo nell'embedding |
|---|---|
| `core/src/audio_engine.rs` | `EngineCore` (control plane), `EngineRenderer` (render RT), `AudioCommand`, `BusMatrixConfig`, `SharedTelemetry` |
| `core/src/session.rs` | Preset, Multi-Setup, split e drum machine sul motore; worker Program Change; stato in JSON |
| `core/src/midi_parser.rs` | `MidiParser`: byte MIDI → `AudioCommand` |
| `src-tauri/src/audio_engine.rs` | `AudioEngine`: `EngineCore` + stream `cpal`, impostazioni CPU |
| `src-tauri/src/midi_router.rs` | `MidiRouter`: porte hardware (`midir`) → `MidiParser` |
| `core/src/voice_engine.rs` | `ChannelRuntime`, `ChannelProgram`, `ChannelMix`, `OutputBus`, costanti (`NUM_CHANNELS = 16`, `MAX_VOICES = 128`, `NUM_STEREO_BUSES = 8`, `MAX_CHUNK_FRAMES = 1024`) |
| `core/src/bank_manager.rs` | Preset/bank su disco, `build_initial_channels()`, `load_preset_by_pc()` |
| `src-tauri/src/lib.rs` | Bootstrap Tauri (`run()`), comandi IPC. **Riferimento** per il wiring |

### Regole real-time (valgono per qualunque host)

- Il thread audio non alloca, non blocca e non libera memoria: i drop di `SampleBuffer`/`ChannelProgram`
  vengono spediti a un thread GC (`sample_gc_tx` / `prog_gc_tx`), creato da `AudioEngine::new`.
- Tutte le modifiche di stato arrivano via `AudioCommand` su un canale `crossbeam` bounded:
  usare sempre `try_send` (come fa `AudioEngine::send`). Se il canale è pieno il comando viene scartato.
- La lettura di stato dal thread audio verso l'esterno avviene **solo** via `SharedTelemetry` (atomics).
- `AudioEngine.shadow_channels` / `shadow_bus_cfg` sono la copia lato control-plane, usata per
  ricostruire lo stream al cambio di device: aggiornala insieme al comando (vedi `apply_channel_program`
  in `core/src/session.rs`), altrimenti al prossimo `configure()` le modifiche si perdono.

---

## 2. Dipendenza

```toml
[dependencies]
z16-core = { path = "../sycore-z16/core" }
```

---

## 3. Scenario A — Host Rust, il motore gestisce device audio e MIDI

Lo fa l'app standalone: `AudioEngine` e `MidiRouter` sono in `src-tauri` (moduli privati: da copiare
nell'host, dipendono solo da `z16-core`, `cpal`, `midir`). Si riusa `AudioEngine` (stream `cpal`) e `MidiRouter` (`midir`) così come sono,
replicando quello che fa `run()` in `lib.rs`.

```rust
use std::{path::PathBuf, sync::{Arc, Mutex}, thread};
use crossbeam_channel::bounded;
use z16_core::{bank_manager::BankManager, session};
// copiati da src-tauri/src
use audio_engine::{AudioCpuConfig, AudioEngine};
use midi_router::MidiRouter;

fn main() -> Result<(), String> {
    // 1. Preset/bank (crea presets/, banks/, multis/ nella data dir)
    let data_dir = PathBuf::from("./z16_data");
    let bank = Arc::new(Mutex::new(BankManager::new(data_dir)));
    let initial = bank.lock().unwrap().build_initial_channels();

    // 2. Motore audio — NB: new() apre SUBITO il device di default a 48 kHz / 256 frame
    let audio = Arc::new(AudioEngine::new(initial, AudioCpuConfig::default()));

    // 3. (opzionale) scegliere driver/device/SR/buffer
    let info = audio.configure(Some("ASIO".into()), None, 48_000, 128)?;
    println!("{}", info.status); // es. "Active (16 CH OUT @ 48000 Hz · 4 DSP Threads)"

    // 4. MIDI In + worker Program Change
    let (pc_tx, pc_rx) = bounded::<(usize, u16, u8)>(64);
    let midi = MidiRouter::new(audio.cmd_tx.clone(), pc_tx, Arc::clone(&audio.telemetry));

    let (audio_pc, bank_pc) = (Arc::clone(&audio), Arc::clone(&bank));
    thread::spawn(move || session::run_program_changes(&audio_pc, &bank_pc, pc_rx));

    let ports = midi.list_inputs();
    if let Some(first) = ports.inputs.first() {
        midi.connect_input(first)?; // la connessione vive finché vive `midi`
    }

    // ... loop dell'host. Tenere vivi `audio` e `midi` (drop = stop stream / chiusura porta).
    std::thread::park();
    Ok(())
}
```

Note:

- Senza il worker Program Change i messaggi `0xC0` vengono loggati ma **non caricano preset**.
- `connect_input("")` o `"None"` disconnette. Una sola porta MIDI In attiva per istanza `MidiRouter`.
- `AudioEngine::list_devices(Some("WASAPI"))` / `AudioEngine::available_drivers()` per costruire
  un selettore device nell'host.
- Cambio CPU/thread a caldo: `audio.set_cpu_config(AudioCpuConfig { dsp_threads, app_max_cores, idle_sleep })`.
  Attenzione: `app_max_cores > 0` imposta l'**affinity dell'intero processo** host.

---

## 4. MIDI In

### 4.1 Messaggi supportati (implementazione in `midi_parser.rs`)

| Status | Messaggio | Effetto |
|---|---|---|
| `0x9n` vel > 0 | Note On | `AudioCommand::NoteOn { channel, note, velocity }` |
| `0x8n` / `0x9n` vel 0 | Note Off | `AudioCommand::NoteOff` |
| `0xEn` | Pitch Bend | `PitchBend { value: -1.0..+1.0 }` (±2 semitoni) |
| `0xDn` | Channel Pressure | `Aftertouch { value: 0..1 }` |
| `0xAn` | Poly Aftertouch | solo log (non instradato) |
| `0xBn` CC1 | Mod Wheel | `ModWheel { value: 0..1 }` |
| `0xBn` CC64 | Sustain | `Sustain { held: val >= 64 }` |
| `0xBn` CC120 / CC123 | All Sound/Notes Off | `AllNotesOff { channel }` |
| `0xBn` CC0 / CC32 | Bank Select MSB/LSB | memorizzati per canale, usati dal Program Change successivo |
| `0xBn` altri CC | Macro MIDI A–P | `SetMacroValue` per ogni macro mappata a quel CC (+ MIDI Learn se armato) |
| `0xCn` | Program Change | `(channel, bank, pc)` su `pc_tx` → worker |
| `0xF8` | MIDI Clock | stima BPM (24 PPQN, smoothing) → `SetBpm` ogni 6 tick |
| `0xFE` | Active Sensing | ignorato |
| altri `0xFx` | System / SysEx / Transport | solo log |

Bank Select: `MSB>0, LSB=0 → MSB`; `MSB=0 → LSB`; altrimenti `(MSB << 7) | LSB`.
Canale MIDI `n` (0–15) = parte/canale del rack (multitimbrico 1:1, niente omni).

### 4.2 MIDI dall'host invece che da una porta hardware

Se l'host riceve già il MIDI (DAW, sequencer interno, rete, porta virtuale) non serve aprire una porta
`midir`. Due strade:

**a) Comandi diretti** — l'host traduce da sé gli eventi:

```rust
audio.send(AudioCommand::NoteOn { channel: 0, note: 60, velocity: 100 });
audio.send(AudioCommand::NoteOff { channel: 0, note: 60 });
audio.send(AudioCommand::PitchBend { channel: 0, value: 0.25 });
audio.send(AudioCommand::Panic);
```

**b) Byte MIDI raw** (consigliato, preserva Bank Select, Learn, clock, log):

```rust
let mut parser = MidiParser::new(core.cmd_tx.clone(), pc_tx, Arc::clone(&core.telemetry));
parser.handle(&[0x90, 60, 100]); // un messaggio completo (running status già risolto)
```

Un'istanza per sorgente MIDI, chiamata da un solo thread.

> Timing: gli eventi sono applicati all'inizio del blocco successivo. Per un timing sample-accurate
> dividere il blocco a ogni evento, come fa `src-tauri/src/daw_bridge.rs`.

---

## 5. Audio Out

### 5.1 Formato del buffer

- **f32 interleaved**, `hw_channels` canali (1–16), frame = `len / hw_channels`.
- Il motore apre il **massimo numero di canali** supportato dal device (fino a 16) alla sample rate
  richiesta (clamp 22 050–192 000 Hz). Buffer fisso 32–4096 frame, altrimenti `BufferSize::Default`.
- Formati device: F32 nativo; I16/U16/I32 convertiti da uno scratch f32 pre-allocato; formati esotici →
  fallback F32 con config di default. Se il buffer fisso viene rifiutato → retry con buffer di default.
- Blocchi più grandi di `MAX_CHUNK_FRAMES` (1024) vengono renderizzati internamente in chunk.

### 5.2 Mappa dei bus

| Bus | Canali device | Note |
|---|---|---|
| `Stereo1_2` (MAIN) | 0, 1 | default di tutti i canali |
| `Stereo3_4` … `Stereo15_16` | 2·b, 2·b+1 | 8 bus stereo totali |
| `Mono1` … `Mono8` | L+R sommati su un canale dei primi 4 bus | |

Per bus: `bus_gains[b]`, `bus_mutes[b]`, poi `master_gain` (0–1.5) e soft-limiter.
Aux A (chorus/delay) e Aux B (reverb) rientrano sul bus `aux_*_return_bus`.

- `downmix_to_main = true` (default): i bus che non esistono sul device (es. device stereo) vengono
  sommati in MAIN 1/2 — nessun canale perso.
- Con `false`, un bus oltre `hw_channels` è muto; se esiste solo il canale L, riceve `(L+R)/2`.

Configurazione da host:

```rust
let mut bus = audio.shadow_bus_cfg.lock().unwrap().clone();
bus.master_gain = 0.9;
bus.downmix_to_main = false;
*audio.shadow_bus_cfg.lock().unwrap() = bus.clone();
audio.send(AudioCommand::SetBusConfig(bus));
```

Routing di un canale:

```rust
let mut mix = audio.shadow_channels.lock().unwrap()[3].mix.clone();
mix.output_bus = OutputBus::Stereo3_4;
audio.shadow_channels.lock().unwrap()[3].mix = mix.clone();
audio.send(AudioCommand::SetChannelMix { channel: 3, mix });
```

### 5.3 Driver

| Piattaforma | Default | Opzionale (feature Cargo) |
|---|---|---|
| Windows | WASAPI | `asio` (richiede ASIO SDK, `CPAL_ASIO_DIR`) |
| macOS | CoreAudio | — |
| Linux | ALSA | `jack` |

I nomi accettati da `configure(Some(driver), ...)` sono quelli restituiti da `AudioEngine::available_drivers()`.

### 5.4 Audio pilotato dall'host (pull render)

Se l'host possiede già lo stream audio (mixer, plugin VST/CLAP, render offline) usa solo `z16-core`:

```rust
let core = Arc::new(EngineCore::new(bank.build_initial_channels(), true));
let mut renderer = core.renderer(RenderConfig {
    sample_rate: 48_000.0,
    channels: 2,
    dsp_threads: 1,
    thread_init: None,
});

// nel callback audio dell'host (f32 interleaved):
renderer.render(out);
```

Vincoli:

- Un solo `EngineRenderer` attivo per engine (condividono lo stesso `cmd_rx`: con due renderer i
  comandi verrebbero divisi tra loro).
- Al cambio di sample rate o numero canali: scartare il renderer e crearne uno nuovo (equivalente a
  `configure()`), fuori dal thread audio.
- Uscite non interleaved (plugin): renderizzare in uno scratch interleaved pre-allocato e de-interleavare.
- I DSP worker multi-core vengono creati da `EngineCore::renderer`: in un plugin conviene `dsp_threads: 1`
  per non competere con il thread pool del DAW.
- Telemetria e CPU% continuano a funzionare (budget calcolato su `frames / sample_rate`).

---

## 6. Scenario B — Host C / C++ via C ABI [DA AGGIUNGERE]

Serve un crate `staticlib` / `cdylib` che dipende da `z16-core`, con un modulo `ffi.rs` sottile sopra lo Scenario 5.4:

```rust
#[no_mangle] pub extern "C" fn z16_create(data_dir: *const c_char, sample_rate: u32, out_ch: u32) -> *mut Z16;
#[no_mangle] pub extern "C" fn z16_destroy(h: *mut Z16);
#[no_mangle] pub extern "C" fn z16_midi(h: *mut Z16, bytes: *const u8, len: usize);       // thread non-audio o audio
#[no_mangle] pub extern "C" fn z16_render(h: *mut Z16, out: *mut f32, frames: u32);       // thread audio
#[no_mangle] pub extern "C" fn z16_load_preset(h: *mut Z16, ch: u32, bank: u32, pc: u32) -> i32;
#[no_mangle] pub extern "C" fn z16_panic(h: *mut Z16);
```

Header generabile con `cbindgen`. `z16_render` scrive `frames * out_ch` float interleaved.
Nessun panic deve attraversare il confine FFI: avvolgere ogni funzione in `std::panic::catch_unwind`.

---

## 7. Scenario C — Embed dell'app intera (UI inclusa)

Se serve anche l'interfaccia:

1. **Processo separato (sidecar)**: lanciare il binario `SY.CORE Z-16` dall'host. Audio e MIDI sono
   gestiti dall'app stessa; l'host le passa il MIDI tramite una porta virtuale (loopMIDI su Windows,
   IAC su macOS, ALSA/JACK virtual port su Linux) e ne riceve l'audio via device/loopback o ASIO multi-client.
   Zero modifiche al codice, ma niente controllo diretto da codice.
2. **Stessa app Tauri**: integrare i moduli (sez. 2) nel backend dell'host, registrare i comandi IPC
   di `lib.rs` (sono `fn` normali con `State<AppState>`) e servire `sycore-z16/web/` come finestra
   aggiuntiva (`WebviewWindowBuilder` con URL dedicato). La UI usa `window.__TAURI__` (`withGlobalTauri: true`)
   e si aspetta esattamente quei nomi di comando: conviene prefissarli solo se si adegua anche `web/index.html`.

---

## 8. Telemetria per l'host

`audio.telemetry.snapshot()` restituisce un `TelemetryFrame` (serializzabile) con CPU%, voci attive,
canali svegli, peak per canale e per bus, BPM, macro, log MIDI. Lettura lock-free: va bene a 30–60 Hz
da un thread UI. Nell'app è pubblicato ogni 16 ms da `subscribe_telemetry`.

---

## 9. Checklist di integrazione

- [ ] Data dir scrivibile per `BankManager` (crea `presets/`, `banks/`, `multis/`)
- [ ] Worker Program Change avviato, altrimenti `0xC0` è ignorato
- [ ] Ogni modifica di stato: aggiornare `shadow_*` **e** inviare l'`AudioCommand`
- [ ] Device di uscita: verificare `get_hardware_info().active_channels` e `downmix_to_main`
- [ ] Tenere vivi `AudioEngine` (stream) e `MidiRouter` (connessione) per tutta la sessione
- [ ] Host-driven audio: un solo `EngineRenderer`, ricreato al cambio SR/canali, mai dal thread audio
- [ ] Plugin/DAW: `dsp_threads: 1`, `thread_init: None` (non toccare l'affinity del processo host)
- [ ] `AudioCommand::Panic` alla chiusura/stop trasporto
