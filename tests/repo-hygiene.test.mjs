#!/usr/bin/env node
// Guardrail test for repository boundaries:
// - research/ and AI guidance files are local-only and must never be tracked, staged, or packaged.
// - local build/output artifacts stay out of Git.
// - the pre-commit hook and release packagers keep enforcing the same boundary.
// - README.md stays human-facing without AI relay instructions.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const read = (p) => fs.readFileSync(path.join(repo, p), 'utf8');
const failures = [];
const check = (condition, message) => { if (!condition) failures.push(message); };

const requiredAiIgnoreRules = [
  'AGENTS.md',
  'CLAUDE.md',
  'GEMINI.md',
  '.cursorrules',
  '.windsurfrules',
  '.clinerules',
  '.github/copilot-instructions.md',
];

// 1. .gitignore must ignore the whole research tree and AI guidance files.
const ignoreLines = read('.gitignore')
  .split(/\r?\n/)
  .map((line) => line.trim())
  .filter((line) => line && !line.startsWith('#'));
check(ignoreLines.includes('/research/'), '.gitignore must contain the whole-root rule /research/');
for (const rule of ['/out/', '/build/', '/dist/']) {
  check(ignoreLines.includes(rule), '.gitignore must ignore local artifact directory ' + rule);
}
for (const rule of requiredAiIgnoreRules) {
  check(ignoreLines.includes(rule), '.gitignore must ignore AI guidance file ' + rule);
}
check(!ignoreLines.includes('/research/genshin-7.3.0/'),
  '.gitignore still has the old partial research rule; use /research/ so every private research file is covered');

// 2. Hook and packager guards must exist and contain explicit research + AI guidance checks.
const hookPath = path.join(repo, '.githooks', 'pre-commit');
check(fs.existsSync(hookPath), '.githooks/pre-commit is missing');
const hook = fs.existsSync(hookPath) ? read('.githooks/pre-commit') : '';
check(hook.includes('research') && hook.includes('git diff --cached') && hook.includes('AGENTS'),
  'pre-commit hook must reject staged research/, AI guidance files (e.g. AGENTS.md), and local artifact paths');
check(!fs.existsSync(path.join(repo, 'tools', 'package-offline-bundle.ps1')),
  'tools/package-offline-bundle.ps1 must stay removed; offline bundles are no longer distributed');
for (const [label, scriptPath, stagingLabel, zipLabel] of [
  ['package-release.ps1', 'tools/package-release.ps1', 'release staging', 'release zip'],
  ['package-launcher.ps1', 'tools/package-launcher.ps1', 'launcher staging', 'launcher zip'],
]) {
  const packager = read(scriptPath);
  check(packager.includes('Assert-NoPrivateResearch') && packager.includes(stagingLabel) && packager.includes(zipLabel),
    label + ' must guard both staging and zip against research/ and AI guidance leaks');
  check(!/Copy-Item[^\r\n]*research/i.test(packager), label + ' must never copy from research/');
  check(packager.includes("'(^|[\\\\/])research([\\\\/]|$)'"),
    label + ' research path guards must match both / and \\ separators (zip entries on Windows use backslashes)');
  check(packager.includes('AGENTS|CLAUDE|GEMINI'),
    label + ' must block AI guidance files from entering staging or zip');
  check(packager.includes('spindle\\.(mod|ui)\\.json') && packager.includes('mods'),
    label + ' must reject bundled mods from entering staging or zip');
}
const instPackager = read('tools/package-installer.ps1');
check(instPackager.includes('Assert-CleanPayloadZip') && instPackager.includes('research') && instPackager.includes('AGENTS|CLAUDE|GEMINI') && instPackager.includes('spindle\\.(mod|ui)\\.json'),
  'package-installer.ps1 must reject research/, AI guidance files, and bundled mods');

// 3. Public docs: MAINTAINERS.md keeps the no-GitHub rule; README.md stays human-facing.
const maintainers = read('docs/MAINTAINERS.md');
check(/research/i.test(maintainers), 'docs/MAINTAINERS.md must document the private research boundary');
check(/GitHub/i.test(maintainers), 'docs/MAINTAINERS.md must explicitly mention the no-GitHub rule for research');
const readme = read('README.md');
for (const forbidden of ['AGENTS.md', 'Agent 接力', 'research/IMPLEMENTATION_STATUS.md']) {
  check(!readme.includes(forbidden), 'README.md must stay human-facing and must not contain ' + forbidden);
}

// 4. Git-level checks when running inside a worktree.
function git(args) {
  return spawnSync('git', args, { cwd: repo, encoding: 'utf8' });
}
const gitAvailable = git(['rev-parse', '--is-inside-work-tree']).status === 0;
if (gitAvailable) {
  for (const sample of [
    'research/AGENTS.md',
    'research/IMPLEMENTATION_STATUS.md',
    'research/PLAN.md',
    'research/genshin-7.3.0/targets.json',
    'research/private/new-file.bin',
    'AGENTS.md',
    'docs/AGENTS.md',
    'CLAUDE.md',
    'GEMINI.md',
    '.cursorrules',
    '.github/copilot-instructions.md',
  ]) {
    const r = git(['check-ignore', '-q', '--no-index', sample]);
    check(r.status === 0, 'git check-ignore did not ignore private/AI path: ' + sample);
  }
  const tracked = (git(['ls-files']).stdout || '').split(/\r?\n/).filter(Boolean);
  const badPathRe = /^(?:research|out|build|dist|\.cursor|\.claude|\.agent)(?:\/|$)|\.(?:obj|pdb|ilk)$|(?:^|\/)(?:AGENTS|CLAUDE|GEMINI)\.md$|(?:^|\/)\.(?:cursorrules|windsurfrules|clinerules)$|^\.github\/copilot-instructions\.md$/i;
  const badTracked = tracked.filter((p) => badPathRe.test(p));
  check(badTracked.length === 0, 'private/local/AI guidance files are tracked: ' + badTracked.join(', '));
  if (fs.existsSync(path.join(repo, 'research'))) {
    const untracked = (git(['ls-files', '--others', '--exclude-standard']).stdout || '')
      .split(/\r?\n/)
      .filter(Boolean);
    const leaked = untracked.filter((p) => p.startsWith('research/'));
    check(leaked.length === 0, 'research/ files are not ignored: ' + leaked.slice(0, 5).join(', '));
  }
}

assert.deepEqual(failures, [], 'repository hygiene checks failed:\n - ' + failures.join('\n - '));
console.log('REPO HYGIENE TEST PASS: research/ and AI guidance files ignored and guarded (gitignore + pre-commit + package staging/zip); README.md human-facing');
