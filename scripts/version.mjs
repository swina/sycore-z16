// One version for app, engine and plugin.
//   node scripts/version.mjs            prints it, or fails if the files disagree
//   node scripts/version.mjs 1.0.0      sets it everywhere
import { readFileSync, writeFileSync } from 'node:fs';

const root = new URL('../', import.meta.url);
const JSON_RE = /("version":\s*")([^"]+)(")/;
const TOML_RE = /(^version = ")([^"]+)(")/m;
const lock = (name) => new RegExp(`(name = "${name}"\\r?\\nversion = ")([^"]+)(")`);
const files = [
  ['src-tauri/tauri.conf.json', JSON_RE],
  ['package.json', JSON_RE],
  ['src-tauri/Cargo.toml', TOML_RE],
  ['core/Cargo.toml', TOML_RE],
  ['plugin/z16/Cargo.toml', TOML_RE],
  ['src-tauri/Cargo.lock', lock('sycore-z16')],
  ['src-tauri/Cargo.lock', lock('z16-core')],
  ['core/Cargo.lock', lock('z16-core')],
  ['plugin/Cargo.lock', lock('z16-core')],
  ['plugin/Cargo.lock', lock('z16-plugin')],
];
const read = (f) => readFileSync(new URL(f, root), 'utf8');
const find = (f, re) => {
  const m = re.exec(read(f));
  if (!m) throw new Error(`no version in ${f}`);
  return m[2];
};

const wanted = process.argv[2];
if (wanted) {
  // the Windows setup needs three numbers
  if (!/^\d+\.\d+\.\d+$/.test(wanted)) throw new Error('version: three numbers, e.g. 1.0.0');
  for (const [f, re] of files) writeFileSync(new URL(f, root), read(f).replace(re, (_, a, _v, b) => a + wanted + b));
}
const versions = files.map(([f, re]) => [f, find(f, re)]);
if (new Set(versions.map((v) => v[1])).size !== 1) {
  console.error('Versions differ:', versions);
  process.exit(1);
}
console.log(versions[0][1]);
