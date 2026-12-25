# Vista PERFORMANCE: proposta

Stato: **passi 1, 2 e 3 fatti** (2026-12-24, ramo `performance`), da provare. La pagina
segue ora `docs/performance_panel.md` (8 + 8 pad, sequenze per parte, MIDI Learn, performance salvate).
Rispetto alla proposta c'è in più l'interruttore PERFORMANCE ON / OFF; nel plugin PLAY funziona anche a DAW
ferma, e le battute si contano da dove la DAW parte.

## Idea

Una pagina da usare mentre si suona, anche su uno schermo touch: un PLAY / STOP generale e un pad
grande per ogni parte scelta. **Si tocca il pad e la parte entra; si ritocca ed esce, a tempo.**

```
┌────────────────────────────────────────────────────────────────────────────┐
│ ▶ PLAY     120.0 BPM     BATTUTA 12 · ●○○○     CAMBIO: 1 BATTUTA ▾   MODIFICA │
├──────────────────┬──────────────────┬──────────────────┬───────────────────┤
│ DRUMS            │ 01               │ 02               │ 04                │
│ Z16 Synth Kit    │ Analog Sub Bass  │ Halo Seq 1       │ Golden Cathedral  │
│ ■ ATTIVO         │ ■ ATTIVO         │ ◌ ENTRA TRA 2    │ □ SPENTO          │
│ Pattern B        │ SEQ  ▮▮▮▯▯▯▯▯    │ SEQ              │ DAL VIVO          │
├──────────────────┼──────────────────┼──────────────────┼───────────────────┤
│ 05               │ 07               │        +         │                   │
│ Orbit Drone      │ Oracle Viper     │  AGGIUNGI PARTE  │                   │
│ □ SPENTO         │ ■ ATTIVO         │                  │                   │
└──────────────────┴──────────────────┴──────────────────┴───────────────────┘
```

## Come si comporta

### PLAY / STOP generale
- **PLAY** avvia insieme, sullo stesso primo battito, la Drum Machine (se il suo pad è attivo) e tutte
  le parti attive con sequencer.
- **STOP** ferma tutto e rilascia le note tenute. I pad restano come sono: al PLAY successivo si
  riparte con gli stessi.
- A trasporto fermo i pad si possono già accendere e spegnere, per preparare l'inizio.

### I pad
- **+ AGGIUNGI PARTE** mostra le 16 parti con il loro preset; se ne scelgono quante si vuole.
  **MODIFICA** permette di togliere, riordinare e colorare i pad. Fuori da MODIFICA un tocco non può
  mai cancellare niente.
- Tocco = accendi / spegni. Più dita insieme cambiano più parti nello stesso momento.
- Il cambio avviene all'inizio della battuta successiva; nel frattempo il pad lampeggia e mostra quanto
  manca. Un secondo tocco prima di allora annulla. **CAMBIO** si può mettere su SUBITO, 1, 2 o 4 battute.
- Ci sono due tipi di pad, scelti da soli:

| Parte | Acceso | Spento |
|---|---|---|
| **Con SEQ armato** | la sequenza parte dal passo 1 | la sequenza si ferma, le code suonano fino in fondo |
| **Dal vivo** (senza SEQ) | risponde alla tastiera | ignora le note nuove, quelle in corso finiscono |

- **DRUMS** è un pad a sé, con sotto i pattern A–H.

### SEQ armato → TRANSPORT
Quando una parte entra nella performance con il SEQ armato, il suo trigger diventa **TRANSPORT** da solo.

Propongo di farlo **senza modificare il preset**: finché la parte è nella performance il motore la
tratta come TRANSPORT; tolta da lì, torna al trigger che aveva (MANUAL o KEY). Se invece cambiassimo il
preset, risulterebbe modificato (`*`) e, salvandolo, non partirebbe più come prima.

Armando il SEQ di una parte già presente, il suo pad diventa di tipo sequencer. KEY FOLLOW continua a
funzionare: la tastiera traspone la sequenza.

## Cosa c'è già e cosa manca

| Serve | Oggi |
|---|---|
| Avviare insieme sequencer e batteria | **C'è**: `SeqTransport` avvia drums e sequencer in TRANSPORT sullo stesso campione |
| Sequencer che segue SEQ armato | **C'è**: `transport_seqs` |
| Trigger TRANSPORT solo per la performance | Da fare: una maschera delle parti nel motore |
| Entrate e uscite a battuta | **Manca** per i sequencer (la Drum Machine le ha per i pattern). Serve un contatore di battute comune, che vada anche a batteria ferma |
| Spegnere una parte lasciando le code | **Manca**: il MUTE del mixer taglia di netto anche riverberi e delay, quindi non si può riusare |
| Pagina, pad touch, salvataggio | Da fare |

## Passi

1. **Motore** (`core/`): contatore di battute, stato di ogni pad (spento, in attesa, attivo, in uscita),
   trigger TRANSPORT temporaneo, ingresso e uscita a tempo. Con test: partenza sullo stesso campione,
   entrata esatta a inizio battuta, annullamento, nessuna nota appesa, clock interno ed esterno.
2. **Pagina**: PLAY, BPM, battuta, griglia dei pad, MODIFICA. Pad grandi, multi-touch, stato
   riconoscibile anche senza il colore. **Qui è già usabile.**
3. **Salvataggio**: nella sessione, nel Multi-Setup e nel progetto della DAW. I file vecchi si aprono
   come prima, senza performance.
4. **Aggiunte, se ti servono**: volume e un macro su ogni pad; MIDI Learn di PLAY e pad (il sistema
   della Drum Machine è riutilizzabile); scene, cioè gruppi di pad richiamati con un tocco. Le luci di
   ritorno sui controller tipo Launchpad richiedono l'uscita MIDI, che oggi non c'è: lavoro a parte.

## Punti a cui stare attenti
- **Plugin:** il PLAY appartiene alla DAW e il plugin non può avviarla. Lì il pulsante mostrerebbe solo
  lo stato, mentre i pad funzionerebbero uguali, agganciati alle battute della DAW.
- **Barra dei pulsanti:** alla larghezza minima restano circa 40 px. Per far entrare PERFORM,
  MANUAL ↗ diventerebbe un **?**.
- **Battuta:** per ora 4/4, come la Drum Machine.
- **Sequenze di lunghezza diversa:** ogni sequenza riparte dal passo 1 quando entra il suo pad. Due
  sequenze da 12 e 16 passi si sfasano, come già succede oggi: è il bello dei poliritmi.

## Da decidere

| # | Domanda | Proposta |
|---|---|---|
| 1 | TRANSPORT automatico: temporaneo o scritto nel preset? | Temporaneo |
| 2 | Quando cambia un pad? | Alla battuta successiva, regolabile |
| 3 | Pad spento di una parte dal vivo: ignora la tastiera o abbassa solo il volume? | Ignora la tastiera, le code finiscono |
| 4 | Quanti pad visibili? | Fino a 16 + DRUMS, che si ingrandiscono se sono pochi |
| 5 | Prima o dopo la 0.9.0? | **Dopo, nella 0.10**: tocca il cuore del sequencer e la 0.9.0 è quasi pronta |


## Decisioni

1. OK Temporaneo
2. alla battuta, alla misura successiva 
3. Ignora la tastiera
4. OK proposta
5. dopo la 0.9.0 ma la farei in una branch per poterla provare