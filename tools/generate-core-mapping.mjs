#!/usr/bin/env node
// Regenerate mappings/genshin/7.3.0/core.json from the verified research table.
// Usage: node tools/generate-core-mapping.mjs
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, '..');
const sourcePath = path.join(repoRoot, 'research', 'genshin-7.3.0', 'targets.json');
const outputPath = path.join(repoRoot, 'mappings', 'genshin', '7.3.0', 'core.json');

const source = JSON.parse(fs.readFileSync(sourcePath, 'utf8'));
const targets = source.targets.map((target) => {
  if (!target.scan || typeof target.scan.pattern !== 'string' || target.scan.pattern.length === 0) {
    throw new Error('target ' + target.id + ' is missing scan.pattern');
  }
  const out = {
    id: target.id,
    aliases: target.aliases || [],
    kind: target.kind,
    signature: target.signature || '',
    scan: target.scan
  };
  for (const key of ['prologue', 'role', 'preferredHook', 'token', 'size', 'initialValue', 'note']) {
    if (target[key] !== undefined) out[key] = target[key];
  }
  if (target.role === 'frame_entry') out.reserved = 'adapter';
  return out;
});

const core = {
  schemaVersion: 2,
  gameId: source.gameId,
  gameVersion: source.gameVersion,
  module: source.module,
  source: 'research/genshin-7.3.0/targets.json',
  notes: [
    'Generated from the verified 7.3.0 target table. No RVAs are embedded; every target is located at runtime by wildcard signature scanning of executable sections.',
    'scan.resolve=direct uses the match start as the target address; scan.resolve=rip computes match + instrSize + signed disp32 at dispOffset + addend (used for globals).',
    'Application.set_targetFrameRate/get_targetFrameRate use the native accessors, not the IL2CPP wrappers.',
    'frame_entry is reserved for the Genshin adapter built-in hook.'
  ],
  targets
};

fs.mkdirSync(path.dirname(outputPath), { recursive: true });
fs.writeFileSync(outputPath, JSON.stringify(core, null, 2) + '\n', 'utf8');
console.log('wrote ' + outputPath + ' (' + targets.length + ' targets)');
