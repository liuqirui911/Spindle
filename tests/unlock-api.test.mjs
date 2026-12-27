#!/usr/bin/env node
// Static regression test for src/Spindle.Runtime/mods after migrating the bundled
// mods away from local MinHook/AssetRegion.asm/code patches to the Spindle Mod API.
// MinHook itself remains allowed and is used internally by SpindleRuntime; the
// rule enforced here is that bundled first-party mods do not link or call it directly.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const runtimeDir = path.join(repo, 'src', 'Spindle.Runtime');
const modDir = path.join(runtimeDir, 'mods', 'unlock');
const cmakePath = path.join(runtimeDir, 'CMakeLists.txt');
const mappingPath = path.join(repo, 'mappings', 'genshin', '7.3.0', 'core.json');

const rel = (p) => path.relative(repo, p).split(path.sep).join('/');

function walk(dir) {
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...walk(full));
    else out.push(full);
  }
  return out;
}

function readText(file) {
  return fs.readFileSync(file, 'utf8');
}

// Blank out comments while keeping line numbers stable, so prose mentions such
// as "former AssetRegion.asm table" do not trip code checks.
function stripComments(text) {
  return text
    .replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, ' '))
    .replace(/\/\/[^\n]*/g, '');
}

const failures = [];
function record(condition, message) {
  if (!condition) failures.push(message);
}

const allFiles = walk(modDir);
const sourceFiles = allFiles.filter((f) => /\.(?:cpp|cc|cxx|h|hpp|hh)$/i.test(f));
const asmFiles = allFiles.filter((f) => /\.(?:asm|s|inc)$/i.test(f));
assert.ok(sourceFiles.length > 0, 'unlock mod sources not found');

const fileText = new Map(sourceFiles.map((f) => [f, readText(f)]));
const codeEntries = sourceFiles.map((f) => {
  const raw = fileText.get(f);
  const code = stripComments(raw);
  return { file: rel(f), text: code, codeLines: code.split(/\r?\n/), rawLines: raw.split(/\r?\n/) };
});
const code = (relPath) => {
  const full = path.join(repo, relPath);
  const found = codeEntries.find((entry) => entry.file === rel(full));
  assert.ok(found, 'expected source file missing: ' + relPath);
  return found;
};

// ---------------------------------------------------------------------------
// 1. Legacy hook/patch machinery and local assembler sources are gone.
// ---------------------------------------------------------------------------
record(asmFiles.length === 0, 'unexpected assembly source(s) under unlock: ' + asmFiles.map(rel).join(', '));

const legacyPatterns = [
  { name: 'MinHook MH_* API', re: /\bMH_[A-Za-z0-9_]+\b/ },
  { name: 'MinHook reference', re: /\bMinHook\b/i },
  { name: 'VirtualProtect', re: /\bVirtualProtect\s*\(/ },
  { name: 'FlushInstructionCache', re: /\bFlushInstructionCache\s*\(/ },
  { name: 'WriteProcessMemory', re: /\bWriteProcessMemory\s*\(/ },
  { name: 'old 9-byte CookEntity jump patch', re: /0x40\s*,\s*0xB5\s*,\s*0x01\s*,\s*0xE9/i },
  { name: 'old 5-byte CheckCanOpenMap patch', re: /0xB8\s*,\s*0x00\s*,\s*0x00\s*,\s*0x00\s*,\s*0x00/i },
];
for (const { file, codeLines } of codeEntries) {
  codeLines.forEach((line, index) => {
    for (const { name, re } of legacyPatterns) {
      if (re.test(line)) failures.push(file + ':' + (index + 1) + ' contains ' + name + ': ' + line.trim());
    }
  });
}

// Local signature scanning must be gone: no Scanner::Scan* call and no
// ScanMainMod/ScanRange/ScanUniqueMainMod helper (ParsePattern included by
// those helpers is covered through the helper names). Scanner::ResolveRelative
// is still allowed because it only decodes a displacement from a mapped target.
for (const { file, codeLines } of codeEntries) {
  codeLines.forEach((line, index) => {
    if (/\bScan(?:MainMod|Range|UniqueMainMod)\b/.test(line)) {
      failures.push(file + ':' + (index + 1) + ' still references local signature scanning API: ' + line.trim());
    }
  });
}

// The two former literal-patch sites now use instruction hooks through the bridge.
const hooksEntry = code('src/Spindle.Runtime/mods/unlock/Core/Hooks.cpp');
const automationEntry = code('src/Spindle.Runtime/mods/unlock/Automation/Automation.cpp');
const antiCensorEntry = code('src/Spindle.Runtime/mods/unlock/AntiCensor/AntiCensor.cpp');
assert.match(hooksEntry.text, /unlock_bridge::AttachInstruction\(\s*Game73::CheckCanOpenMap\.id/,
  'CheckCanOpenMap must use unlock_bridge::AttachInstruction');
assert.match(automationEntry.text, /unlock_bridge::AttachInstruction\(\s*Game73::CookEntity\.id/,
  'CookEntity must use unlock_bridge::AttachInstruction');
assert.match(antiCensorEntry.text, /unlock_bridge::AttachInstruction\(\s*Game73::RegionCompare\.id/,
  'RegionCompare must use unlock_bridge::AttachInstruction');

// ---------------------------------------------------------------------------
// 2. All hook/instruction/API entry points go through unlock_bridge -> Spindle API.
// ---------------------------------------------------------------------------
const mainEntry = code('src/Spindle.Runtime/mods/unlock/unlock_main.cpp');
const bridgeEntry = code('src/Spindle.Runtime/mods/unlock/unlock_bridge.h');

for (const symbol of ['AttachHook', 'AttachInstruction', 'AttachApi', 'RemoveHook', 'EnableAllHooks', 'RemoveAllHooks', 'Resolve', 'ResolveTarget']) {
  record(new RegExp('\\b' + symbol + '\\s*\\(').test(bridgeEntry.text), 'unlock_bridge.h does not declare ' + symbol);
}
for (const api of ['hook_attach', 'hook_attach_instruction', 'hook_attach_api', 'hook_enable', 'hook_remove', 'resolve_symbol', 'log', 'event_subscribe', 'event_emit']) {
  record(new RegExp('->' + api + '\\s*\\(').test(mainEntry.text), 'unlock_main.cpp does not call Spindle API ' + api);
}
for (const { file, text } of codeEntries) {
  if (file === rel(path.join(modDir, 'unlock_main.cpp')) || file === rel(path.join(modDir, 'unlock_bridge.h'))) continue;
  if (/(?<!unlock_bridge::)\bAttach(?:Hook|Instruction|Api)\s*\(/.test(text)) {
    failures.push(file + ' bypasses unlock_bridge for hook attachment');
  }
}

// ---------------------------------------------------------------------------
// 3. Mapping targets: all Game73.h refs exist in core.json, every hook target
//    has a non-empty prologue, and the Unity + key targets are present.
// ---------------------------------------------------------------------------
const core = JSON.parse(readText(mappingPath));
assert.equal(core.schemaVersion, 2, 'core.json schemaVersion');
assert.equal(core.gameId, 'genshin', 'core.json gameId');
assert.equal(core.gameVersion, '7.3.0', 'core.json gameVersion');
assert.ok(Array.isArray(core.targets) && core.targets.length > 0, 'core.json targets');

const targets = new Map();
for (const target of core.targets) {
  assert.ok(typeof target.id === 'string' && target.id.length > 0, 'core.json target without id');
  assert.ok(!targets.has(target.id), 'duplicate core.json target id ' + target.id);
  targets.set(target.id, target);
  assert.ok(target.scan && typeof target.scan.pattern === 'string' && target.scan.pattern.trim().length > 0,
    target.id + ' has no scan.pattern');
  if (target.prologue !== undefined) {
    assert.match(target.prologue, /^[0-9A-Fa-f]{2}(?: [0-9A-Fa-f]{2})*$/, target.id + ' has malformed prologue');
  }
}
const prologueOf = (target) => (target && typeof target.prologue === 'string' ? target.prologue.trim() : '');

// Target ID convention:
// - New unlock targets use unlock.<genshin|unity>.<subsystem>.<snake_case>.
// - Existing IDs are frozen in tools/unlock-id-legacy.json; do not add to it.
// - Every unlock target carries a provenance note, and aliases stay collision-free.
const legacyIdPath = path.join(repo, 'tools', 'unlock-id-legacy.json');
assert.ok(fs.existsSync(legacyIdPath), 'missing tools/unlock-id-legacy.json');
const legacySpec = JSON.parse(readText(legacyIdPath));
assert.equal(legacySpec.schemaVersion, 1, 'unlock-id-legacy.json schemaVersion');
assert.ok(Array.isArray(legacySpec.ids) && legacySpec.ids.length > 0, 'unlock-id-legacy.json ids');
const legacyIds = new Set(legacySpec.ids);
record(legacyIds.size === legacySpec.ids.length, 'unlock-id-legacy.json contains duplicate ids');
const canonicalUnlockPattern = /^unlock\.(genshin|unity)\.[a-z][a-z0-9_]*\.[a-z][a-z0-9_]*$/;
const unlockTargets = [...targets.values()].filter((target) => target.id.startsWith('unlock.'));
record(unlockTargets.length === 98, 'expected 98 unlock targets, got ' + unlockTargets.length);
for (const target of unlockTargets) {
  record(typeof target.note === 'string' && target.note.trim().length > 0, 'unlock target ' + target.id + ' has no note');
  record(legacyIds.has(target.id) || canonicalUnlockPattern.test(target.id),
    'unlock target ' + target.id + ' is neither a frozen legacy ID nor canonical unlock.<game>.<subsystem>.<snake_case>');
}
for (const id of legacyIds) {
  record(targets.has(id), 'legacy allowlist id is missing from core.json: ' + id);
}
const renamedTargets = new Map([
  ['unlock.genshin.visual.damage_color_list', 'unlock.Game73.DamageColorA'],
  ['unlock.genshin.visual.damage_color_array', 'unlock.Game73.DamageColorB'],
  ['unlock.genshin.resin.refresh_setup_call_site', 'unlock.Game73.SetupCall'],
  ['unlock.genshin.resin.setup_view_refresh_jump', 'unlock.Game73.RefreshJump'],
  ['unlock.genshin.domain_map.source_guard_call_site', 'unlock.Game73.GuardCall'],
  ['unlock.genshin.domain_map.daily_fight_call_site', 'unlock.Game73.DailyFightCall'],
]);
for (const [canonicalId, legacyAlias] of renamedTargets) {
  const target = targets.get(canonicalId);
  record(Boolean(target), 'core.json missing renamed unlock target ' + canonicalId);
  if (target) {
    record(Array.isArray(target.aliases) && target.aliases.includes(legacyAlias),
      canonicalId + ' must keep legacy alias ' + legacyAlias);
  }
}
const aliasOwners = new Map();
for (const target of core.targets) {
  const aliases = Array.isArray(target.aliases) ? target.aliases : [];
  for (const alias of aliases) {
    record(typeof alias === 'string' && alias.length > 0, target.id + ' has an empty alias');
    record(!targets.has(alias), target.id + ' alias collides with a target id: ' + alias);
    record(!aliasOwners.has(alias), target.id + ' alias duplicates ' + aliasOwners.get(alias) + ': ' + alias);
    aliasOwners.set(alias, target.id);
  }
}

const headerText = readText(path.join(modDir, 'Patterns', 'Game73.h'));
const declaredRefs = new Map();
for (const match of headerText.matchAll(/inline\s+constexpr\s+(?:Game73::)?TargetRef\s+(\w+)\s*\{\s*"([^"]+)"\s*\}\s*;/g)) {
  const name = match[1];
  const id = match[2];
  const key = (id.startsWith('unlock.Unity.') ? 'Unity73::' : 'Game73::') + name;
  assert.ok(!declaredRefs.has(key), 'duplicate TargetRef ' + key + ' in Game73.h');
  declaredRefs.set(key, id);
}
const declaredGame73 = [...declaredRefs.keys()].filter((key) => key.startsWith('Game73::'));
const declaredIds = new Set(declaredRefs.values());
assert.equal(declaredGame73.length, 96, 'Game73.h TargetRef count changed: ' + declaredGame73.length);
for (const [key, id] of declaredRefs) {
  record(targets.has(id), 'Game73.h ' + key + ' -> ' + id + ' is missing from core.json');
}
for (const id of targets.keys()) {
  if (id.startsWith('unlock.')) record(declaredIds.has(id), 'core.json target ' + id + ' has no Game73.h TargetRef');
}

// Field-bearing instruction anchors must stay wildcarded so a layout move can
// be decoded at runtime instead of silently pinning the old offset bytes.
const wildcardAnchors = [
  'InputRoot', 'DispatchGate', 'DispatchConvert', 'BlendTimers', 'DistanceConfig',
  'CollisionGuard', 'CollisionLookAt', 'ResinListRead', 'RefreshView', 'ViewObject',
  'ViewStore', 'InventoryRead', 'CookFire', 'CookFireParam',
];
for (const name of wildcardAnchors) {
  const id = 'unlock.Game73.' + name;
  const target = targets.get(id);
  record(Boolean(target), 'core.json missing field anchor ' + id);
  if (target) record(/\?\?/.test(target.scan.pattern), 'field anchor ' + id + ' lost its wildcarded field bytes');
}
for (const dead of ['EventCamera', 'OpenTeamPage', 'OpenTeam', 'TeamTimers', 'TeamReady', 'RegionDecision']) {
  record(!targets.has('unlock.Game73.' + dead), 'core.json still carries unused unlock target ' + dead);
}
const patternsHeader = readText(path.join(modDir, 'Patterns', 'Patterns.h'));
for (const removedField of [
  'InputManagerSlot', 'ViewInputActive', 'ViewInputBinding', 'ViewInputEvent', 'ViewBindingOwner',
  'ViewBindingTarget', 'BlenderDuration', 'BlenderElapsed', 'GlobalConfig', 'MinimumDistance',
  'SkipProtection', 'CachedNativePointer', 'RefreshSetupCall', 'SetupViewRefreshJump',
  'RefreshViewOperand', 'SetupViewStoreOperand', 'InventorySlotOperand', 'InventoryCountCall',
  'GameObjectOperand', 'ListFieldOperand',
]) {
  record(!new RegExp('\\b' + removedField + '\\b').test(patternsHeader),
    'Patterns.h still hardcodes feature-decoded field ' + removedField);
}
record(!/namespace\s+Team\b/.test(patternsHeader), 'Patterns.h still carries the dead Team offset group');

const requiredPrologueTargets = [
  'unlock.Game73.GetFrameCount',
  'unlock.Game73.DisplayFog',
  'unlock.Game73.CheckCanOpenMap',
  'unlock.Game73.CookEntity',
  'unlock.Game73.RegionCompare',
];
for (const id of requiredPrologueTargets) {
  const target = targets.get(id);
  if (!target) {
    failures.push('core.json missing required target ' + id);
  } else if (!prologueOf(target)) {
    failures.push('core.json target ' + id + ' has an empty prologue');
  }
}
for (const name of ['GetInstanceID', 'FindObjectFromInstanceID']) {
  const id = declaredRefs.get('Unity73::' + name);
  record(Boolean(id), 'Game73.h missing Unity73::' + name);
  if (id) {
    const target = targets.get(id);
    record(Boolean(target), 'core.json missing Unity target ' + id);
    if (target) record(Boolean(target.scan && target.scan.pattern && target.scan.pattern.trim()), 'core.json Unity target ' + id + ' missing scan.pattern');
  }
}

// Collect every hook/instruction target used in unlock sources, including the
// InstallGameHook / InstallOne / damage-color table wrappers.
const hookTargets = new Map();
function addHookTarget(ns, name, file, kind) {
  const key = ns + '::' + name;
  if (!hookTargets.has(key)) hookTargets.set(key, []);
  hookTargets.get(key).push(kind + '@' + file);
}
for (const { file, text } of codeEntries) {
  for (const match of text.matchAll(/unlock_bridge::(AttachHook|AttachInstruction)\s*\(\s*(Game73|Unity73)::(\w+)\.id/g)) {
    addHookTarget(match[2], match[3], file, match[1]);
  }
  for (const match of text.matchAll(/InstallGameHook\s*\(\s*"[^"]*"\s*,\s*(Game73|Unity73)::(?!TargetRef\b)(\w+)/g)) {
    addHookTarget(match[1], match[2], file, 'InstallGameHook');
  }
  for (const match of text.matchAll(/InstallOne\s*\(\s*(Game73|Unity73)::(?!TargetRef\b)(\w+)/g)) {
    addHookTarget(match[1], match[2], file, 'InstallOne');
  }
  for (const match of text.matchAll(/\{\s*(Game73|Unity73)::(\w+)\s*,\s*\(void\*\)/g)) {
    addHookTarget(match[1], match[2], file, 'HookTable');
  }
}
assert.ok(hookTargets.size >= 30, 'expected at least 30 hook/instruction targets, found ' + hookTargets.size);
for (const [key, uses] of hookTargets) {
  const id = declaredRefs.get(key);
  if (!id) {
    failures.push('hook target ' + key + ' (' + uses.join(', ') + ') is not declared in Game73.h');
    continue;
  }
  const target = targets.get(id);
  if (!target) {
    failures.push('hook target ' + key + ' -> ' + id + ' is missing from core.json');
    continue;
  }
  if (!prologueOf(target)) {
    failures.push('hook/instruction target ' + id + ' (' + uses.join(', ') + ') has no prologue in core.json');
  }
}
for (const name of ['GetFrameCount', 'DisplayFog', 'CheckCanOpenMap', 'CookEntity', 'RegionCompare']) {
  record(hookTargets.has('Game73::' + name), 'unlock_bridge hook site for Game73::' + name + ' not found');
}
record(!hookTargets.has('Unity73::GetInstanceID') && !hookTargets.has('Unity73::FindObjectFromInstanceID'),
  'Unity grass helpers should stay mapped calls, not hooks');

// ---------------------------------------------------------------------------
// 4. Hook engine boundary: MinHook is allowed inside SpindleRuntime, while
//    bundled first-party mods link and call only the Spindle Mod API.
// ---------------------------------------------------------------------------
const modsDir = path.join(runtimeDir, 'mods');
const bundledModSources = walk(modsDir).filter((f) => /\.(?:cpp|cc|cxx|h|hpp|hh)$/i.test(f));
for (const file of bundledModSources) {
  const body = stripComments(readText(file));
  if (/\bMH_[A-Za-z0-9_]+\b/.test(body) || /\bMinHook\b/i.test(body) || /#\s*include\s*[<\"]MinHook\.h[>\"]/i.test(body)) {
    failures.push(rel(file) + ' calls or includes MinHook directly; bundled mods must use the Spindle Mod API');
  }
}

const cmake = readText(cmakePath);
const bundledTargets = ['SpindleSampleFpsUnlock', 'SpindleSampleTeamSwitchSkip', 'SpindleSampleFreecam', 'SpindleSampleUnlock'];
for (const target of bundledTargets) {
  const link = cmake.match(new RegExp('target_link_libraries\\(\\s*' + target + '\\b([^)]*)\\)'));
  assert.ok(link, 'target_link_libraries(' + target + ' ...) not found in CMakeLists.txt');
  const libs = link[1].split(/\s+/).filter(Boolean);
  record(libs.includes('spindle_mod_api'), target + ' does not link spindle_mod_api');
  record(!libs.some((lib) => /minhook/i.test(lib)), target + ' links MinHook directly; move hooks behind Spindle Mod API: ' + libs.join(' '));
}

const runtimeLink = cmake.match(/target_link_libraries\(\s*SpindleRuntime\b([^)]*)\)/);
assert.ok(runtimeLink, 'target_link_libraries(SpindleRuntime ...) not found in CMakeLists.txt');
// MinHook is the Runtime's internal hook engine and is intentionally allowed here.
record(/\bspindle_minhook\b/.test(runtimeLink[1]), 'SpindleRuntime no longer links its internal spindle_minhook engine');

const unlockLibrary = cmake.match(/add_library\(\s*SpindleSampleUnlock\s+SHARED\b([\s\S]*?)\)/);
assert.ok(unlockLibrary, 'add_library(SpindleSampleUnlock SHARED ...) not found in CMakeLists.txt');
const unlockSources = unlockLibrary[1].split(/\s+/).filter(Boolean);
assert.ok(unlockSources.includes('mods/unlock/unlock_main.cpp'), 'SpindleSampleUnlock must compile unlock_main.cpp');
for (const source of unlockSources) {
  record(!/\.(?:asm|s|inc)$/i.test(source) && !/AssetRegion/i.test(source),
    'SpindleSampleUnlock still compiles assembler source ' + source);
  assert.ok(fs.existsSync(path.join(runtimeDir, source)), 'CMake source does not exist: ' + source);
}
record(!/AssetRegion\.asm/i.test(cmake), 'CMakeLists.txt still references AssetRegion.asm');

// ---------------------------------------------------------------------------
// 5. Manifest and UI schema.
// ---------------------------------------------------------------------------
const manifest = JSON.parse(readText(path.join(modDir, 'spindle.mod.json')));
assert.equal(manifest.schemaVersion, 1, 'spindle.mod.json schemaVersion');
assert.equal(manifest.id, 'spindle.unlock', 'spindle.mod.json id');
assert.equal(manifest.entry, 'unlock.dll', 'spindle.mod.json entry');
assert.match(String(manifest.version), /^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/, 'spindle.mod.json version');
assert.ok(manifest.dependencies && /^>=\s*\d+\.\d+\.\d+/.test(String(manifest.dependencies.spindle || '')),
  'unlock manifest must depend on spindle >= x.y.z');
record(String(manifest.dependencies && manifest.dependencies.genshin || '').startsWith('7.3'),
  'unlock manifest genshin dependency must target 7.3.*');

const uiSchema = JSON.parse(readText(path.join(modDir, 'spindle.ui.json')));
assert.equal(uiSchema.schemaVersion, 1, 'spindle.ui.json schemaVersion');
assert.equal(uiSchema.configFile, 'unlock.txt', 'spindle.ui.json configFile');
assert.ok(Array.isArray(uiSchema.fields) && uiSchema.fields.length > 0, 'spindle.ui.json fields');
const configEntry = code('src/Spindle.Runtime/mods/unlock/Config/Config.cpp');
assert.match(configEntry.text, /unlock\.txt/, 'Config.cpp no longer reads unlock.txt');

// The legacy upstream directory/branding must stay gone.
const legacyName = String.fromCharCode(102, 117, 102, 117);
record(!fs.existsSync(path.join(modDir, legacyName)), 'legacy upstream directory still exists');
const legacyRe = new RegExp(legacyName, 'i');
for (const { file, rawLines } of codeEntries) {
  rawLines.forEach((line, index) => {
    if (legacyRe.test(line)) failures.push(file + ':' + (index + 1) + ' still mentions legacy upstream branding: ' + line.trim());
  });
}

assert.deepEqual(failures, [], 'unlock migration static checks failed:\n - ' + failures.join('\n - '));

console.log('UNLOCK API TEST PASS: ' + sourceFiles.length + ' unlock sources, ' + bundledModSources.length +
  ' bundled mod sources, ' + hookTargets.size + ' mapped hook/instruction targets with prologues, ' +
  declaredRefs.size + ' Game73/Unity TargetRefs; bundled mods use Spindle Mod API only (MinHook allowed inside SpindleRuntime); no unlock asm/code patches/local signature scans');
