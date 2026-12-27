#!/usr/bin/env node
// Regression test for tools/extract-unlock-offsets.py.
// Always validates the rule JSON against core.json, the residual Patterns.h
// field names, and the dump.cs layout rules.  When Python + pefile + capstone
// and YuanShen.exe are available, it also runs the full extraction self-test
// and a negative baseline test.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const rel = (p) => path.relative(repo, p).split(path.sep).join('/');
const read = (p) => fs.readFileSync(path.join(repo, p), 'utf8');
const failures = [];
const check = (condition, message) => { if (!condition) failures.push(message); };

const toolPath = path.join(repo, 'tools', 'extract-unlock-offsets.py');
const specPath = path.join(repo, 'tools', 'unlock-offset-rules.json');
const mappingPath = path.join(repo, 'mappings', 'genshin', '7.3.0', 'core.json');
const patternsPath = path.join(repo, 'src', 'Spindle.Runtime', 'mods', 'unlock', 'Patterns', 'Patterns.h');
const dumpPath = path.join(repo, 'research', 'genshin-7.3.0', 'analysis', 'rebuild_v5', 'dump', 'dump.cs');

check(fs.existsSync(toolPath), 'missing tools/extract-unlock-offsets.py');
check(fs.existsSync(specPath), 'missing tools/unlock-offset-rules.json');
const spec = JSON.parse(read('tools/unlock-offset-rules.json'));
const mapping = JSON.parse(read('mappings/genshin/7.3.0/core.json'));
const targets = new Map(mapping.targets.map((target) => [target.id, target]));

check(spec.schemaVersion === 1, 'offset rule spec schemaVersion must be 1');
check(Array.isArray(spec.anchorRules) && spec.anchorRules.length === 21,
  'expected 21 anchored field rules, got ' + (spec.anchorRules && spec.anchorRules.length));
check(Array.isArray(spec.binaryRules) && spec.binaryRules.length >= 10,
  'expected at least 10 binary rules');
check(Array.isArray(spec.layoutRules) && spec.layoutRules.length === 18,
  'expected 18 dump.cs layout rules, got ' + (spec.layoutRules && spec.layoutRules.length));
check(Array.isArray(spec.needsAnchor) && spec.needsAnchor.length === 2,
  'expected only InputModeField and ModuleTransitionSlot in needsAnchor');
const unresolvedNames = new Set((spec.needsAnchor || []).map((item) => item.field));
check(unresolvedNames.has('CameraTweaks.InputModeField'), 'InputModeField must remain needsAnchor');
check(unresolvedNames.has('DomainMap.ModuleTransitionSlot'), 'ModuleTransitionSlot must remain needsAnchor');
for (const rule of spec.layoutRules || []) {
  check(typeof rule.field === 'string' && typeof rule.type === 'string', 'layout rule missing field/type: ' + JSON.stringify(rule));
  if (rule.kind === 'fields') {
    check(Array.isArray(rule.fields) && rule.fields.length === rule.baseline.length,
      rule.field + ' fields and baseline length mismatch');
  } else {
    check(typeof rule.fieldPath === 'string' && rule.fieldPath.length > 0, rule.field + ' missing fieldPath');
  }
}

const anchorFields = new Set();
for (const rule of spec.anchorRules || []) {
  check(typeof rule.field === 'string' && !anchorFields.has(rule.field), 'duplicate/invalid anchor field ' + rule.field);
  anchorFields.add(rule.field);
  check(targets.has(rule.anchor), rule.field + ' references missing anchor ' + rule.anchor);
  check(rule.encoding === 'u8' || rule.encoding === 'u32', rule.field + ' has invalid encoding ' + rule.encoding);
  const size = rule.encoding === 'u8' ? 1 : 4;
  const offset = Number(BigInt(rule.offset));
  const tokens = targets.get(rule.anchor)?.scan.pattern.split(/\s+/) || [];
  if (offset + size <= tokens.length) {
    check(tokens.slice(offset, offset + size).every((token) => token === '?' || token === '??'),
      rule.field + ' field bytes are not wildcarded in ' + rule.anchor + ' scan.pattern');
  }
}

const binaryRuleFunctions = [];
for (const rule of spec.binaryRules || []) {
  if (rule.function) binaryRuleFunctions.push(rule.function);
  if (rule.kind === 'shared_rip') {
    check(Array.isArray(rule.fields) && rule.fields.length === 2, 'shared_rip rule must have two fields');
    for (const item of rule.fields || []) binaryRuleFunctions.push(item.function);
  }
  if (rule.kind === 'call_return_bias') {
    check(typeof rule.field === 'string' && rule.field.length > 0, 'call_return_bias rule missing field name');
    check(targets.has(rule.target), 'call_return_bias references missing target ' + rule.target);
  }
}
for (const targetId of binaryRuleFunctions) {
  check(targets.has(targetId), 'binary rule references missing function target ' + targetId);
}
for (const checkRule of spec.anchorChecks || []) {
  if (checkRule.kind === 'fieldsDiffer') {
    check(anchorFields.has(checkRule.left) && anchorFields.has(checkRule.right), 'fieldsDiffer references unknown fields');
  } else {
    check(targets.has(checkRule.anchor), 'anchorCheck references missing anchor ' + checkRule.anchor);
    check(anchorFields.has(checkRule.field), 'anchorCheck references unknown field ' + checkRule.field);
  }
}
for (const link of spec.linkChecks || []) {
  check(targets.has(link.anchor), 'linkCheck references missing anchor ' + link.anchor);
  check(targets.has(link.target), 'linkCheck references missing target ' + link.target);
}
for (const byteCheck of spec.byteChecks || []) {
  check(targets.has(byteCheck.anchor), 'byteCheck references missing anchor ' + byteCheck.anchor);
}

// Every constant still present in Patterns.h must have a corresponding rule or
// documented unresolved/constant entry in the spec.  This catches adding a new
// hardcoded offset without deciding whether the extractor can derive it.
const patternsText = fs.readFileSync(patternsPath, 'utf8');
const expectedResidualNames = [
  'InputModeField', 'KeyboardMouseMode',
  'MaximumFields', 'StateMode', 'StateBlend', 'StateRadiusMode',
  'DesiredPosition', 'CameraMode', 'EventTarget', 'CameraUp', 'Position', 'Orientation',
  'ArrayData',
  'DailyCallReturnBias', 'TypeToModules', 'GuardToModules',
  'ModuleSceneSlot', 'ModuleTransitionSlot', 'ModuleDungeonSlot',
  'SceneRootToScene', 'SceneToScript', 'ScriptState', 'SceneState',
  'TransitionRootToObject', 'TransitionState', 'TransitionDungeonId', 'DungeonId',
];
for (const name of expectedResidualNames) {
  check(new RegExp('\\b' + name + '\\b').test(patternsText), 'expected residual constant missing from Patterns.h: ' + name);
  check(new RegExp('\\b' + name + '\\b').test(JSON.stringify(spec)),
    'residual constant from Patterns.h is not represented in unlock-offset-rules.json: ' + name);
}

function pythonAvailable() {
  const candidates = process.env.PYTHON ? [process.env.PYTHON] : ['python', 'py'];
  for (const candidate of candidates) {
    const args = candidate === 'py' ? ['-3', '--version'] : ['--version'];
    const result = spawnSync(candidate, args, { encoding: 'utf8' });
    if (result.status === 0) return { command: candidate, prefix: candidate === 'py' ? ['-3'] : [] };
  }
  return null;
}

let cliMode = 'skipped (python unavailable)';
const python = pythonAvailable();
if (python) {
  const validate = spawnSync(python.command, [
    ...python.prefix, toolPath, '--validate-spec', '--spec', specPath, '--mapping', mappingPath,
  ], { cwd: repo, encoding: 'utf8' });
  check(validate.status === 0, 'python --validate-spec failed: ' + (validate.stderr || validate.stdout).trim());
  if (validate.status === 0) {
    check(/SPEC VALID: 21 anchor fields, 12 binary rules, 18 layout rules, 2 needs-anchor entries/.test(validate.stdout), 'unexpected validate-spec output: ' + validate.stdout.trim());
    cliMode = 'spec validated';
  }

  const deps = spawnSync(python.command, [...python.prefix, '-c', 'import pefile, capstone'], { encoding: 'utf8' });
  const exePath = process.env.SPINDLE_GAME_EXE ||
    'D:\\Program Files\\miHoYo Launcher\\games\\Genshin Impact Game\\YuanShen.exe';
  if (deps.status === 0 && fs.existsSync(exePath) && validate.status === 0) {
    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'spindle-unlock-offsets-'));
    const reportPath = path.join(tmpDir, 'report.json');
    const badSpecPath = path.join(tmpDir, 'bad-spec.json');
    try {
      const full = spawnSync(python.command, [
        ...python.prefix, toolPath, '--check', '--exe', exePath,
        '--mapping', mappingPath, '--spec', specPath, '--json', reportPath,
      ], { cwd: repo, encoding: 'utf8', timeout: 120000 });
      check(full.status === 0, 'full extractor --check failed: ' + (full.stderr || full.stdout).trim().split(/\r?\n/).slice(-8).join(' | '));
      if (full.status === 0) {
        check(/SELF TEST PASS: 131 targets, 92 prologues, 21\/21 anchor fields, 11\/11 required binary rules, 18\/18 dump-layout rules, 2 needs-anchor/.test(full.stdout),
          'unexpected extractor summary: ' + full.stdout.trim().split(/\r?\n/).slice(-1)[0]);
        const report = JSON.parse(fs.readFileSync(reportPath, 'utf8'));
        check(report.summary.ok === true, 'report summary.ok is not true');
        check(report.resolvedTargets === mapping.targets.length, 'resolved target count mismatch');
        check(report.prologuesVerified === 92, 'prologue count changed: ' + report.prologuesVerified);
        check(report.summary.anchorRequired === 21 && report.summary.anchorVerifiedRequired === 21,
          'not all anchored fields verified: ' + JSON.stringify(report.summary));
        check(report.summary.binaryOkRequired === report.summary.binaryRequired,
          'required binary rules have failures: ' + JSON.stringify(report.summary.failures));
        check(report.summary.layoutRequired === 18 && report.summary.layoutOkRequired === 18,
          'required layout rules have failures: ' + JSON.stringify(report.summary.failures));
        check(report.needsAnchor.length === spec.needsAnchor.length, 'needsAnchor count changed');
        const byField = new Map(report.binaryRules.filter((item) => item.field).map((item) => [item.field, item]));
        const byLayout = new Map(report.layoutRules.map((item) => [item.field, item]));
        check(byField.get('CameraDistance.StateMode')?.value === 0x13c, 'StateMode extraction must be 0x13C');
        check(byField.get('CameraCollision.SkipProtection')?.value === 0x291, 'SkipProtection extraction must be 0x291');
        check(byField.get('DisplayFog.StructureSize')?.value === 404, 'DisplayFog struct size must be 404');
        check(byField.get('DomainMap.ModuleDungeonSlot')?.value === 0x62c0, 'ModuleDungeonSlot extraction must be 0x62C0');
        const shared = report.binaryRules.find((item) => item.kind === 'shared_rip');
        check(JSON.stringify(shared?.values) === JSON.stringify([8, 18]), 'shared_rip Type/Guard offsets must be [0x8, 0x12]');
        if (fs.existsSync(dumpPath)) {
          for (const item of report.layoutRules) {
            check(item.status === 'verified', 'layout rule not verified: ' + item.field + ' ' + JSON.stringify(item.errors));
          }
          const maximum = byLayout.get('CameraDistance.MaximumFields');
          check(JSON.stringify(maximum?.values) === JSON.stringify([0x60, 0x64, 0x68, 0x6c, 0xa4, 0xa8, 0xac]),
            'MaximumFields layout values mismatch');
          check(byLayout.get('CameraCollision.CameraMode')?.value === 0x240, 'CameraMode layout must be 0x240');
          check(byLayout.get('CameraCollision.CameraUp')?.value === 0x18, 'CameraUp layout must be 0x18');
          check(byLayout.get('DomainMap.DungeonId')?.value === 0x1d4, 'DungeonId layout must be 0x1D4');
          check(JSON.stringify(byLayout.get('UpdateInnerTarget.Fields')?.values) === JSON.stringify([0x88, 0x94, 0x9c]),
            'UpdateInnerTarget layout values mismatch');
        }
        check(byField.get('CameraDistance.StateRadiusMode')?.status === 'prior_guided' &&
          JSON.stringify(byField.get('CameraDistance.StateRadiusMode')?.alternatives) === JSON.stringify(['0x4C8', '0x4CC', '0x4D0', '0x4D4', '0x4D8']),
          'StateRadiusMode must expose prior-guided alternatives');
        cliMode = 'full extraction verified';
      }

      const badSpec = JSON.parse(fs.readFileSync(specPath, 'utf8'));
      const stateMode = badSpec.binaryRules.find((item) => item.field === 'CameraDistance.StateMode');
      stateMode.baseline = '0x999';
      fs.writeFileSync(badSpecPath, JSON.stringify(badSpec, null, 2));
      const bad = spawnSync(python.command, [
        ...python.prefix, toolPath, '--check', '--exe', exePath,
        '--mapping', mappingPath, '--spec', badSpecPath,
      ], { cwd: repo, encoding: 'utf8', timeout: 120000 });
      check(bad.status === 1, 'negative baseline test must exit 1, got ' + bad.status);
      check(/SELF TEST FAIL/.test(bad.stdout), 'negative baseline test must report SELF TEST FAIL');
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }
  } else if (deps.status !== 0) {
    cliMode = 'spec validated (pefile/capstone unavailable for full extraction)';
  } else if (!fs.existsSync(exePath)) {
    cliMode = 'spec validated (YuanShen.exe not present for full extraction)';
  }
}

assert.deepEqual(failures, [], 'unlock offset extractor checks failed:\n - ' + failures.join('\n - '));
console.log('UNLOCK OFFSET EXTRACTOR TEST PASS: spec and Patterns.h coverage verified; ' + cliMode);
