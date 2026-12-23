// Writes THIRD-PARTY-NOTICES.txt: the licenses of the libraries inside the programs we distribute.
//   node scripts/notices.mjs        (after changing dependencies)
import { execFileSync } from 'node:child_process';
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const targets = {
  'src-tauri/Cargo.toml': ['x86_64-pc-windows-msvc', 'aarch64-apple-darwin', 'x86_64-apple-darwin', 'x86_64-unknown-linux-gnu'],
  'plugin/z16/Cargo.toml': ['x86_64-pc-windows-msvc'],
};
const features = { 'src-tauri/Cargo.toml': { 'x86_64-pc-windows-msvc': 'asio', 'x86_64-unknown-linux-gnu': 'jack' } };

const crates = new Map();
for (const [manifest, list] of Object.entries(targets)) {
  for (const target of list) {
    const args = ['metadata', '--locked', '--format-version', '1', '--filter-platform', target, '--manifest-path', manifest];
    const f = features[manifest]?.[target];
    if (f) args.push('--features', f);
    const meta = JSON.parse(execFileSync('cargo', args, { encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'inherit'] }));
    const packages = new Map(meta.packages.map((p) => [p.id, p]));
    const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
    // from our program down, without what is only used to build or test
    const todo = [meta.resolve.root];
    const seen = new Set(todo);
    while (todo.length) {
      const id = todo.pop();
      const p = packages.get(id);
      if (p.source) crates.set(`${p.name} ${p.version}`, p);
      for (const d of nodes.get(id).deps) {
        if (!seen.has(d.pkg) && d.dep_kinds.some((k) => k.kind === null)) { seen.add(d.pkg); todo.push(d.pkg); }
      }
    }
  }
}

const texts = new Map(); // license text -> crates
const without = [];
const byName = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
for (const [key, p] of [...crates].sort((a, b) => byName(a[0], b[0]))) {
  const dir = dirname(p.manifest_path);
  const files = readdirSync(dir).filter((f) => /^(licen[cs]e|copying|notice|copyright|unlicense)/i.test(f)).map((f) => join(dir, f));
  if (p.license_file && existsSync(join(dir, p.license_file))) files.push(join(dir, p.license_file));
  let any = false;
  for (const f of new Set(files)) {
    let t;
    try { t = readFileSync(f, 'utf8'); } catch { continue; } // a folder of licenses
    t = t.replace(/\r\n/g, '\n').trim();
    if (!t) continue;
    any = true;
    if (!texts.has(t)) texts.set(t, []);
    texts.get(t).push(key);
  }
  if (!any) without.push(p);
}

const fonts = readFileSync(new URL('../web/fonts/OFL.txt', import.meta.url), 'utf8').trim();
const line = '='.repeat(100);
const out = [
  'SY.CORE Z-16 - third-party software',
  '',
  'SY.CORE Z-16 is Copyright (C) 2026 Antonio Nardone.',
  'SY.CORE Z-16 is distributed under the GNU General Public License v3 or later (see LICENSE). It contains',
  'the libraries listed here, each under its own license. Written by scripts/notices.mjs.',
  '',
  'The Windows app with ASIO contains the ASIO SDK, (c) Steinberg Media Technologies GmbH, used under the',
  'GNU General Public License v3. ASIO is a trademark and software of Steinberg Media Technologies GmbH.',
  '',
  ...[...crates].sort((a, b) => byName(a[0], b[0])).map(([k, p]) => `  ${k}  -  ${p.license ?? 'see below'}${p.repository ? `  -  ${p.repository}` : ''}`),
];
if (without.length) {
  out.push('', 'No license text in the package (authors and license as declared):', '');
  for (const p of without) out.push(`  ${p.name} ${p.version}: ${p.license}${p.authors.length ? `, ${p.authors.map((a) => a.replace(/\s*<.*>/, '')).join(', ')}` : ''}`);
}
for (const [t, list] of texts) out.push('', line, list.join(', '), line, '', t);
out.push('', line, 'Fonts of the interface: IBM Plex Mono, IBM Plex Sans, Orbitron', line, '', fonts);
writeFileSync(new URL('../THIRD-PARTY-NOTICES.txt', import.meta.url), out.join('\n') + '\n');
console.log(`${crates.size} libraries, ${texts.size} license texts, ${without.length} without a text`);
