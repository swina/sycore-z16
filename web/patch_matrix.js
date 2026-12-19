// ============================================================================
// SY.CORE Z-16 — VISUAL PATCH-BAY MODULATION MATRIX (patch_matrix.js)
// ============================================================================

(function () {
  const MAX_CORDS = 24;

  let Z16_SOURCES = [
    { id: "Lfo1", label: "LFO 1", group: "LFO Oscillators", color: "#f59e0b" },
    { id: "Lfo2", label: "LFO 2", group: "LFO Oscillators", color: "#fbbf24" },
    { id: "Env1", label: "ENV 1 Amp", group: "DADSR Envelopes", color: "#38bdf8" },
    { id: "Env2", label: "ENV 2 Filter", group: "DADSR Envelopes", color: "#0ea5e9" },
    { id: "Env3", label: "ENV 3 Aux", group: "DADSR Envelopes", color: "#0284c7" },
    { id: "ModWheel", label: "Mod Wheel (CC1)", group: "Control & Perf", color: "#a855f7" },
    { id: "Velocity", label: "Velocity", group: "Control & Perf", color: "#c084fc" },
    { id: "KeyTrack", label: "Key Track", group: "Control & Perf", color: "#818cf8" },
    { id: "Aftertouch", label: "Aftertouch", group: "Control & Perf", color: "#e879f9" },
    { id: "MidiA", label: "MIDI A (CC20)", group: "Hardware Macros", color: "#10b981" },
    { id: "MidiB", label: "MIDI B (CC21)", group: "Hardware Macros", color: "#34d399" },
    { id: "MidiC", label: "MIDI C (CC22)", group: "Hardware Macros", color: "#059669" },
    { id: "MidiD", label: "MIDI D (CC23)", group: "Hardware Macros", color: "#6ee7b7" },
    { id: "MidiE", label: "MIDI E (CC24)", group: "Hardware Macros", color: "#10b981" },
    { id: "MidiF", label: "MIDI F (CC25)", group: "Hardware Macros", color: "#34d399" },
    { id: "MidiG", label: "MIDI G (CC26)", group: "Hardware Macros", color: "#059669" },
    { id: "MidiH", label: "MIDI H (CC27)", group: "Hardware Macros", color: "#6ee7b7" },
    { id: "MidiI", label: "MIDI I (CC28)", group: "Hardware Macros", color: "#14b8a6" },
    { id: "MidiJ", label: "MIDI J (CC29)", group: "Hardware Macros", color: "#2dd4bf" },
    { id: "MidiK", label: "MIDI K (CC30)", group: "Hardware Macros", color: "#14b8a6" },
    { id: "MidiL", label: "MIDI L (CC31)", group: "Hardware Macros", color: "#2dd4bf" },
    { id: "MidiM", label: "MIDI M (CC32)", group: "Hardware Macros", color: "#0d9488" },
    { id: "MidiN", label: "MIDI N (CC33)", group: "Hardware Macros", color: "#5eead4" },
    { id: "MidiO", label: "MIDI O (CC34)", group: "Hardware Macros", color: "#0d9488" },
    { id: "MidiP", label: "MIDI P (CC35)", group: "Hardware Macros", color: "#5eead4" },
    { id: "SeqP1", label: "SEQ P1", group: "Step Sequencer", color: "#f43f5e" },
    { id: "SeqP2", label: "SEQ P2", group: "Step Sequencer", color: "#fb7185" },
    { id: "SeqP3", label: "SEQ P3", group: "Step Sequencer", color: "#f43f5e" },
    { id: "SeqP4", label: "SEQ P4", group: "Step Sequencer", color: "#fb7185" },
    { id: "SeqP5", label: "SEQ P5", group: "Step Sequencer", color: "#e11d48" },
    { id: "SeqP6", label: "SEQ P6", group: "Step Sequencer", color: "#fda4af" },
    { id: "SeqP7", label: "SEQ P7", group: "Step Sequencer", color: "#e11d48" },
    { id: "SeqP8", label: "SEQ P8", group: "Step Sequencer", color: "#fda4af" }
  ];

  let Z16_BASE_DESTS = [
    { id: "FilterCutoff", label: "VCF Filter Cutoff", group: "Z-Plane Filter", color: "#ef4444" },
    { id: "FilterResonance", label: "VCF Resonance", group: "Z-Plane Filter", color: "#f97316" },
    { id: "FilterMorph", label: "Z-Plane Morph A<->B", group: "Z-Plane Filter", color: "#f59e0b" },
    { id: "FilterDrive", label: "VCF Drive / Saturation", group: "Z-Plane Filter", color: "#eab308" },
    { id: "Pitch", label: "Osc Pitch (+/-12 st)", group: "Oscillators & Voice", color: "#3b82f6" },
    { id: "AmpLevel", label: "Amp Level", group: "Oscillators & Voice", color: "#06b6d4" },
    { id: "Pan", label: "Stereo Pan", group: "Oscillators & Voice", color: "#14b8a6" },
    { id: "SampleStart", label: "Sample Start Offset", group: "Oscillators & Voice", color: "#0284c7" },
    { id: "SynthSub", label: "Synth Sub Level", group: "Oscillators & Voice", color: "#2563eb" },
    { id: "SynthNoise", label: "Synth Noise Level", group: "Oscillators & Voice", color: "#4f46e5" },
    { id: "SynthDetune", label: "Osc Detune", group: "Oscillators & Voice", color: "#6366f1" },
    { id: "SynthFmAmount", label: "FM Amount", group: "Oscillators & Voice", color: "#8b5cf6" },
    { id: "SynthFmRatio", label: "FM Ratio", group: "Oscillators & Voice", color: "#7c3aed" },
    { id: "SlideTime", label: "Slide Time", group: "Oscillators & Voice", color: "#0ea5e9" },
    { id: "Lfo1Rate", label: "LFO 1 Rate", group: "Modulation", color: "#ec4899" },
    { id: "Lfo2Rate", label: "LFO 2 Rate", group: "Modulation", color: "#d946ef" },
    { id: "AuxASend", label: "Master FX 1 (Aux A)", group: "Effects & Sends", color: "#10b981" },
    { id: "AuxASendScale", label: "Master FX 1 Scale", group: "Effects & Sends", color: "#059669" },
    { id: "AuxBSend", label: "Master FX 2 (Aux B)", group: "Effects & Sends", color: "#22c55e" },
    { id: "AuxBSendScale", label: "Master FX 2 Scale", group: "Effects & Sends", color: "#16a34a" },
    { id: "InsertFx1Mix", label: "Preset FX 1 Mix", group: "Effects & Sends", color: "#84cc16" },
    { id: "InsertFx1MixScale", label: "Preset FX 1 Mix Scale", group: "Effects & Sends", color: "#65a30d" },
    { id: "InsertFx1Param", label: "Preset FX 1 Param 1", group: "Effects & Sends", color: "#4d7c0f" },
    { id: "InsertFx2Mix", label: "Preset FX 2 Mix", group: "Effects & Sends", color: "#a3e635" },
    { id: "InsertFx2MixScale", label: "Preset FX 2 Mix Scale", group: "Effects & Sends", color: "#65a30d" },
    { id: "InsertFx2Param", label: "Preset FX 2 Param 1", group: "Effects & Sends", color: "#4d7c0f" }
  ];

  // Align the bay with the host's real source / destination lists ([id, label] pairs):
  // ids the engine doesn't know are dropped, missing ones are added with a generic group.
  const FALLBACK_COLORS = ["#94a3b8", "#a78bfa", "#f472b6", "#fbbf24", "#2dd4bf"];
  function destGroupFor(id) {
    if (/^Env\d/.test(id)) return "DADSR Envelopes";
    if (/^Lfo\d/.test(id)) return "Modulation";
    if (/^Synth/.test(id)) return "Oscillators & Voice";
    return "Other";
  }
  function mergeCatalog(base, list, groupFn) {
    if (!Array.isArray(list) || !list.length) return base;
    const ids = new Set(list.map((e) => e[0]));
    const out = base.filter((b) => ids.has(b.id));
    list.forEach((entry, i) => {
      const id = entry[0];
      if (!id || id === "Off" || /^Coo?rd\d+$/i.test(id) || out.some((b) => b.id === id)) return;
      out.push({ id: id, label: entry[1] || id, group: groupFn(id), color: FALLBACK_COLORS[i % FALLBACK_COLORS.length] });
    });
    // keep each group together so the picker headers stay contiguous
    const order = [];
    out.forEach((o) => { if (!order.includes(o.group)) order.push(o.group); });
    return order.flatMap((g) => out.filter((o) => o.group === g));
  }

  // Normalize any Coord/Cord naming variant (Coord01, Coord1, Cord01, Cord1 -> Coord01..Coord24)
  function normalizeCoordId(id) {
    if (!id) return id;
    const m = String(id).match(/^Coo?rd0?(\d+)$/i);
    if (m) {
      const n = parseInt(m[1], 10);
      if (n >= 1 && n <= MAX_CORDS) {
        return "Coord" + String(n).padStart(2, "0");
      }
    }
    return id;
  }

  function getCoordIndex(id) {
    const norm = normalizeCoordId(id);
    const m = String(norm).match(/^Coord(\d{2})$/);
    return m ? parseInt(m[1], 10) - 1 : -1;
  }

  const S = {
    wrap: "display:flex;flex-direction:row;justify-content:space-between;align-items:flex-start;width:100%;min-width:760px;background:#0b0e14;border:1px solid #1e293b;border-radius:8px;padding:16px;position:relative;min-height:460px;user-select:none;box-sizing:border-box;",
    colLeft: "display:flex;flex-direction:column;gap:8px;width:280px;min-width:280px;max-width:280px;flex:0 0 280px;z-index:3;position:relative;",
    colRight: "display:flex;flex-direction:column;gap:8px;width:280px;min-width:280px;max-width:280px;flex:0 0 280px;margin-left:auto;z-index:3;position:relative;",
    bay: "flex:1 1 auto;min-width:200px;height:100%;position:relative;pointer-events:none;"
  };

  const CSS = [
    ".z16-pb-hdr { display: flex; justify-content: space-between; align-items: center; margin-bottom: 6px; color: #cbd5e1; font-size: 12px; font-weight: 700; }",
    ".z16-pb-add { background: #1e293b; color: #e2e8f0; border: 1px solid #334155; border-radius: 5px; padding: 4px 10px; font-size: 11px; cursor: pointer; }",
    ".z16-pb-add:hover { background: #334155; }",
    ".z16-pb-card { display: flex; align-items: center; justify-content: space-between; background: #131822; border: 1px solid #263042; border-radius: 8px; padding: 7px 10px; transition: border-color 0.15s, box-shadow 0.15s; }",
    ".z16-pb-card.active { border-color: #38bdf8; box-shadow: 0 0 12px rgba(56, 189, 248, 0.25); }",
    ".z16-pb-side-ctrl { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 2px; min-width: 28px; flex-shrink: 0; }",
    ".z16-pb-cord-top { font-size: 9px; font-weight: 800; color: #fb923c; background: rgba(251, 146, 60, 0.14); border: 1px solid rgba(251, 146, 60, 0.4); border-radius: 3px; padding: 0 4px; line-height: 1.35; letter-spacing: 0.03em; }",
    ".z16-pb-bar { width: 3px; height: 28px; border-radius: 2px; margin: 0 8px; flex-shrink: 0; }",
    ".z16-pb-info { flex: 1; min-width: 0; }",
    ".z16-pb-title { font-size: 12px; font-weight: 700; color: #f8fafc; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }",
    ".z16-pb-sub { font-size: 10px; color: #64748b; margin-top: 2px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }",
    ".z16-pb-x { background: none; border: none; color: #64748b; cursor: pointer; font-size: 12px; padding: 1px 4px; line-height: 1; }",
    ".z16-pb-x:hover { color: #ef4444; }",
    ".z16-pb-mult { font-size: 10px; color: #94a3b8; margin: 0 6px; font-weight: 700; }",
    ".z16-pb-jack { width: 22px; height: 22px; border-radius: 50%; background: #090c10; border: 2px solid #475569; display: flex; align-items: center; justify-content: center; cursor: crosshair; flex-shrink: 0; transition: transform 0.1s, border-color 0.15s; position: relative; z-index: 4; }",
    ".z16-pb-jack::after { content: ''; width: 8px; height: 8px; border-radius: 50%; background: #1e293b; border: 1.5px solid #94a3b8; pointer-events: none; }",
    ".z16-pb-jack.connected::after { background: #f59e0b; border-color: #fef3c7; }",
    ".z16-pb-jack.selected-src { border-color: #38bdf8; transform: scale(1.18); box-shadow: 0 0 10px rgba(56, 189, 248, 0.7); }",
    ".z16-pb-jack.target-ready:hover { border-color: #34d399; transform: scale(1.18); }",
    ".z16-pb-svg { width: 100%; height: 100%; position: absolute; inset: 0; pointer-events: none; z-index: 2; overflow: visible; }",
    ".z16-pb-cable { fill: none; stroke-linecap: round; pointer-events: stroke; cursor: pointer; transition: stroke-width 0.15s, opacity 0.15s; }",
    ".z16-pb-cable:hover { stroke-width: 5 !important; opacity: 1 !important; }",
    ".z16-pb-pill { background: #1e2430; border: 1px solid #f87171; color: #ffffff; font-size: 11px; font-weight: 700; padding: 2px 8px; border-radius: 4px; position: absolute; transform: translate(-50%, -50%); z-index: 5; cursor: ns-resize; box-shadow: 0 4px 10px rgba(0, 0, 0, 0.75); white-space: nowrap; }",
    ".z16-pb-count { position: absolute; left: 50%; top: 50%; transform: translate(-50%, -50%); color: #475569; font-size: 10px; letter-spacing: 0.15em; font-weight: 700; pointer-events: none; z-index: 1; }",
    ".z16-pb-hint { position: absolute; left: 50%; top: 16px; transform: translateX(-50%); background: rgba(15, 23, 42, 0.9); border: 1px solid #334155; color: #94a3b8; font-size: 10px; padding: 4px 10px; border-radius: 4px; pointer-events: none; z-index: 4; white-space: nowrap; }",
    ".z16-pb-empty { text-align: center; padding: 24px 10px; font-size: 11px; color: #475569; border: 1px dashed #1e293b; border-radius: 6px; }",
    ".z16-pb-popover { position: absolute; z-index: 30; background: #161d29; border: 1px solid #334155; border-radius: 6px; padding: 6px; max-height: 280px; overflow-y: auto; width: 255px; box-shadow: 0 10px 25px rgba(0, 0, 0, 0.85); }",
    ".z16-pb-pop-grp { font-size: 9px; font-weight: 700; color: #38bdf8; text-transform: uppercase; letter-spacing: 0.08em; padding: 6px 8px 3px 8px; }",
    ".z16-pb-pop-item { padding: 5px 8px; font-size: 11px; color: #e2e8f0; border-radius: 4px; cursor: pointer; display: flex; justify-content: space-between; align-items: center; gap: 6px; }",
    ".z16-pb-pop-item:hover { background: #263244; }"
  ].join("\n");

  class PatchMatrixBay {
    constructor(container, callbacks) {
      this.container = container;
      this.onChange = callbacks && callbacks.onChange ? callbacks.onChange : null;
      if (callbacks && callbacks.catalog) {
        Z16_SOURCES = mergeCatalog(Z16_SOURCES, callbacks.catalog.sources, () => "Other");
        Z16_BASE_DESTS = mergeCatalog(Z16_BASE_DESTS, callbacks.catalog.dests, destGroupFor);
      }
      this.matrix = [];
      this.visibleSources = new Set();
      this.visibleDests = new Set();
      this.pendingSource = null;
      this.selectedSlotIdx = -1;

      if (!document.getElementById("z16-pb-style")) {
        const st = document.createElement("style");
        st.id = "z16-pb-style";
        st.textContent = CSS;
        document.head.appendChild(st);
      }

      window.addEventListener("resize", () => this.drawCables());
    }

    setMatrix(modMatrix) {
      const safeArr = Array.isArray(modMatrix) ? modMatrix : [];
      this.pendingSource = null;
      this.selectedSlotIdx = -1;

      this.visibleSources = new Set();
      this.visibleDests = new Set();

      this.matrix = Array.from({ length: MAX_CORDS }, (_, i) => {
        const s = safeArr[i];
        if (!s || !s.source || s.source === "Off" || !s.dest || s.dest === "Off") {
          return { source: "Off", amount: 0, dest: "Off" };
        }
        const normDest = normalizeCoordId(s.dest);
        return { source: s.source, amount: Number(s.amount) || 0, dest: normDest };
      });

      this.matrix.forEach((slot) => {
        if (slot.source !== "Off" && slot.dest !== "Off") {
          this.visibleSources.add(slot.source);
          this.visibleDests.add(slot.dest);
        }
      });

      this.render();
    }

    pruneOrphanCordTargets() {
      this.matrix.forEach((slot, idx) => {
        if (!slot.source || slot.source === "Off" || !slot.dest || slot.dest === "Off") return;
        const targetIdx = getCoordIndex(slot.dest);
        if (targetIdx >= 0 && targetIdx < MAX_CORDS) {
          const targetSlot = this.matrix[targetIdx];
          if (!targetSlot || targetSlot.source === "Off" || targetSlot.dest === "Off") {
            this.visibleDests.delete(slot.dest);
            this.matrix[idx] = { source: "Off", amount: 0, dest: "Off" };
          }
        }
      });

      Array.from(this.visibleDests).forEach((dstId) => {
        const targetIdx = getCoordIndex(dstId);
        if (targetIdx >= 0 && targetIdx < MAX_CORDS) {
          const targetSlot = this.matrix[targetIdx];
          if (!targetSlot || targetSlot.source === "Off" || targetSlot.dest === "Off") {
            this.visibleDests.delete(dstId);
          }
        }
      });
    }

    commit() {
      this.pruneOrphanCordTargets();
      if (typeof this.onChange === "function") {
        this.onChange(this.matrix.map((s) => ({ ...s })));
      }
      this.render();
    }

    addConnection(source, dest) {
      const normDest = normalizeCoordId(dest);
      const existing = this.matrix.findIndex((s) => s.source === source && s.dest === normDest);
      if (existing !== -1) {
        this.selectedSlotIdx = existing;
        this.render();
        return;
      }
      const freeIdx = this.matrix.findIndex((s) => !s.source || s.source === "Off" || !s.dest || s.dest === "Off");
      if (freeIdx === -1) {
        alert("All 24 Modulation Matrix Cords are full.");
        return;
      }
      this.matrix[freeIdx] = { source: source, dest: normDest, amount: 0.45 };
      this.visibleSources.add(source);
      this.visibleDests.add(normDest);
      this.selectedSlotIdx = freeIdx;
      this.commit();
    }

    getAllDestMeta() {
      const activeCordDests = [];
      for (let i = 0; i < MAX_CORDS; i++) {
        const slot = this.matrix[i];
        if (slot && slot.source && slot.source !== "Off" && slot.dest && slot.dest !== "Off") {
          const cordNum = String(i + 1).padStart(2, "0");
          const srcMeta = Z16_SOURCES.find((s) => s.id === slot.source);
          const srcName = srcMeta ? srcMeta.label : slot.source;
          activeCordDests.push({
            id: "Coord" + cordNum,
            label: "C" + cordNum + ": " + srcName + " -> " + slot.dest,
            group: "Active Cord Targets",
            color: "#fb923c"
          });
        }
      }
      return [...Z16_BASE_DESTS, ...activeCordDests];
    }

    render() {
      if (!this.container) return;

      const activeSlots = this.matrix
        .map((s, idx) => ({ ...s, idx: idx }))
        .filter((s) => s.source && s.source !== "Off" && s.dest && s.dest !== "Off");

      const allDests = this.getAllDestMeta();

      const srcList = Array.from(this.visibleSources).map((id) => {
        return Z16_SOURCES.find((s) => s.id === id) || { id: id, label: id, group: "Custom Source", color: "#38bdf8" };
      });

      const dstList = Array.from(this.visibleDests).map((id) => {
        const normId = normalizeCoordId(id);
        return allDests.find((d) => d.id === normId) || { id: normId, label: normId, group: "Custom Destination", color: "#fb923c" };
      });

      const srcHtml = srcList.length
        ? srcList.map((s) => {
            const conns = activeSlots.filter((c) => c.source === s.id);
            const count = conns.length;
            const isPending = this.pendingSource === s.id;
            const cordTag = conns.length > 0
              ? conns.map((c) => "C" + String(c.idx + 1).padStart(2, "0")).join(",")
              : "";
            return [
              '<div class="z16-pb-card ' + (isPending ? "active" : "") + '">',
              '  <div class="z16-pb-side-ctrl">',
              (cordTag ? '    <span class="z16-pb-cord-top" title="Assigned Cord Slot(s)">' + cordTag + '</span>' : ''),
              '    <button class="z16-pb-x" data-rm-src="' + s.id + '" title="Remove source & unpatch">✕</button>',
              '  </div>',
              '  <div class="z16-pb-bar" style="background:' + s.color + '"></div>',
              '  <div class="z16-pb-info">',
              '    <div class="z16-pb-title">' + s.label + '</div>',
              '    <div class="z16-pb-sub">' + s.group + '</div>',
              '  </div>',
              (count > 0 ? '<span class="z16-pb-mult">×' + count + '</span>' : ''),
              '  <div class="z16-pb-jack ' + (count > 0 ? "connected" : "") + ' ' + (isPending ? "selected-src" : "") + '" data-jack-src="' + s.id + '" title="Click or drag to patch"></div>',
              '</div>'
            ].join("");
          }).join("")
        : '<div class="z16-pb-empty">No active sources.<br>Click <b>+ Add Source</b> above.</div>';

      const dstHtml = dstList.length
        ? dstList.map((d) => {
            const conns = activeSlots.filter((c) => c.dest === d.id);
            const totalPct = Math.round(conns.reduce((acc, c) => acc + c.amount * 100, 0));
            const subPrefix = conns.length > 0 ? ((totalPct >= 0 ? "+" : "") + totalPct + "% · ") : "";
            const cordTag = conns.length > 0
              ? conns.map((c) => "C" + String(c.idx + 1).padStart(2, "0")).join(",")
              : "";
            return [
              '<div class="z16-pb-card">',
              '  <div class="z16-pb-jack ' + (conns.length > 0 ? "connected" : "") + ' ' + (this.pendingSource ? "target-ready" : "") + '" data-jack-dst="' + d.id + '" title="Click or drop here to patch"></div>',
              (conns.length > 0 ? '<span class="z16-pb-mult">×' + conns.length + '</span>' : ''),
              '  <div class="z16-pb-info" style="text-align:right;">',
              '    <div class="z16-pb-title">' + d.label + '</div>',
              '    <div class="z16-pb-sub">' + subPrefix + d.group + '</div>',
              '  </div>',
              '  <div class="z16-pb-bar" style="background:' + d.color + '"></div>',
              '  <div class="z16-pb-side-ctrl">',
              (cordTag ? '    <span class="z16-pb-cord-top" title="Modulating Cord Slot(s)">' + cordTag + '</span>' : ''),
              '    <button class="z16-pb-x" data-rm-dst="' + d.id + '" title="Remove destination & unpatch">✕</button>',
              '  </div>',
              '</div>'
            ].join("");
          }).join("")
        : '<div class="z16-pb-empty">No active destinations.<br>Click <b>+ Add Destination</b> above.</div>';

      const hintText = this.pendingSource
        ? "Source selected: click a Destination jack on the right"
        : "Click (or drag) from a Source jack to a Destination jack";

      this.container.innerHTML = [
        '<div id="z16-pb-root" style="' + S.wrap + '">',
        '  <div id="z16-pb-srcs" style="' + S.colLeft + '">',
        '    <div class="z16-pb-hdr">',
        '      <span>Sources (' + srcList.length + ')</span>',
        '      <button class="z16-pb-add" data-add="src">+ Add Source</button>',
        '    </div>',
        srcHtml,
        '  </div>',
        '  <div style="' + S.bay + '">',
        '    <div class="z16-pb-hint">' + hintText + '</div>',
        '    <div class="z16-pb-count">' + activeSlots.length + ' / ' + MAX_CORDS + ' CORDS</div>',
        '  </div>',
        '  <svg class="z16-pb-svg" id="z16-pb-svg"></svg>',
        '  <div id="z16-pb-dsts" style="' + S.colRight + '">',
        '    <div class="z16-pb-hdr">',
        '      <span>Destinations (' + dstList.length + ')</span>',
        '      <button class="z16-pb-add" data-add="dst">+ Add Destination</button>',
        '    </div>',
        dstHtml,
        '  </div>',
        '</div>'
      ].join("");

      this.bindEvents();
      requestAnimationFrame(() => this.drawCables());
    }

    drawCables(tempLine) {
      const root = this.container.querySelector("#z16-pb-root");
      const svg = this.container.querySelector("#z16-pb-svg");
      if (!root || !svg) return;

      const rootRect = root.getBoundingClientRect();
      if (rootRect.width === 0 || rootRect.height === 0) return;

      svg.setAttribute("viewBox", "0 0 " + rootRect.width + " " + rootRect.height);
      svg.innerHTML = "";
      root.querySelectorAll(".z16-pb-pill").forEach((el) => el.remove());

      this.matrix.forEach((slot, idx) => {
        if (!slot.source || slot.source === "Off" || !slot.dest || slot.dest === "Off") return;
        const srcEl = root.querySelector('[data-jack-src="' + slot.source + '"]');
        const dstEl = root.querySelector('[data-jack-dst="' + slot.dest + '"]');
        if (!srcEl || !dstEl) return;

        const r1 = srcEl.getBoundingClientRect();
        const r2 = dstEl.getBoundingClientRect();
        const x1 = r1.left + r1.width / 2 - rootRect.left;
        const y1 = r1.top + r1.height / 2 - rootRect.top;
        const x2 = r2.left + r2.width / 2 - rootRect.left;
        const y2 = r2.top + r2.height / 2 - rootRect.top;

        const sag = 35 + Math.abs(y2 - y1) * 0.12;
        const cx1 = x1 + (x2 - x1) * 0.35;
        const cy1 = y1 + sag;
        const cx2 = x1 + (x2 - x1) * 0.65;
        const cy2 = y2 + sag;

        const isSel = idx === this.selectedSlotIdx;
        const srcMeta = Z16_SOURCES.find((s) => s.id === slot.source);
        const color = isSel ? "#f87171" : (srcMeta ? srcMeta.color : "#38bdf8");

        const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
        path.setAttribute("d", "M " + x1 + " " + y1 + " C " + cx1 + " " + cy1 + ", " + cx2 + " " + cy2 + ", " + x2 + " " + y2);
        path.setAttribute("class", "z16-pb-cable");
        path.setAttribute("stroke", color);
        path.setAttribute("stroke-width", isSel ? "4.5" : "3");
        path.setAttribute("opacity", isSel ? "1" : "0.78");

        path.addEventListener("click", (e) => {
          e.stopPropagation();
          this.selectedSlotIdx = idx;
          this.render();
        });

        path.addEventListener("dblclick", (e) => {
          e.stopPropagation();
          this.matrix[idx] = { source: "Off", amount: 0, dest: "Off" };
          if (this.selectedSlotIdx === idx) this.selectedSlotIdx = -1;
          this.commit();
        });

        svg.appendChild(path);

        if (isSel) {
          const midX = (x1 + x2) / 2;
          const midY = 0.125 * y1 + 0.375 * cy1 + 0.375 * cy2 + 0.125 * y2;
          const pill = document.createElement("div");
          pill.className = "z16-pb-pill";
          pill.style.left = midX + "px";
          pill.style.top = midY + "px";
          const pct = Math.round(slot.amount * 100);
          const cordLabel = "C" + String(idx + 1).padStart(2, "0");
          pill.textContent = cordLabel + " · " + (pct > 0 ? "+" : "") + pct + "%";
          pill.title = "Drag up/down to adjust depth · Double-click cable to unpatch";

          pill.addEventListener("mousedown", (ev) => {
            ev.stopPropagation();
            const startY = ev.clientY;
            const startAmt = this.matrix[idx].amount;
            const onMove = (mEv) => {
              const delta = (startY - mEv.clientY) / 140;
              this.matrix[idx].amount = Math.max(-1, Math.min(1, Number((startAmt + delta).toFixed(2))));
              const p = Math.round(this.matrix[idx].amount * 100);
              pill.textContent = cordLabel + " · " + (p > 0 ? "+" : "") + p + "%";
            };
            const onUp = () => {
              window.removeEventListener("mousemove", onMove);
              window.removeEventListener("mouseup", onUp);
              this.commit();
            };
            window.addEventListener("mousemove", onMove);
            window.addEventListener("mouseup", onUp);
          });

          root.appendChild(pill);
        }
      });

      if (tempLine) {
        const dragPath = document.createElementNS("http://www.w3.org/2000/svg", "path");
        const { x1, y1, x2, y2 } = tempLine;
        const cx1 = x1 + (x2 - x1) * 0.4;
        const cy1 = y1 + 30;
        const cx2 = x1 + (x2 - x1) * 0.6;
        const cy2 = y2 + 30;
        dragPath.setAttribute("d", "M " + x1 + " " + y1 + " C " + cx1 + " " + cy1 + ", " + cx2 + " " + cy2 + ", " + x2 + " " + y2);
        dragPath.setAttribute("fill", "none");
        dragPath.setAttribute("stroke", "#38bdf8");
        dragPath.setAttribute("stroke-width", "3");
        dragPath.setAttribute("stroke-dasharray", "6 4");
        dragPath.setAttribute("pointer-events", "none");
        svg.appendChild(dragPath);
      }
    }

    bindEvents() {
      const root = this.container.querySelector("#z16-pb-root");
      if (!root) return;

      root.querySelectorAll("[data-jack-src]").forEach((el) => {
        el.addEventListener("mousedown", (e) => {
          e.stopPropagation();
          const srcId = el.getAttribute("data-jack-src");
          const rootRect = root.getBoundingClientRect();
          const r1 = el.getBoundingClientRect();
          const x1 = r1.left + r1.width / 2 - rootRect.left;
          const y1 = r1.top + r1.height / 2 - rootRect.top;
          let moved = false;

          const onMove = (mEv) => {
            moved = true;
            const x2 = mEv.clientX - rootRect.left;
            const y2 = mEv.clientY - rootRect.top;
            this.drawCables({ x1, y1, x2, y2 });
          };

          const onUp = (uEv) => {
            window.removeEventListener("mousemove", onMove);
            window.removeEventListener("mouseup", onUp);
            if (moved) {
              const targetEl = document.elementFromPoint(uEv.clientX, uEv.clientY);
              const dstJack = targetEl ? targetEl.closest("[data-jack-dst]") : null;
              if (dstJack) {
                const dstId = dstJack.getAttribute("data-jack-dst");
                this.pendingSource = null;
                this.addConnection(srcId, dstId);
                return;
              }
              this.drawCables();
            } else {
              this.pendingSource = this.pendingSource === srcId ? null : srcId;
              this.render();
            }
          };

          window.addEventListener("mousemove", onMove);
          window.addEventListener("mouseup", onUp);
        });
      });

      root.querySelectorAll("[data-jack-dst]").forEach((el) => {
        el.addEventListener("click", (e) => {
          e.stopPropagation();
          if (!this.pendingSource) return;
          const dstId = el.getAttribute("data-jack-dst");
          const srcId = this.pendingSource;
          this.pendingSource = null;
          this.addConnection(srcId, dstId);
        });
      });

      root.querySelectorAll("[data-rm-src]").forEach((el) => {
        el.addEventListener("click", (e) => {
          e.stopPropagation();
          const id = el.getAttribute("data-rm-src");
          this.visibleSources.delete(id);
          this.matrix = this.matrix.map((s) => (s.source === id ? { source: "Off", amount: 0, dest: "Off" } : s));
          this.commit();
        });
      });

      root.querySelectorAll("[data-rm-dst]").forEach((el) => {
        el.addEventListener("click", (e) => {
          e.stopPropagation();
          const id = el.getAttribute("data-rm-dst");
          this.visibleDests.delete(id);
          this.matrix = this.matrix.map((s) => (s.dest === id ? { source: "Off", amount: 0, dest: "Off" } : s));
          this.commit();
        });
      });

      root.querySelectorAll("[data-add]").forEach((btn) => {
        btn.addEventListener("click", (e) => {
          e.stopPropagation();
          root.querySelectorAll(".z16-pb-popover").forEach((p) => p.remove());
          const type = btn.getAttribute("data-add");
          const pool = type === "src"
            ? Z16_SOURCES.filter((s) => !this.visibleSources.has(s.id))
            : this.getAllDestMeta().filter((d) => !this.visibleDests.has(d.id));

          const pop = document.createElement("div");
          pop.className = "z16-pb-popover";
          pop.style.top = "42px";
          if (type === "src") pop.style.left = "14px";
          else pop.style.right = "14px";

          if (!pool.length) {
            pop.innerHTML = '<div style="padding:8px;font-size:11px;color:#64748b;">All available targets are already visible</div>';
          } else {
            let lastGroup = "";
            pop.innerHTML = pool.map((item) => {
              const grpHdr = item.group !== lastGroup
                ? '<div class="z16-pb-pop-grp">' + item.group + '</div>'
                : "";
              lastGroup = item.group;
              return grpHdr + '<div class="z16-pb-pop-item" data-pick="' + item.id + '"><span>' + item.label + '</span></div>';
            }).join("");
          }

          pop.querySelectorAll("[data-pick]").forEach((it) => {
            it.addEventListener("click", (ev) => {
              ev.stopPropagation();
              const id = it.getAttribute("data-pick");
              if (type === "src") this.visibleSources.add(id);
              else this.visibleDests.add(id);
              this.render();
            });
          });
          root.appendChild(pop);
        });
      });

      root.addEventListener("click", () => {
        root.querySelectorAll(".z16-pb-popover").forEach((p) => p.remove());
      });
    }
  }

  window.Z16PatchBay = PatchMatrixBay;
  // Shared source / destination catalog (after the host merge) for the other matrix views
  window.Z16ModCatalog = {
    sources: () => Z16_SOURCES,
    dests: () => Z16_BASE_DESTS,
    normalizeCoordId: normalizeCoordId,
    getCoordIndex: getCoordIndex,
    maxCords: MAX_CORDS
  };
})();
