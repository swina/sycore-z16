// ============================================================================
// SY.CORE Z-16 — PIN MATRIX MODULATION VIEW (pin_matrix.js)
// Rows = sources, columns = destinations, a pin at each crossing = one cord.
// Click an empty crossing to patch, click a pin to select it, double-click to unpatch,
// mouse wheel / drag up-down on a pin (or the footer slider) to set the depth.
// Needs patch_matrix.js loaded first (window.Z16ModCatalog).
// ============================================================================

(function () {
  const OFF = { source: "Off", amount: 0, dest: "Off" };
  const LS_SHOW = "z16PinMatrixShow";

  const CSS = [
    ".z16-pm { background:#0b0e14; border:1px solid #1e293b; border-radius:8px; padding:12px 14px; user-select:none; box-sizing:border-box; display:flex; flex-direction:column; gap:10px; }",
    ".z16-pm-top { display:flex; align-items:center; gap:10px; font-family:var(--font-mono, monospace); font-size:10px; color:#94a3b8; }",
    ".z16-pm-top .z16-pm-count { margin-left:auto; letter-spacing:0.12em; font-weight:700; color:#64748b; }",
    ".z16-pm-seg { display:inline-flex; border:1px solid #334155; border-radius:4px; overflow:hidden; }",
    ".z16-pm-seg button { background:#131822; color:#94a3b8; border:none; padding:3px 10px; font:inherit; font-size:10px; cursor:pointer; }",
    ".z16-pm-seg button.on { background:#1e293b; color:#fbbf24; }",
    ".z16-pm-scroll { overflow:auto; max-height:calc(100vh - 290px); min-height:160px; }",
    ".z16-pm-tbl { border-collapse:separate; border-spacing:0; font-family:var(--font-mono, monospace); }",
    ".z16-pm-tbl th, .z16-pm-tbl td { padding:0; }",
    ".z16-pm-corner { position:sticky; left:0; top:0; z-index:4; background:#0b0e14; vertical-align:bottom; text-align:left; font-size:10px; color:#64748b; padding:0 10px 8px 4px !important; letter-spacing:0.06em; border-bottom:1px solid #1e293b; border-right:1px solid #1e293b; min-width:210px; }",
    ".z16-pm-col { position:sticky; top:0; z-index:3; background:#0b0e14; vertical-align:bottom; width:34px; min-width:34px; border-bottom:1px solid #1e293b; border-left:1px solid #141b26; }",
    ".z16-pm-col.hl { background:#121a26; }",
    ".z16-pm-col-in { display:flex; flex-direction:column; align-items:center; gap:4px; padding:6px 0 5px; }",
    ".z16-pm-col-lbl { writing-mode:vertical-rl; transform:rotate(180deg); font-size:10px; color:#cbd5e1; white-space:nowrap; max-height:120px; overflow:hidden; text-overflow:ellipsis; }",
    ".z16-pm-col-code { font-size:8px; color:#64748b; }",
    ".z16-pm-col-bar { width:18px; height:2px; border-radius:1px; }",
    ".z16-pm-row { position:sticky; left:0; z-index:2; background:#0b0e14; text-align:left; white-space:nowrap; padding:0 10px 0 4px !important; height:30px; border-right:1px solid #1e293b; border-top:1px solid #141b26; font-size:11px; }",
    ".z16-pm-row.hl { background:#121a26; }",
    ".z16-pm-row .dot { display:inline-block; width:6px; height:6px; border-radius:50%; margin-right:6px; vertical-align:middle; }",
    ".z16-pm-row .code { color:#64748b; font-size:9px; margin-right:6px; }",
    ".z16-pm-row .name { color:#f1f5f9; font-weight:700; }",
    ".z16-pm-grp td { position:sticky; left:0; font-size:9px; color:#38bdf8; letter-spacing:0.08em; text-transform:uppercase; padding:8px 4px 3px !important; background:#0b0e14; }",
    ".z16-pm-cell { width:34px; height:30px; text-align:center; vertical-align:middle; border-left:1px solid #141b26; border-top:1px solid #141b26; cursor:pointer; position:relative; }",
    ".z16-pm-cell.hl { background:rgba(148,163,184,0.04); }",
    ".z16-pm-cell:hover { background:rgba(56,189,248,0.10); }",
    ".z16-pm-cell .nil { display:inline-block; width:4px; height:4px; border-radius:50%; background:#334155; vertical-align:middle; }",
    ".z16-pm-cell:hover .nil { background:#38bdf8; width:6px; height:6px; }",
    ".z16-pm-cell .pin { display:inline-block; border-radius:50%; vertical-align:middle; box-sizing:border-box; cursor:ns-resize; }",
    ".z16-pm-cell .pin.neg { background:transparent !important; border:2px solid; }",
    ".z16-pm-cell.sel { outline:1.5px solid #f59e0b; outline-offset:-3px; border-radius:3px; background:rgba(245,158,11,0.08); }",
    ".z16-pm-cell.sel .pin { box-shadow:0 0 0 2px #0b0e14, 0 0 0 3.5px #f59e0b; }",
    ".z16-pm-cell .multi { position:absolute; right:2px; top:1px; font-size:7px; color:#fbbf24; }",
    ".z16-pm-foot { display:flex; align-items:center; gap:10px; min-height:28px; font-family:var(--font-mono, monospace); font-size:11px; color:#cbd5e1; border-top:1px solid #1e293b; padding-top:8px; }",
    ".z16-pm-foot .tag { font-size:9px; font-weight:800; color:#fb923c; background:rgba(251,146,60,0.14); border:1px solid rgba(251,146,60,0.4); border-radius:3px; padding:0 5px; }",
    ".z16-pm-foot input[type=range] { flex:0 1 260px; accent-color:#f59e0b; }",
    ".z16-pm-foot .amt { min-width:48px; text-align:right; color:#fbbf24; font-weight:700; }",
    ".z16-pm-foot button { background:#1e293b; color:#e2e8f0; border:1px solid #334155; border-radius:4px; padding:3px 9px; font:inherit; font-size:10px; cursor:pointer; }",
    ".z16-pm-foot button.danger:hover { border-color:#ef4444; color:#fca5a5; }",
    ".z16-pm-foot .hint { color:#64748b; font-size:10px; }",
    ".z16-pm-foot .warn { color:#fca5a5; }",
    ".z16-pm-empty { padding:30px 10px; text-align:center; color:#64748b; font-size:11px; font-family:var(--font-mono, monospace); }"
  ].join("\n");

  function esc(s) {
    return String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
  }
  const isOn = (s) => s && s.source && s.source !== "Off" && s.dest && s.dest !== "Off";
  const pad2 = (n) => String(n).padStart(2, "0");
  const fmtPct = (a) => { const p = Math.round(a * 100); return (p > 0 ? "+" : "") + p + "%"; };

  class PinMatrix {
    constructor(container, callbacks) {
      this.container = container;
      this.onChange = callbacks && callbacks.onChange ? callbacks.onChange : null;
      this.fallback = (callbacks && callbacks.catalog) || { sources: [], dests: [] };
      this.matrix = Array.from({ length: this.maxCords() }, () => ({ ...OFF }));
      this.selected = -1;
      this.show = localStorage.getItem(LS_SHOW) === "all" ? "all" : "used";
      this.message = "";
      this.wheelTimer = null;
      if (!document.getElementById("z16-pm-style")) {
        const st = document.createElement("style");
        st.id = "z16-pm-style";
        st.textContent = CSS;
        document.head.appendChild(st);
      }
    }

    cat() { return window.Z16ModCatalog || null; }
    maxCords() { return this.cat() ? this.cat().maxCords : 24; }
    norm(id) { return this.cat() ? this.cat().normalizeCoordId(id) : id; }

    sources() {
      if (this.cat()) return this.cat().sources();
      return this.fallback.sources.filter((e) => e[0] !== "Off").map((e) => ({ id: e[0], label: e[1], group: "Sources", color: "#38bdf8" }));
    }

    /** Base destinations + one column per active cord (cord-to-cord modulation). */
    dests() {
      const base = this.cat()
        ? this.cat().dests()
        : this.fallback.dests.filter((e) => e[0] !== "Off" && !/^Coo?rd/i.test(e[0])).map((e) => ({ id: e[0], label: e[1], group: "Destinations", color: "#fb923c" }));
      const srcs = this.sources();
      const cords = [];
      this.matrix.forEach((s, i) => {
        if (!isOn(s)) return;
        const sm = srcs.find((x) => x.id === s.source);
        cords.push({ id: "Coord" + pad2(i + 1), label: "Cord " + pad2(i + 1), group: "Cord Targets", color: "#fb923c",
          title: "C" + pad2(i + 1) + ": " + (sm ? sm.label : s.source) + " → " + s.dest, code: "C" + pad2(i + 1) });
      });
      return base.map((d, i) => ({ ...d, code: "D" + pad2(i + 1) })).concat(cords);
    }

    setMatrix(modMatrix) {
      const arr = Array.isArray(modMatrix) ? modMatrix : [];
      const prevSel = this.selected >= 0 ? this.matrix[this.selected] : null;
      this.matrix = Array.from({ length: this.maxCords() }, (_, i) => {
        const s = arr[i];
        return isOn(s) ? { source: s.source, amount: Number(s.amount) || 0, dest: this.norm(s.dest) } : { ...OFF };
      });
      // keep the selection when the same cord is still there (e.g. a re-sync after an edit)
      if (!(prevSel && isOn(this.matrix[this.selected]) && this.matrix[this.selected].source === prevSel.source && this.matrix[this.selected].dest === prevSel.dest)) {
        this.selected = -1;
      }
      this.render();
    }

    emit() {
      if (typeof this.onChange === "function") this.onChange(this.matrix.map((s) => ({ ...s })));
    }

    commit() {
      // a cord removed: cords that modulated it lose their target
      let changed = true;
      while (changed) {
        changed = false;
        this.matrix.forEach((s, i) => {
          if (!isOn(s)) return;
          const t = this.cat() ? this.cat().getCoordIndex(s.dest) : -1;
          if (t >= 0 && !isOn(this.matrix[t])) { this.matrix[i] = { ...OFF }; changed = true; }
        });
      }
      if (this.selected >= 0 && !isOn(this.matrix[this.selected])) this.selected = -1;
      this.emit();
      this.render();
    }

    slotsAt(src, dst) {
      const out = [];
      this.matrix.forEach((s, i) => { if (isOn(s) && s.source === src && s.dest === dst) out.push(i); });
      return out;
    }

    patch(src, dst) {
      const free = this.matrix.findIndex((s) => !isOn(s));
      if (free === -1) {
        this.message = "All " + this.maxCords() + " cords are in use: unpatch one first";
        this.render();
        return;
      }
      if (this.cat() && this.cat().getCoordIndex(dst) === free) return;
      this.matrix[free] = { source: src, dest: dst, amount: 0.45 };
      this.selected = free;
      this.message = "";
      this.commit();
    }

    unpatch(idx) {
      this.matrix[idx] = { ...OFF };
      if (this.selected === idx) this.selected = -1;
      this.commit();
    }

    pinHtml(slot, color) {
      const a = Math.abs(slot.amount);
      const size = Math.round(7 + a * 9);
      const neg = slot.amount < 0;
      return '<span class="pin' + (neg ? " neg" : "") + '" style="width:' + size + "px;height:" + size + "px;background:" + color +
        ";border-color:" + color + ";opacity:" + (0.45 + a * 0.55).toFixed(2) + '"></span>';
    }

    render() {
      if (!this.container) return;
      const allSrc = this.sources();
      const allDst = this.dests();
      const active = this.matrix.map((s, i) => ({ ...s, idx: i })).filter(isOn);
      const usedSrc = new Set(active.map((s) => s.source));
      const usedDst = new Set(active.map((s) => s.dest));
      const sel = this.selected >= 0 ? this.matrix[this.selected] : null;

      // codes follow the full catalog so they stay the same in both views
      const srcCoded = allSrc.map((s, i) => ({ ...s, code: "S" + pad2(i + 1) }));
      let rows = srcCoded;
      let cols = allDst;
      if (this.show === "used") {
        rows = srcCoded.filter((s) => usedSrc.has(s.id));
        cols = allDst.filter((d) => usedDst.has(d.id));
        // unknown ids still get a row / column
        usedSrc.forEach((id) => { if (!rows.some((r) => r.id === id)) rows.push({ id, label: id, group: "Other", color: "#94a3b8", code: "S??" }); });
        usedDst.forEach((id) => { if (!cols.some((c) => c.id === id)) cols.push({ id, label: id, group: "Other", color: "#94a3b8", code: "D??" }); });
      }

      const top = [
        '<div class="z16-pm-top">',
        '  <span>SHOW</span>',
        '  <span class="z16-pm-seg"><button data-show="used" class="' + (this.show === "used" ? "on" : "") + '">USED</button>',
        '  <button data-show="all" class="' + (this.show === "all" ? "on" : "") + '">ALL</button></span>',
        '  <span>click crossing = patch · click pin = select · double-click = unpatch · wheel / drag = depth</span>',
        '  <span class="z16-pm-count">' + active.length + " / " + this.maxCords() + " CORDS</span>",
        "</div>"
      ].join("");

      let body;
      if (!rows.length || !cols.length) {
        body = '<div class="z16-pm-empty">No cords patched yet. <button class="hw-btn" data-show="all" style="margin-left:8px;padding:2px 9px;">SHOW ALL SOURCES &amp; DESTINATIONS</button></div>';
      } else {
        const head = '<tr><th class="z16-pm-corner">SOURCE \\ DEST</th>' + cols.map((d) => {
          const hl = sel && sel.dest === d.id ? " hl" : "";
          return '<th class="z16-pm-col' + hl + '" title="' + esc((d.title || d.label) + " · " + d.group) + '"><div class="z16-pm-col-in">' +
            '<span class="z16-pm-col-lbl">' + esc(d.label) + "</span>" +
            '<span class="z16-pm-col-code">' + d.code + "</span>" +
            '<span class="z16-pm-col-bar" style="background:' + d.color + '"></span></div></th>';
        }).join("") + "</tr>";

        let lastGroup = "";
        const bodyRows = rows.map((s) => {
          let grp = "";
          if (this.show === "all" && s.group !== lastGroup) {
            grp = '<tr class="z16-pm-grp"><td colspan="' + (cols.length + 1) + '">' + esc(s.group) + "</td></tr>";
          }
          lastGroup = s.group;
          const rowHl = sel && sel.source === s.id ? " hl" : "";
          const cells = cols.map((d) => {
            const slots = this.slotsAt(s.id, d.id);
            const isSel = slots.includes(this.selected);
            const hl = sel && (sel.source === s.id || sel.dest === d.id) ? " hl" : "";
            if (!slots.length) {
              return '<td class="z16-pm-cell' + hl + '" data-src="' + esc(s.id) + '" data-dst="' + esc(d.id) + '" title="' + esc(s.label + " → " + (d.title || d.label)) + '"><span class="nil"></span></td>';
            }
            const first = slots.includes(this.selected) ? this.selected : slots[0];
            const slot = this.matrix[first];
            const tip = slots.map((i) => "C" + pad2(i + 1) + " " + fmtPct(this.matrix[i].amount)).join(", ") + " · " + s.label + " → " + (d.title || d.label);
            return '<td class="z16-pm-cell' + hl + (isSel ? " sel" : "") + '" data-slot="' + first + '" data-src="' + esc(s.id) + '" data-dst="' + esc(d.id) + '" title="' + esc(tip) + '">' +
              this.pinHtml(slot, s.color) + (slots.length > 1 ? '<span class="multi">×' + slots.length + "</span>" : "") + "</td>";
          }).join("");
          return grp + '<tr><th class="z16-pm-row' + rowHl + '" title="' + esc(s.group) + '"><span class="dot" style="background:' + s.color + '"></span><span class="code">' + s.code +
            '</span><span class="name">' + esc(s.label) + "</span></th>" + cells + "</tr>";
        }).join("");
        body = '<div class="z16-pm-scroll"><table class="z16-pm-tbl"><thead>' + head + "</thead><tbody>" + bodyRows + "</tbody></table></div>";
      }

      let foot;
      if (sel) {
        const sm = allSrc.find((x) => x.id === sel.source);
        const dm = allDst.find((x) => x.id === sel.dest);
        foot = '<span class="tag">C' + pad2(this.selected + 1) + "</span>" +
          "<span>" + esc(sm ? sm.label : sel.source) + " → " + esc(dm ? (dm.title || dm.label) : sel.dest) + "</span>" +
          '<input type="range" min="-100" max="100" step="1" value="' + Math.round(sel.amount * 100) + '" data-amt />' +
          '<span class="amt" data-amt-v>' + fmtPct(sel.amount) + "</span>" +
          '<button data-zero title="Depth 0%">0</button><button data-invert title="Invert depth">±</button>' +
          '<button class="danger" data-unpatch>UNPATCH</button>';
      } else {
        foot = '<span class="hint">' + (this.message ? '<span class="warn">' + esc(this.message) + "</span>" : "Select a pin to edit its depth") + "</span>";
      }

      this.container.innerHTML = '<div class="z16-pm">' + top + body + '<div class="z16-pm-foot">' + foot + "</div></div>";
      this.bind();
    }

    /** Live depth change without a full re-render (slider / wheel / drag). */
    setAmountLive(idx, amount) {
      const a = Math.max(-1, Math.min(1, Math.round(amount * 100) / 100));
      this.matrix[idx].amount = a;
      const root = this.container;
      const cell = root.querySelector('.z16-pm-cell[data-slot="' + idx + '"]');
      if (cell) {
        const src = this.sources().find((s) => s.id === this.matrix[idx].source);
        const old = cell.querySelector(".pin");
        if (old) old.outerHTML = this.pinHtml(this.matrix[idx], src ? src.color : "#38bdf8");
      }
      if (idx === this.selected) {
        const r = root.querySelector("[data-amt]");
        const v = root.querySelector("[data-amt-v]");
        if (r) r.value = String(Math.round(a * 100));
        if (v) v.textContent = fmtPct(a);
      }
    }

    bind() {
      const root = this.container;
      root.querySelectorAll("[data-show]").forEach((b) => b.addEventListener("click", () => {
        this.show = b.getAttribute("data-show");
        localStorage.setItem(LS_SHOW, this.show);
        this.render();
      }));

      root.querySelectorAll(".z16-pm-cell").forEach((td) => {
        const slotAttr = td.getAttribute("data-slot");
        if (slotAttr === null) {
          td.addEventListener("click", () => this.patch(td.getAttribute("data-src"), td.getAttribute("data-dst")));
          return;
        }
        const idx = parseInt(slotAttr, 10);
        td.addEventListener("mousedown", (e) => {
          if (e.button !== 0) return;
          const startY = e.clientY;
          const start = this.matrix[idx].amount;
          let moved = false;
          const onMove = (m) => {
            if (!moved && Math.abs(m.clientY - startY) < 3) return;
            moved = true;
            this.setAmountLive(idx, start + (startY - m.clientY) / 140);
          };
          const onUp = () => {
            window.removeEventListener("mousemove", onMove);
            window.removeEventListener("mouseup", onUp);
            if (moved) { this.selected = idx; this.lastClick = null; this.emit(); this.render(); return; }
            // double click by hand: the first click re-renders the grid, so no native dblclick
            const now = Date.now();
            if (this.lastClick && this.lastClick.idx === idx && now - this.lastClick.t < 380) {
              this.lastClick = null;
              this.unpatch(idx);
              return;
            }
            this.lastClick = { idx, t: now };
            if (this.selected !== idx) { this.selected = idx; this.message = ""; this.render(); }
          };
          window.addEventListener("mousemove", onMove);
          window.addEventListener("mouseup", onUp);
        });
        td.addEventListener("wheel", (e) => {
          e.preventDefault();
          const step = (e.shiftKey ? 0.1 : 0.01) * (e.deltaY < 0 ? 1 : -1);
          this.setAmountLive(idx, this.matrix[idx].amount + step);
          clearTimeout(this.wheelTimer);
          this.wheelTimer = setTimeout(() => this.emit(), 220);
        }, { passive: false });
      });

      const range = root.querySelector("[data-amt]");
      if (range) {
        range.addEventListener("input", () => this.setAmountLive(this.selected, parseInt(range.value, 10) / 100));
        range.addEventListener("change", () => this.emit());
      }
      const zero = root.querySelector("[data-zero]");
      if (zero) zero.addEventListener("click", () => { this.setAmountLive(this.selected, 0); this.emit(); });
      const inv = root.querySelector("[data-invert]");
      if (inv) inv.addEventListener("click", () => { this.setAmountLive(this.selected, -this.matrix[this.selected].amount); this.emit(); });
      const un = root.querySelector("[data-unpatch]");
      if (un) un.addEventListener("click", () => this.unpatch(this.selected));
    }
  }

  window.Z16PinMatrix = PinMatrix;
})();
