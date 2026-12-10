// Contract check (spec 0015, S6). Plain node, no dependencies.
//   node scripts/check-contracts.mjs
// Fails when a pinned name or literal disappears, the Tauri handler list
// changes, tauri.conf.json / capabilities drift, or a frozen driver file
// changes. The pins live in scripts/contracts.json; editing that file is a
// contract change and needs the owner.

import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, statSync, existsSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(fileURLToPath(import.meta.url), '..', '..');
const contracts = JSON.parse(
  readFileSync(join(root, 'scripts', 'contracts.json'), 'utf8'),
);
const errors = [];
const fail = (msg) => errors.push(msg);
const read = (p) => readFileSync(join(root, p), 'utf8');

// `dir/**` = every file under dir; anything else = one file.
function expand(pattern) {
  if (pattern.endsWith('/**')) {
    const base = join(root, pattern.slice(0, -3));
    if (!existsSync(base)) return [];
    const out = [];
    const walk = (dir) => {
      for (const name of readdirSync(dir)) {
        const full = join(dir, name);
        if (statSync(full).isDirectory()) walk(full);
        else out.push(relative(root, full).split(sep).join('/'));
      }
    };
    walk(base);
    return out;
  }
  return existsSync(join(root, pattern)) ? [pattern] : [];
}

// 1. Tauri handler list: names and order. Only the last path segment counts,
// which is the name Tauri registers.
{
  const lib = read('src-tauri/src/lib.rs');
  const m = lib.match(/generate_handler!\s*\[([\s\S]*?)\]/);
  if (!m) {
    fail('generate_handler![...] not found in src-tauri/src/lib.rs');
  } else {
    const names = m[1]
      .split(',')
      .map((s) => s.replace(/\/\/.*$/gm, '').trim())
      .filter(Boolean)
      .map((s) => s.split('::').pop());
    if (JSON.stringify(names) !== JSON.stringify(contracts.handlers)) {
      fail(
        `handler list changed:\n  expected ${contracts.handlers.join(', ')}\n  found    ${names.join(', ')}`,
      );
    }
  }
}

// 2. Must-appear substrings.
for (const row of contracts.mustAppear) {
  const files = row.files.flatMap(expand);
  if (files.length === 0) {
    fail(`no files match ${row.files.join(', ')}`);
    continue;
  }
  const text = files.map(read).join('\n');
  for (const s of row.strings) {
    if (!text.includes(s)) fail(`"${s}" missing from ${row.files.join(', ')}`);
  }
}

// 3. tauri.conf.json fields and the capability list.
{
  const conf = JSON.parse(read('src-tauri/tauri.conf.json'));
  for (const [path, want] of Object.entries(contracts.tauriConf)) {
    const got = path
      .split('.')
      .reduce((v, k) => (v == null ? undefined : v[k]), conf);
    if (JSON.stringify(got) !== JSON.stringify(want)) {
      fail(
        `tauri.conf.json ${path} is ${JSON.stringify(got)}, expected ${JSON.stringify(want)}`,
      );
    }
  }
  const caps = JSON.parse(
    read('src-tauri/capabilities/default.json'),
  ).permissions;
  if (JSON.stringify(caps) !== JSON.stringify(contracts.capabilities)) {
    fail(
      `capabilities/default.json permissions changed: ${JSON.stringify(caps)}`,
    );
  }
}

// 4. Frozen driver files: committed blob ids, plus no uncommitted change.
{
  const git = (...args) =>
    execFileSync('git', args, { cwd: root, encoding: 'utf8' });
  const { paths, blobs } = contracts.frozen;
  const listed = {};
  for (const line of git('ls-tree', '-r', 'HEAD', '--', ...paths)
    .split('\n')
    .filter(Boolean)) {
    const [meta, path] = line.split('\t');
    listed[path] = meta.split(' ')[2];
  }
  if (
    JSON.stringify(Object.keys(listed).sort()) !==
    JSON.stringify(Object.keys(blobs).sort())
  ) {
    fail(`frozen file set changed: ${Object.keys(listed).sort().join(', ')}`);
  }
  for (const [path, id] of Object.entries(blobs)) {
    if (listed[path] !== id)
      fail(
        `frozen file ${path} changed (blob ${listed[path]}, expected ${id})`,
      );
  }
  try {
    execFileSync('git', ['diff', '--quiet', 'HEAD', '--', ...paths], {
      cwd: root,
    });
  } catch {
    fail(`uncommitted change under frozen paths: ${paths.join(', ')}`);
  }
}

if (errors.length) {
  console.error(`contract check failed (${errors.length}):`);
  for (const e of errors) console.error(`- ${e}`);
  process.exit(1);
}
console.log('contract check ok');
