#!/usr/bin/env node
// Validates the per-mod loader UI schemas and their staged dist copies.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const modsRoot = path.join(repo, 'src', 'Spindle.Runtime', 'mods');
const mods = [
  { dir: 'fps_unlock', id: 'spindle.sample.fps_unlock', configFile: 'fps_unlock.txt', keys: ['target', 'fov', 'fov_limit_check', 'disable_burst_anim'] },
  {
    dir: 'freecam',
    id: 'spindle.sample.freecam',
    configFile: 'freecam.txt',
    keys: ['toggle', 'speed', 'boost', 'sensitivity', 'key_look_speed', 'capture_input'],
  },
  {
    dir: 'unlock',
    id: 'spindle.unlock',
    configFile: 'unlock.txt',
    scroll: true,
    keys: ["PreventDetectionPopup","LowRenderScale","RenderScaleValue","TouchScreen","DisableCameraSmooth","DisableCameraBlend","DisableCameraCollision","EnableCameraDistance","CameraMaxDistance","EnableCameraOffset","CameraOffsetKey","CameraOffsetX","CameraOffsetY","CameraOffsetZ","CameraHeightTransitionSpeed","DisableDamageText","DisableFog","DisableCharFade","EnableAntiCensor","HideGrass","HideGrassIndiscriminate","UseSystemCursor","EnableCustomTitle","CustomTitleText","HideQuestBanner","HideProfileUID","HideProfileBirthday","HideMainUI","EnableRainbowDamage","RainbowDamageMode","RainbowFixedColorIdx","DisableUnderwaterMask","RedirectCraft","CraftKey","EnableDomainMap","ClockSpeedup","AutoCook","AutoCookKey","AutoExpedition","AutoExpeditionKey","ResinItem000106","ResinItem000201","ResinItem107009","ResinItem107012","ResinItem220007","EnablePaimonFollow"],
  },
];

function readJson(file) {
  return JSON.parse(fs.readFileSync(file, 'utf8'));
}

function readConfig(file) {
  const values = new Map();
  for (const raw of fs.readFileSync(file, 'utf8').split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith('#') || line.startsWith(';')) continue;
    const eq = line.indexOf('=');
    if (eq < 0) continue;
    values.set(line.slice(0, eq).trim(), line.slice(eq + 1).trim());
  }
  return values;
}

function configBool(raw, fallback) {
  const value = raw.toLowerCase();
  if (['1', 'true', 'yes', 'on'].includes(value)) return true;
  if (['0', 'false', 'no', 'off'].includes(value)) return false;
  return fallback;
}

const requiredLocales = ['zh-TW', 'en-US', 'ja-JP', 'ko-KR', 'fr-FR', 'de-DE', 'es-ES', 'ru-RU'];

function assertSchemaI18n(schema, label) {
  assert.ok(schema.i18n && typeof schema.i18n === 'object' && !Array.isArray(schema.i18n), label + ' missing i18n map');
  const keys = new Set(schema.fields.map((f) => f.key));
  for (const loc of requiredLocales) {
    const entry = schema.i18n[loc];
    assert.ok(entry && typeof entry === 'object', label + ' missing i18n locale ' + loc);
    assert.ok(typeof entry.title === 'string' && entry.title.trim().length > 0, label + ' ' + loc + ' title');
    assert.ok(typeof entry.description === 'string' && entry.description.trim().length > 0, label + ' ' + loc + ' description');
    assert.ok(entry.fields && typeof entry.fields === 'object', label + ' ' + loc + ' fields');
    for (const key of keys) {
      const f = entry.fields[key];
      assert.ok(f && typeof f === 'object', label + ' ' + loc + ' missing field ' + key);
      assert.ok(typeof f.label === 'string' && f.label.trim().length > 0, label + ' ' + loc + ' label ' + key);
      assert.ok(typeof f.hint === 'string' && f.hint.trim().length > 0, label + ' ' + loc + ' hint ' + key);
    }
    for (const extra of Object.keys(entry.fields)) {
      assert.ok(keys.has(extra), label + ' ' + loc + ' unknown field ' + extra);
    }
  }
}

for (const mod of mods) {
  const modDir = path.join(modsRoot, mod.dir);
  const manifest = readJson(path.join(modDir, 'spindle.mod.json'));
  assert.equal(manifest.id, mod.id, mod.id + ' manifest id');

  const schemaPath = path.join(modDir, 'spindle.ui.json');
  const schema = readJson(schemaPath);
  assertSchemaI18n(schema, mod.id);
  assert.equal(schema.schemaVersion, 1, mod.id + ' schemaVersion');
  assert.equal(schema.configFile, mod.configFile, mod.id + ' configFile');
  assert.ok(typeof schema.title === 'string' && schema.title.length > 0, mod.id + ' title');
  const maxFields = mod.scroll ? 64 : 6;
  assert.ok(Array.isArray(schema.fields) && schema.fields.length <= maxFields, mod.id + ' fields');
  assert.equal(schema.scroll === true, mod.scroll === true, mod.id + ' scroll flag');
  assert.deepEqual(schema.fields.map((f) => f.key), mod.keys, mod.id + ' field keys');

  const seen = new Set();
  for (const field of schema.fields) {
    assert.match(field.key, /^[A-Za-z0-9_]+$/, mod.id + ' key ' + field.key);
    assert.ok(!seen.has(field.key), mod.id + ' duplicate key ' + field.key);
    seen.add(field.key);
    assert.ok(typeof field.label === 'string' && field.label.length > 0, mod.id + ' label ' + field.key);
    assert.ok(['int', 'float', 'bool', 'key', 'string'].includes(field.type), mod.id + ' type ' + field.key);
    if (field.type === 'int' || field.type === 'float') {
      assert.ok(Number.isFinite(field.min) && Number.isFinite(field.max) && field.max > field.min, mod.id + ' range ' + field.key);
      assert.ok(Number.isFinite(field.step) && field.step > 0, mod.id + ' step ' + field.key);
      assert.ok(Number.isFinite(field.default) && field.default >= field.min && field.default <= field.max, mod.id + ' default ' + field.key);
    } else if (field.type === 'bool') {
      assert.equal(typeof field.default, 'boolean', mod.id + ' bool default ' + field.key);
    } else if (field.type === 'string') {
      assert.equal(typeof field.default, 'string', mod.id + ' string default ' + field.key);
    } else {
      assert.match(field.default, /^(F([1-9]|1[0-2])|PAUSE|SCROLLLOCK|INSERT|DELETE|HOME|END|PAGEUP|PAGEDOWN|TAB|CAPSLOCK|BACKSPACE|0x[0-9A-Fa-f]{1,2}|[A-Za-z0-9])$/,
        mod.id + ' key default ' + field.key);
    }
  }

  if (mod.dir === 'freecam') {
    const toggleField = schema.fields.find((f) => f.key === 'toggle');
    assert.equal(toggleField.holdMode, true, mod.id + ' toggle holdMode');
  }

  if (mod.dir === 'fps_unlock') {
    const fovField = schema.fields.find((f) => f.key === 'fov');
    assert.equal(fovField.label, '视野角度', mod.id + ' fov label');
    assert.equal(fovField.type, 'float', mod.id + ' fov type');
    assert.equal(fovField.min, 20, mod.id + ' fov min');
    assert.equal(fovField.max, 120, mod.id + ' fov max');
    assert.equal(fovField.step, 1, mod.id + ' fov step');
    assert.equal(fovField.default, 45, mod.id + ' fov default');
    assert.equal(fovField.unit, '°', mod.id + ' fov unit');
    const limitField = schema.fields.find((f) => f.key === 'fov_limit_check');
    assert.equal(limitField.type, 'bool', mod.id + ' fov limit type');
    assert.equal(limitField.default, true, mod.id + ' fov limit default');
    const burstField = schema.fields.find((f) => f.key === 'disable_burst_anim');
    assert.equal(burstField.label, '取消大招动画', mod.id + ' burst label');
    assert.equal(burstField.type, 'bool', mod.id + ' burst type');
    assert.equal(burstField.default, false, mod.id + ' burst default');
  }

  const templateConfigPath = path.join(
    repo, 'tools', 'release-template', 'config', 'mods', mod.id, mod.configFile);
  assert.ok(fs.existsSync(templateConfigPath), 'missing default config template ' + templateConfigPath);
  const templateConfig = readConfig(templateConfigPath);
  for (const field of schema.fields) {
    const raw = templateConfig.get(field.key);
    assert.ok(raw !== undefined, mod.id + ' template missing key ' + field.key);
    if (field.type === 'bool') {
      assert.equal(configBool(raw, !field.default), field.default, mod.id + ' template bool default ' + field.key);
    } else if (field.type === 'int' || field.type === 'float') {
      assert.ok(Number.isFinite(Number(raw)), mod.id + ' template numeric default ' + field.key);
      assert.equal(Number(raw), field.default, mod.id + ' template numeric default ' + field.key);
    } else {
      assert.equal(raw, field.default, mod.id + ' template string/key default ' + field.key);
    }
  }
  if (mod.dir === 'freecam') {
    assert.equal(templateConfig.get('toggle_mode'), 'TOGGLE', mod.id + ' template toggle_mode');
  }

  const distDir = path.join(repo, 'dist', 'mods', mod.dir);
  const distSchemaPath = path.join(distDir, 'spindle.ui.json');
  assert.ok(fs.existsSync(distSchemaPath), 'missing staged schema ' + distSchemaPath + '; run the Release build first');
  assert.deepEqual(readJson(distSchemaPath), schema, mod.id + ' staged schema differs from source');
}

// FSR Bridge host schema (source lives in tools/fsr-bridge-host; config is created at runtime).
const fsrHostDir = path.join(repo, 'tools', 'fsr-bridge-host');
const fsrSchema = readJson(path.join(fsrHostDir, 'spindle.ui.json'));
assertSchemaI18n(fsrSchema, 'fsr_bridge');
const fsrManifest = readJson(path.join(fsrHostDir, 'spindle.mod.json'));
assert.equal(fsrManifest.id, 'fsr_bridge', 'fsr_bridge manifest id');
assert.equal(fsrSchema.schemaVersion, 1, 'fsr_bridge schemaVersion');
assert.equal(fsrSchema.configFile, 'fsr_bridge.txt', 'fsr_bridge configFile');
assert.ok(Array.isArray(fsrSchema.fields) && fsrSchema.fields.length <= 6, 'fsr_bridge fields');
assert.deepEqual(
  fsrSchema.fields.map((f) => f.key),
  ['Enabled', 'RenderScaleOwner', 'UpscaleBackend', 'BridgeOsd', 'FrameGen', 'LowLatency'],
  'fsr_bridge field keys',
);
const fsrSource = fs.readFileSync(path.join(fsrHostDir, 'src', 'fsr_bridge.cpp'), 'utf8');
const fsrDefaultMatch = fsrSource.match(/const char kDefaultHostConfig\[\]\s*=\s*((?:"(?:[^"\\]|\\.)*"\s*)+);/s);
assert.ok(fsrDefaultMatch, 'fsr_bridge default host config literal');
let fsrDefaultText = '';
for (const token of fsrDefaultMatch[1].match(/"(?:[^"\\]|\\.)*"/g) || []) {
  fsrDefaultText += JSON.parse(token);
}
const fsrDefaults = new Map();
for (const raw of fsrDefaultText.split(/\r?\n/)) {
  const line = raw.trim();
  if (!line || line.startsWith('#') || line.startsWith(';')) continue;
  const eq = line.indexOf('=');
  if (eq > 0) fsrDefaults.set(line.slice(0, eq).trim(), line.slice(eq + 1).trim());
}
for (const field of fsrSchema.fields) {
  const raw = fsrDefaults.get(field.key);
  assert.ok(raw !== undefined, 'fsr_bridge host default missing key ' + field.key);
  if (field.type === 'bool') {
    assert.equal(configBool(raw, !field.default), field.default, 'fsr_bridge host bool default ' + field.key);
  } else {
    assert.equal(raw, field.default, 'fsr_bridge host default ' + field.key);
  }
}
for (const candidate of [
  path.join(repo, 'dist', 'mods', 'fsr_bridge', 'spindle.ui.json'),
  path.join(repo, '..', 'Spindle-Mods', 'mods', 'fsr_bridge', 'spindle.ui.json'),
]) {
  if (fs.existsSync(candidate)) {
    assert.deepEqual(readJson(candidate), fsrSchema, 'staged fsr_bridge schema differs from source: ' + candidate);
  }
}

console.log('UI SCHEMA TEST PASS: 4 mod schemas, ' + mods.reduce((n, m) => n + m.keys.length, 0) + ' + ' + fsrSchema.fields.length + ' fields (fps_unlock + freecam + unlock + fsr_bridge), defaults, release-template configs and staged copies verified');
