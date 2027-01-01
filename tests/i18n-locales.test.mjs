#!/usr/bin/env node
// Validates multi-language completeness across Launcher locale dictionaries
// and Runtime overlay_i18n.cpp tables.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const localesDir = path.join(repo, 'src', 'Spindle.Launcher', 'src', 'i18n', 'locales');
const expectedLocales = ['zh-CN', 'zh-TW', 'en-US', 'ja-JP', 'ko-KR', 'fr-FR', 'de-DE', 'es-ES', 'ru-RU'];

function parseTsLocaleEntries(filePath) {
  const text = fs.readFileSync(filePath, 'utf8');
  const map = new Map();
  // Matches single-quoted key/value pairs inside the exported object literal.
  const re = /^\s*'([^']+)':\s*'((?:\\.|[^'\\])*)'\s*,?\s*$/gm;
  let m;
  while ((m = re.exec(text)) !== null) {
    const key = m[1];
    const value = m[2].replace(/\\'/g, "'").replace(/\\\\/g, '\\');
    assert.ok(!map.has(key), `${path.basename(filePath)} duplicate key: ${key}`);
    map.set(key, value);
  }
  return map;
}

function placeholders(str) {
  return [...str.matchAll(/\{([A-Za-z0-9_]+)\}/g)].map((m) => m[1]).sort();
}

const baseMap = parseTsLocaleEntries(path.join(localesDir, 'zh-CN.ts'));
assert.ok(baseMap.size >= 150, `expected >=150 base keys in zh-CN.ts, got ${baseMap.size}`);

for (const loc of expectedLocales) {
  const filePath = path.join(localesDir, `${loc}.ts`);
  assert.ok(fs.existsSync(filePath), `missing locale file: ${loc}.ts`);
  const entries = parseTsLocaleEntries(filePath);
  assert.equal(entries.size, baseMap.size, `${loc}.ts key count mismatch: ${entries.size} vs ${baseMap.size}`);
  for (const [key, baseVal] of baseMap) {
    assert.ok(entries.has(key), `${loc}.ts missing key: ${key}`);
    const val = entries.get(key);
    assert.ok(val.trim().length > 0, `${loc}.ts empty value for key: ${key}`);
    assert.deepEqual(
      placeholders(val),
      placeholders(baseVal),
      `${loc}.ts placeholder mismatch for key ${key}: "${val}" vs "${baseVal}"`,
    );
  }
}

// Validate Runtime overlay_i18n.hpp / overlay_i18n.cpp completeness.
const hpp = fs.readFileSync(path.join(repo, 'src', 'Spindle.Runtime', 'core', 'overlay_i18n.hpp'), 'utf8');
const cpp = fs.readFileSync(path.join(repo, 'src', 'Spindle.Runtime', 'core', 'overlay_i18n.cpp'), 'utf8');

const strEnumMatch = hpp.match(/enum class StrId\s*\{([\s\S]*?)\};/);
assert.ok(strEnumMatch, 'overlay_i18n.hpp missing StrId enum');
const strIds = strEnumMatch[1]
  .split(',')
  .map((s) => s.replace(/\/\/.*$/, '').replace(/=.*/, '').trim())
  .filter((s) => s && s !== 'Count');
assert.ok(strIds.length >= 60, `expected >=60 StrId entries, got ${strIds.length}`);

const cppTables = ['kZhCn', 'kZhTw', 'kEnUs', 'kJaJp', 'kKoKr', 'kFrFr', 'kDeDe', 'kEsEs', 'kRuRu'];
for (const name of cppTables) {
  const m = cpp.match(new RegExp(`constexpr\\s+std::array<const char\\*,\\s*kStrCount>\\s+${name}\\s*=\\s*\\{([\\s\\S]*?)\\};`));
  assert.ok(m, `overlay_i18n.cpp missing table ${name}`);
  const items = [...m[1].matchAll(/"((?:\\.|[^"\\])*)"/g)].map((x) => x[1]);
  assert.equal(items.length, strIds.length, `overlay_i18n.cpp ${name} entry count ${items.length} != ${strIds.length}`);
  for (let i = 0; i < items.length; i++) {
    assert.ok(items[i].trim().length > 0, `overlay_i18n.cpp ${name}[${i}] (${strIds[i]}) is empty`);
  }
}

console.log(
  `I18N TEST PASS: ${expectedLocales.length} Launcher locales x ${baseMap.size} keys (placeholders verified); ` +
    `${cppTables.length} Runtime tables x ${strIds.length} StrIds verified`,
);
