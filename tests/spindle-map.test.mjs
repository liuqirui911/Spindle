#!/usr/bin/env node
// Self-contained regression test for tools/generate-spindle-map.mjs and tools/query-spindle-map.mjs.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import crypto from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, '..');
const generator = path.join(repo, 'tools', 'generate-spindle-map.mjs');
const queryTool = path.join(repo, 'tools', 'query-spindle-map.mjs');
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'spindle-map-test-'));

function write(name, text) {
  fs.writeFileSync(path.join(work, name), text, 'utf8');
}

function run(args) {
  const result = spawnSync(process.execPath, args, { encoding: 'utf8' });
  return result;
}

try {
  const script = {
    ScriptMethod: [
      { Address: 0x1234, Name: 'Mock$$MapOnly', Signature: 'void Mock__MapOnly (Mock_o* __this, int32_t value, const MethodInfo* method);', TypeSignature: 'viii' },
      { Address: 0x1240, Name: 'Mock$$MapOnly', Signature: 'void Mock__MapOnly (Mock_o* __this, const MethodInfo* method);', TypeSignature: 'vii' },
      { Address: 0x1250, Name: 'Mock$$MapOnly', Signature: 'void Mock__MapOnly (Mock_o* __this, uint64_t value, const MethodInfo* method);', TypeSignature: 'viji' },
      { Address: 0x1300, Name: 'Mock$$Foo<System.Int32>', Signature: 'void Mock__Foo_System_Int32_ (Mock_o* __this, const MethodInfo* method);', TypeSignature: 'vii' }
    ]
  };
  write('script.json', JSON.stringify(script));
  write('generic.tsv', 'token\tspecIndex\tdeclaringType\tname\tclassInstIndex\tmethodInstIndex\tgmpIndex\trva\tclassArgs\tmethodArgs\n' +
    '5\t7\tMock\tFoo\t\t\t9\t0x1300\t\tInt32\n' +
    '6\t8\tMock\tAbstract\t\t\t10\t\t\tInt32\n');
  write('targets.json', JSON.stringify({ schemaVersion: 2, gameId: 'mock', gameVersion: 'test', module: 'Mock.exe', targets: [] }));

  const args = (out) => [generator, '--script', path.join(work, 'script.json'), '--generic', path.join(work, 'generic.tsv'),
    '--targets', path.join(work, 'targets.json'), '--out', out, '--quiet'];
  const outA = path.join(work, 'a.map');
  const outB = path.join(work, 'b.map');
  let r = run(args(outA));
  assert.equal(r.status, 0, r.stderr);
  r = run(args(outB));
  assert.equal(r.status, 0, r.stderr);
  const a = fs.readFileSync(outA);
  const b = fs.readFileSync(outB);
  assert.ok(a.equals(b), 'generator must be deterministic');
  const sidecar = fs.readFileSync(outA + '.sha256', 'utf8').trim().split(/\s+/)[0];
  assert.equal(sidecar, crypto.createHash('sha256').update(a).digest('hex'));

  r = run([queryTool, '--map', outA, '--verify', '--json']);
  assert.equal(r.status, 0, r.stderr);
  const verify = JSON.parse(r.stdout);
  assert.equal(verify.records, 4);
  assert.equal(verify.scriptMethods, 4);
  assert.equal(verify.genericRows, 2);
  assert.equal(verify.genericJoined, 1);
  assert.equal(verify.genericNoBody, 1);
  assert.equal(verify.sidecarOk, true);

  r = run([queryTool, '--map', outA, 'Mock::MapOnly()']);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /rva: 0x1240/);

  r = run([queryTool, '--map', outA, 'Mock::MapOnly']);
  assert.equal(r.status, 2, r.stdout + r.stderr);
  assert.match(r.stdout, /AMBIGUOUS/);
  assert.match(r.stdout, /0x1234/);
  assert.match(r.stdout, /0x1250/);

  r = run([queryTool, '--map', outA, 'Mock::MapOnly(int32_t)']);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /rva: 0x1234/);

  r = run([queryTool, '--map', outA, 'Mock::MapOnly(uint64_t)@0x1250']);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /rva: 0x1250/);

  r = run([queryTool, '--map', outA, 'Mock::MapOnly(int32_t)@0x1250']);
  assert.equal(r.status, 1, r.stdout + r.stderr);

  r = run([queryTool, '--map', outA, 'Mock::Foo<System.Int32>()']);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /rva: 0x1300/);
  assert.match(r.stdout, /generic: spec=7 gmp=9 token=5/);

  console.log('SPINDLE MAP TEST PASS: deterministic generation, checksum, lookup, overload/@rva disambiguation, generic metadata');
} finally {
  fs.rmSync(work, { recursive: true, force: true });
}
