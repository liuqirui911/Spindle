#!/usr/bin/env node
// Merge unlock 7.3.0 CN signature targets into the research target table.
// Canonical targets use unlock.genshin.<subsystem>.<snake_case>; legacy
// unlock.Game73.* IDs stay frozen and are carried as aliases when renamed.
// Usage: node tools/sync-unlock-targets.mjs
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const targetsPath = path.join(repoRoot, 'research', 'genshin-7.3.0', 'targets.json');
const extraPath = path.join(repoRoot, 'research', 'genshin-7.3.0', 'unlock-game73-targets.json');
const table = JSON.parse(fs.readFileSync(targetsPath, 'utf8'));
const extra = JSON.parse(fs.readFileSync(extraPath, 'utf8'));
const kept = table.targets.filter((t) => !t.id.startsWith('unlock.') || t.id.startsWith('unlock.Unity.'));
table.targets = kept.concat(extra);
table.notes = (table.notes || []).filter((n) => !n.startsWith('unlock.Game73.*') && !n.startsWith('unlock.genshin.*') && !n.startsWith('unlock.Unity.*'));
table.notes.push('unlock.Game73.* and unlock.genshin.* targets are 7.3.0 CN feature signatures resolved by wildcard signatures only; patterns were extended where needed so each matches uniquely in YuanShen.exe 7.3.0.');
const legacyCount = extra.filter((t) => t.id.startsWith('unlock.Game73.')).length;
const canonicalCount = extra.filter((t) => t.id.startsWith('unlock.genshin.')).length;
fs.writeFileSync(targetsPath, JSON.stringify(table, null, 2) + '\n', 'utf8');
console.log('targets.json now has ' + table.targets.length + ' targets (' + extra.length + ' unlock targets: ' + legacyCount + ' legacy unlock.Game73.*, ' + canonicalCount + ' canonical unlock.genshin.*)');
