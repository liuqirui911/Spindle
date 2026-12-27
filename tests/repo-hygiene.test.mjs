#!/usr/bin/env node
// Guardrail test for repository boundaries:
// - research/ is private/local-only and must never be tracked, staged, or packaged.
// - local build/output artifacts stay out of Git.
// - the pre-commit hook and release packager keep enforcing the same boundary.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const read = (p) => fs.readFileSync(path.join(repo, p), 'utf8');
const failures = [];
const check = (condition, message) => { if (!condition) failures.push(message); };

// 1. .gitignore must ignore the whole research tree, not a single subdirectory.
const ignoreLines = read('.gitignore')
  .split(/\r?\n/)
  .map((line) => line.trim())
  .filter((line) => line && !line.startsWith('#'));
check(ignoreLines.includes('/research/'), '.gitignore must contain the whole-root rule /research/');
for (const rule of ['/out/', '/build/', '/dist/']) {
  check(ignoreLines.includes(rule), '.gitignore must ignore local artifact directory ' + rule);
}
check(!ignoreLines.includes('/research/genshin-7.3.0/'),
  '.gitignore still has the old partial research rule; use /research/ so every private research file is covered');

// 2. Hook and packager guard must exist and contain explicit research checks.
const hookPath = path.join(repo, '.githooks', 'pre-commit');
check(fs.existsSync(hookPath), '.githooks/pre-commit is missing');
const hook = fs.existsSync(hookPath) ? read('.githooks/pre-commit') : '';
check(hook.includes('research') && hook.includes('git diff --cached'),
  'pre-commit hook must reject staged research/ and local artifact paths');
const packager = read('tools/package-release.ps1');
check(packager.includes('Assert-NoPrivateResearch') && packager.includes('release staging') && packager.includes('release zip'),
  'package-release.ps1 must guard both staging and zip against research/ leaks');
check(!/Copy-Item[^\r\n]*research/i.test(packager), 'package-release.ps1 must never copy from research/');
check(packager.includes("'(^|[\\\\/])research([\\\\/]|$)'"),
  'research path guards must match both / and \\ separators (zip entries on Windows use backslashes)');

// 3. Documentation must tell maintainers where the boundary is.
const agents = read('AGENTS.md');
const maintainers = read('docs/MAINTAINERS.md');
for (const [name, text] of [['AGENTS.md', agents], ['docs/MAINTAINERS.md', maintainers]]) {
  check(/research/i.test(text), name + ' must document the private research boundary');
  check(/GitHub/i.test(text), name + ' must explicitly mention the no-GitHub rule for research');
}

// 4. Git-level checks when running inside a worktree.
function git(args) {
  return spawnSync('git', args, { cwd: repo, encoding: 'utf8' });
}
const gitAvailable = git(['rev-parse', '--is-inside-work-tree']).status === 0;
if (gitAvailable) {
  for (const sample of [
    'research/IMPLEMENTATION_STATUS.md',
    'research/PLAN.md',
    'research/genshin-7.3.0/targets.json',
    'research/private/new-file.bin',
  ]) {
    const r = git(['check-ignore', '-q', '--no-index', sample]);
    check(r.status === 0, 'git check-ignore did not ignore private path: ' + sample);
  }
  const tracked = (git(['ls-files']).stdout || '').split(/\r?\n/).filter(Boolean);
  const badTracked = tracked.filter((p) => /^(?:research|out|build|dist)(?:\/|$)/.test(p) || /\.(?:obj|pdb|ilk)$/i.test(p));
  check(badTracked.length === 0, 'private/local artifacts are tracked: ' + badTracked.join(', '));
  if (fs.existsSync(path.join(repo, 'research'))) {
    const untracked = (git(['ls-files', '--others', '--exclude-standard']).stdout || '')
      .split(/\r?\n/)
      .filter(Boolean);
    const leaked = untracked.filter((p) => p.startsWith('research/'));
    check(leaked.length === 0, 'research/ files are not ignored: ' + leaked.slice(0, 5).join(', '));
  }
}

assert.deepEqual(failures, [], 'repository hygiene checks failed:\n - ' + failures.join('\n - '));
console.log('REPO HYGIENE TEST PASS: research/ ignored and guarded (gitignore + pre-commit + package staging/zip); public docs present');
