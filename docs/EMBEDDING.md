# SY.CORE Z-16 — Guida all'embedding (MIDI In + Audio Out)

Come integrare il motore di SY.CORE Z-16 (`sycore-z16`) in un'altra applicazione:
un host Rust, un'app Tauri diversa, un host C/C++ (JUCE, plugin wrapper) o l'host RackSynth.

> **Stato attuale:** il crate è nato come app Tauri standalone. I moduli DSP/MIDI esistono e sono già
> separati dalla UI, ma **non sono esportati** (`mod`, non `pub mod`) e il crate dipende sempre da
> `tauri`. Le sezioni marcate **[DA AGGIUNGERE]** descrivono le piccole modifiche necessarie;
> tutto il resto descrive codice che esiste già.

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
| `src-tauri/src/audio_engine.rs` | `AudioEngine` (control plane + stream `cpal`), `AudioCommand`, `BusMatrixConfig`, `SharedTelemetry`, `RtDspState` (render RT) |
| `src-tauri/src/midi_router.rs` | `MidiRouter`: enumerazione porte, connessione, parsing MIDI → `AudioCommand` |
| `src-tauri/src/voice_engine.rs` | `ChannelRuntime`, `ChannelProgram`, `ChannelMix`, `OutputBus`, costanti (`NUM_CHANNELS = 16`, `MAX_VOICES = 128`, `NUM_STEREO_BUSES = 8`, `MAX_CHUNK_FRAMES = 1024`) |
| `src-tauri/src/bank_manager.rs` | Preset/bank su disco, `build_initial_channels()`, `load_preset_by_pc()` |
| `src-tauri/src/lib.rs` | Bootstrap Tauri (`run()`), worker Program Change, comandi IPC. **Riferimento** per il wiring |

### Regole real-time (valgono per qualunque host)

- Il thread audio non alloca, non blocca e non libera memoria: i drop di `SampleBuffer`/`ChannelProgram`
  vengono spediti a un thread GC (`sample_gc_tx` / `prog_gc_tx`), creato da `AudioEngine::new`.
- Tutte le modifiche di stato arrivano via `AudioCommand` su un canale `crossbeam` bounded:
  usare sempre `try_send` (come fa `AudioEngine::send`). Se il canale è pieno il comando viene scartato.
- La lettura di stato dal thread audio verso l'esterno avviene **solo** via `SharedTelemetry` (atomics).
- `AudioEngine.shadow_channels` / `shadow_bus_cfg` sono la copia lato control-plane, usata per
  ricostruire lo stream al cambio di device: aggiornala insieme al comando (vedi `apply_channel_program`
  in `lib.rs`), altrimenti al prossimo `configure()` le modifiche si perdono.

---

## 2. Rendere il crate embeddabile [DA AGGIUNGERE]

### 2.1 Esportare i moduli

In `src-tauri/src/lib.rs`:

```rust
pub mod audio_engine;
pub mod bank_manager;
pub mod e4b_importer;
pub mod midi_router;
pub mod modulation_matrix;
pub mod voice_engine;
pub mod zplane_filter;
```

`Cargo.toml` espone già `crate-type = ["staticlib", "cdylib", "rlib"]` con nome lib
`sycore_z16_lib`, quindi dopo questa modifica il crate è utilizzabile come dipendenza `rlib`.

### 2.2 Separare Tauri dietro una feature

Oggi `tauri` e `tauri-plugin-dialog` sono dipendenze obbligatorie. Per un host headless:

```toml
[dependencies]
tauri = { version = "2", features = [], optional = true }
tauri-plugin-dialog = { version = "2", optional = true }

[features]
default = ["app", "custom-protocol"]
app = ["dep:tauri", "dep:tauri-plugin-dialog"]
custom-protocol = ["app", "tauri/custom-protocol"]
asio = ["cpal/asio"]
jack = ["cpal/jack"]
```

e in `lib.rs` racchiudere comandi IPC, `AppState` e `run()` in `#[cfg(feature = "app")]`
(anche `main.rs` va compilato solo con `app`, es. `required-features = ["app"]` su un `[[bin]]`).

Dipendenza dall'host:

```toml
[dependencies]
sycore-z16 = { path = "../sycore-z16/src-tauri", default-features = false }
# opzionale: sycore-z16 = { ..., features = ["asio"] }
```

> `tauri-build` in `build.rs` gira comunque; con `default-features = false` va reso condizionale
> (`if std::env::var("CARGO_FEATURE_APP").is_ok() { tauri_build::build() }`).

---

## 3. Scenario A — Host Rust, il motore gestisce device audio e MIDI

È il modo più rapido: si riusa `AudioEngine` (stream `cpal`) e `MidiRouter` (`midir`) così come sono,
replicando quello che fa `run()` in `lib.rs`.

```rust
use std::{path::PathBuf, sync::{Arc, Mutex}, thread};
use crossbeam_channel::bounded;
use sycore_z16_lib::{
    audio_engine::{AudioCommand, AudioCpuConfig, AudioEngine},
    bank_manager::BankManager,
    midi_router::MidiRouter,
};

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
    thread::spawn(move || {
        while let Ok((ch, bank_sel, pc)) = pc_rx.recv() {
            if let Ok((_idx, prog)) =
                bank_pc.lock().unwrap().load_preset_by_pc(bank_sel as usize, pc as usize)
            {
                // stessa logica di apply_channel_program() in lib.rs
                {
                    let mut chs = audio_pc.shadow_channels.lock().unwrap();
                    chs[ch].mix.aux_a_send = prog.fx.master_fx1_send.clamp(0.0, 1.0);
                    chs[ch].mix.aux_b_send = prog.fx.master_fx2_send.clamp(0.0, 1.0);
                    chs[ch].program = prog.clone();
                }
                audio_pc.send(AudioCommand::SetChannelProgram { channel: ch, program: Arc::new(prog) });
            }
        }
    });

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

### 4.1 Messaggi supportati (implementazione in `midi_router.rs`)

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

### 4.2 MIDI dall'host invece che da una porta hardware [DA AGGIUNGERE]

Se l'host riceve già il MIDI (DAW, sequencer interno, rete, porta virtuale) non serve aprire una porta
`midir`. Due strade:

**a) Comandi diretti** — l'host traduce da sé gli eventi:

```rust
audio.send(AudioCommand::NoteOn { channel: 0, note: 60, velocity: 100 });
audio.send(AudioCommand::NoteOff { channel: 0, note: 60 });
audio.send(AudioCommand::PitchBend { channel: 0, value: 0.25 });
audio.send(AudioCommand::Panic);
```

**b) Byte MIDI raw** (consigliato, preserva Bank Select, Learn, clock, log) — estrarre il corpo della
closure di `connect_input` in un parser riusabile:

```rust
// midi_router.rs
pub struct MidiParser {
    cmd_tx: Sender<AudioCommand>,
    pc_tx: Sender<(usize, u16, u8)>,
    telemetry: Arc<SharedTelemetry>,
    last_clock: Option<Instant>,
    smoothed_bpm: f32,
    clock_ticks: u32,
    bank_msb: [u8; 16],
    bank_lsb: [u8; 16],
}

impl MidiParser {
    pub fn new(cmd_tx: Sender<AudioCommand>, pc_tx: Sender<(usize, u16, u8)>,
               telemetry: Arc<SharedTelemetry>) -> Self { /* ... */ }

    /// Un messaggio MIDI completo (running status già risolto).
    pub fn handle(&mut self, msg: &[u8]) { /* corpo attuale della closure */ }
}
```

`connect_input` diventa `let mut p = MidiParser::new(...); midi_in.connect(..., move |_, msg, _| p.handle(msg), ())`,
e l'host chiama `parser.handle(&bytes)` per ogni evento. Il parser non è `Sync`: un'istanza per sorgente
MIDI, chiamata da un solo thread.

> Timing: oggi gli eventi sono applicati all'inizio del blocco audio successivo (`drain_commands()`),
> quindi la quantizzazione temporale è pari al buffer size (es. 256 frame @ 48 kHz ≈ 5,3 ms).
> Per un timing sample-accurate servirebbe un offset per evento in `AudioCommand` — non implementato.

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

### 5.4 Audio pilotato dall'host (pull render) [DA AGGIUNGERE]

Se l'host possiede già lo stream audio (mixer RackSynth, plugin VST/CLAP, JUCE, render offline) il motore
non deve aprire un device: l'host chiama un `render()` dal proprio callback. Tutto il DSP è già in
`RtDspState::render_block_f32(&mut self, &mut [f32])`; manca solo un costruttore pubblico che non tocchi `cpal`.

Proposta in `audio_engine.rs`:

```rust
/// Motore senza device: il chiamante possiede il thread audio.
pub struct HeadlessRenderer { rt: RtDspState }

impl HeadlessRenderer {
    /// Chiamare UNA volta dal thread audio dell'host (o prima di avviarlo).
    pub fn render(&mut self, interleaved_out: &mut [f32]) {
        self.rt.render_block_f32(interleaved_out);
    }
}

impl AudioEngine {
    /// Come new(), ma senza chiamare configure(): nessuno stream cpal.
    pub fn new_headless(initial: [ChannelRuntime; NUM_CHANNELS], cpu: AudioCpuConfig) -> Self;

    /// Crea il renderer per (sample_rate, canali di uscita) — riusa la stessa logica di configure()
    /// per costruire RtDspState (cmd_rx clonato, snapshot shadow, macro, bpm, GC tx, telemetry).
    pub fn create_renderer(&self, sample_rate: u32, out_channels: usize) -> HeadlessRenderer;
}
```

Uso:

```rust
let engine = Arc::new(AudioEngine::new_headless(initial, AudioCpuConfig::default()));
let mut renderer = engine.create_renderer(48_000, 2);

// nel callback audio dell'host:
fn process(out: &mut [f32]) { renderer.render(out); }

// MIDI dall'host (thread qualsiasi):
parser.handle(&[0x90, 60, 100]);
```

Vincoli:

- Un solo `HeadlessRenderer` attivo per engine (condividono lo stesso `cmd_rx`: con due renderer i
  comandi verrebbero divisi tra loro).
- Al cambio di sample rate o numero canali: scartare il renderer e crearne uno nuovo (equivalente a
  `configure()`), fuori dal thread audio.
- Uscite non interleaved (plugin): renderizzare in uno scratch interleaved pre-allocato e de-interleavare.
- I DSP worker multi-core vengono creati da `RtDspState::new`: in un plugin conviene `dsp_threads: 1`
  per non competere con il thread pool del DAW.
- Telemetria e CPU% continuano a funzionare (budget calcolato su `frames / sample_rate`).

---

## 6. Scenario B — Host C / C++ via C ABI [DA AGGIUNGERE]

Il crate produce già `staticlib` e `cdylib`. Basta un modulo `ffi.rs` sottile sopra lo Scenario 5.4:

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

- [ ] `pub mod` sui moduli e feature `app` per Tauri (sez. 2)
- [ ] Data dir scrivibile per `BankManager` (crea `presets/`, `banks/`, `multis/`)
- [ ] Worker Program Change avviato, altrimenti `0xC0` è ignorato
- [ ] Ogni modifica di stato: aggiornare `shadow_*` **e** inviare l'`AudioCommand`
- [ ] Device di uscita: verificare `get_hardware_info().active_channels` e `downmix_to_main`
- [ ] Tenere vivi `AudioEngine` (stream) e `MidiRouter` (connessione) per tutta la sessione
- [ ] Host-driven audio: un solo `HeadlessRenderer`, ricreato al cambio SR/canali, mai dal thread audio
- [ ] Plugin/DAW: `dsp_threads = 1`, `app_max_cores = 0` (non toccare l'affinity del processo host)
- [ ] `AudioCommand::Panic` alla chiusura/stop trasporto
