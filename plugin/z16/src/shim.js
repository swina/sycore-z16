// Runs before the page: stands in for Tauri. Commands are POSTed to the plugin, telemetry is polled.
(() => {
  const post = async (cmd, args) => {
    const r = await fetch(`/ipc/${cmd}`, { method: 'POST', body: JSON.stringify(args || {}) });
    const v = await r.json();
    if (!r.ok) throw v;
    return v;
  };
  class Channel { constructor() { this.onmessage = () => {}; } toJSON() { return null; } }

  let restored = null;
  let progress = null; // channel of the import running
  const poll = async (ch) => {
    try {
      const f = await post('telemetry');
      // the host restored another state: show it
      if (restored !== null && f.restored !== restored) { location.reload(); return; }
      restored = f.restored;
      ch.onmessage(f.frame);
      if (f.progress && progress) progress.onmessage(f.progress);
    } catch (e) { console.warn(e); }
    setTimeout(poll, document.hidden ? 500 : 30, ch);
  };
  const invoke = async (cmd, args) => {
    if (args && args.onProgress) progress = args.onProgress;
    if (cmd !== 'subscribe_telemetry') return post(cmd, args);
    poll(args.onFrame);
    post('ui_log', { text: 'ready' });
    return null;
  };
  window.__TAURI__ = { core: { invoke, Channel } };
  const report = (m) => post('ui_log', { text: `error: ${m}` }).catch(() => {});
  window.addEventListener('error', (e) => report(`${e.message} (${e.filename}:${e.lineno})`));
  window.addEventListener('unhandledrejection', (e) => report(e.reason));

  try {
    localStorage.setItem('sycore_z16_skip_splash', 'true');
    // "modified" marks of another instance or project (the storage is shared)
    localStorage.removeItem('sycore_z16_dirty_channels');
  } catch (_) {}
  document.fonts.ready.then(() => {
    const bad = [...document.fonts].filter((f) => f.status === 'error').map((f) => `${f.family} ${f.weight}`);
    const used = [...document.fonts].filter((f) => f.status === 'loaded').length;
    if (bad.length || !used) report(`fonts not loaded: ${bad.join(', ') || 'all'}`);
  });
  // the audio device is the DAW's
  document.addEventListener('DOMContentLoaded', () => {
    const s = document.createElement('style');
    s.textContent = '.nav-btn[data-page="audio"], #btn-midi-refresh, #pf-rec-box, #pf-to-rack, .nav-btn[data-page="setlist"], .nav-btn[data-page="master"] { display: none !important; }';
    document.head.append(s);
    document.documentElement.dataset.host = 'daw'; // the tempo is the DAW's too
  });
})();
