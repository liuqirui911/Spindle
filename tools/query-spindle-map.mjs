#!/usr/bin/env node
// Inspect or query a spindle.map file.
// Usage: node tools/query-spindle-map.mjs [--map <spindle.map>] [--json] [--all] [--verify] [<symbol>]
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, '..');
const defaultMap = path.join(repoRoot, 'mappings', 'genshin', '7.3.0', 'spindle.map');
const HEADER_SIZE = 512;
const RECORD_SIZE = 48;

function usage() {
  console.log('Usage: node tools/query-spindle-map.mjs [--map <spindle.map>] [--json] [--all] [--verify] [<symbol>]');
  console.log('Symbol forms: Type$$Method | Type::Method | Type::Method(int32_t) | Name@0xRVA');
  console.log('Run with --verify and no symbol to validate header, checksum, string tables and record ordering.');
}

function parseArgs(argv) {
  const opts = { map: defaultMap, json: false, all: false, verify: false, symbol: null };
  for (let i = 2; i < argv.length; ++i) {
    const a = argv[i];
    if (a === '--map') { opts.map = argv[++i]; }
    else if (a === '--json') opts.json = true;
    else if (a === '--all') opts.all = true;
    else if (a === '--verify') opts.verify = true;
    else if (a === '--help' || a === '-h') { usage(); process.exit(0); }
    else if (a.startsWith('--')) throw new Error('unknown argument: ' + a);
    else if (opts.symbol === null) opts.symbol = a;
    else throw new Error('unexpected extra argument: ' + a);
  }
  if (!opts.map) throw new Error('missing value for --map');
  return opts;
}

function hashBuffers(a, b, bytes) {
  for (let i = 0; i < bytes.length; ++i) {
    const c = bytes[i];
    a = Math.imul(a ^ c, 0x01000193) >>> 0;
    b = Math.imul(b ^ c, 0x85ebca6b) >>> 0;
  }
  return [a, b];
}

function readCString(buf, offset, capacity, what) {
  const slice = buf.subarray(offset, offset + capacity);
  const nul = slice.indexOf(0);
  if (nul < 0) throw new Error(what + ' is not NUL-terminated');
  return slice.toString('utf8', 0, nul);
}

function loadMap(file) {
  const buf = fs.readFileSync(file);
  if (buf.length < HEADER_SIZE) throw new Error('file is smaller than the header');
  if (buf.toString('ascii', 0, 8) !== 'SPNDMAP\0') throw new Error('bad magic (expected SPNDMAP)');
  const h = {
    version: buf.readUInt32LE(0x08), headerSize: buf.readUInt32LE(0x0c), totalSize: buf.readUInt32LE(0x10),
    flags: buf.readUInt32LE(0x14), recordCount: buf.readUInt32LE(0x18), recordSize: buf.readUInt32LE(0x1c),
    prefixCount: buf.readUInt32LE(0x20), prefixOffsetsOffset: buf.readUInt32LE(0x24), prefixDataOffset: buf.readUInt32LE(0x28), prefixDataSize: buf.readUInt32LE(0x2c),
    methodCount: buf.readUInt32LE(0x30), methodOffsetsOffset: buf.readUInt32LE(0x34), methodDataOffset: buf.readUInt32LE(0x38), methodDataSize: buf.readUInt32LE(0x3c),
    paramCount: buf.readUInt32LE(0x40), paramOffsetsOffset: buf.readUInt32LE(0x44), paramDataOffset: buf.readUInt32LE(0x48), paramDataSize: buf.readUInt32LE(0x4c),
    typeSigCount: buf.readUInt32LE(0x50), typeSigOffsetsOffset: buf.readUInt32LE(0x54), typeSigDataOffset: buf.readUInt32LE(0x58), typeSigDataSize: buf.readUInt32LE(0x5c),
    recordsOffset: buf.readUInt32LE(0x60), recordsSize: buf.readUInt32LE(0x64),
    scriptMethodCount: buf.readUInt32LE(0x68), genericRowCount: buf.readUInt32LE(0x6c), genericJoinedCount: buf.readUInt32LE(0x70), genericNoBodyCount: buf.readUInt32LE(0x74), coreTargetCount: buf.readUInt32LE(0x78),
    imageSize: buf.readUInt32LE(0x7c), moduleTimestamp: buf.readUInt32LE(0x80), moduleFileSize: buf.readUInt32LE(0x84), moduleIdentity: buf.readUInt32LE(0x88),
    bodyHashA: buf.readUInt32LE(0x90), bodyHashB: buf.readUInt32LE(0x94),
    moduleSha: buf.subarray(0x98, 0xb8).toString('hex'),
    scriptSha: buf.subarray(0xb8, 0xd8).toString('hex'),
    genericSha: buf.subarray(0xd8, 0xf8).toString('hex'),
    targetsSha: buf.subarray(0xf8, 0x118).toString('hex'),
    gameId: readCString(buf, 0x118, 32, 'gameId'),
    gameVersion: readCString(buf, 0x138, 32, 'gameVersion'),
    module: readCString(buf, 0x158, 64, 'module'),
    generator: readCString(buf, 0x198, 32, 'generator')
  };
  if (h.version !== 1) throw new Error('unsupported version ' + h.version);
  if (h.headerSize !== HEADER_SIZE || h.totalSize !== buf.length) throw new Error('header/total size mismatch');
  if (h.recordSize !== RECORD_SIZE || h.recordsSize !== h.recordCount * RECORD_SIZE) throw new Error('record size mismatch');
  if (h.recordsOffset + h.recordsSize > buf.length) throw new Error('record section is outside the file');
  const [a, b] = hashBuffers(0x811c9dc5, 0x9e3779b9, buf.subarray(HEADER_SIZE));
  if (a !== h.bodyHashA || b !== h.bodyHashB) {
    throw new Error('body checksum mismatch: header ' + h.bodyHashA.toString(16).padStart(8, '0') + h.bodyHashB.toString(16).padStart(8, '0') +
      ', computed ' + a.toString(16).padStart(8, '0') + b.toString(16).padStart(8, '0'));
  }
  const makeTable = (count, offsetsOffset, dataOffset, dataSize, name) => {
    if (count === 0 || dataSize === 0) throw new Error(name + ' table is empty');
    const offsetsBytes = (count + 1) * 4;
    if (offsetsOffset + offsetsBytes > buf.length || dataOffset + dataSize > buf.length) throw new Error(name + ' table is outside the file');
    const offsets = new Uint32Array(count + 1);
    for (let i = 0; i <= count; ++i) offsets[i] = buf.readUInt32LE(offsetsOffset + i * 4);
    if (offsets[0] !== 0 || offsets[count] !== dataSize) throw new Error(name + ' offsets endpoints are invalid');
    const strings = new Array(count);
    for (let i = 0; i < count; ++i) {
      if (offsets[i + 1] <= offsets[i] || offsets[i + 1] > dataSize) throw new Error(name + ' offset ' + i + ' is invalid');
      if (buf[dataOffset + offsets[i + 1] - 1] !== 0) throw new Error(name + ' string ' + i + ' is not NUL-terminated');
      strings[i] = buf.toString('utf8', dataOffset + offsets[i], dataOffset + offsets[i + 1] - 1);
    }
    return { count, dataOffset, offsets, strings };
  };
  const tables = {
    prefix: makeTable(h.prefixCount, h.prefixOffsetsOffset, h.prefixDataOffset, h.prefixDataSize, 'prefix'),
    method: makeTable(h.methodCount, h.methodOffsetsOffset, h.methodDataOffset, h.methodDataSize, 'method'),
    param: makeTable(h.paramCount, h.paramOffsetsOffset, h.paramDataOffset, h.paramDataSize, 'param'),
    typeSig: makeTable(h.typeSigCount, h.typeSigOffsetsOffset, h.typeSigDataOffset, h.typeSigDataSize, 'typeSig')
  };
  const readRecord = (i) => {
    const o = h.recordsOffset + i * RECORD_SIZE;
    return {
      typeId: buf.readUInt32LE(o), methodId: buf.readUInt32LE(o + 4), paramId: buf.readUInt32LE(o + 8), rva: buf.readUInt32LE(o + 12),
      typeSigId: buf.readUInt32LE(o + 16), flags: buf.readUInt32LE(o + 20), spec: buf.readUInt32LE(o + 24), gmp: buf.readUInt32LE(o + 28),
      token: buf.readUInt32LE(o + 32), sigA: buf.readUInt32LE(o + 40), sigB: buf.readUInt32LE(o + 44)
    };
  };
  const describeRecord = (r) => {
    const prefix = tables.prefix.strings[r.typeId];
    const suffix = tables.method.strings[r.methodId];
    return {
      name: prefix + '$$' + suffix,
      alias: prefix + '::' + suffix,
      rva: '0x' + r.rva.toString(16).toUpperCase(),
      typeSignature: tables.typeSig.strings[r.typeSigId],
      parameters: tables.param.strings[r.paramId],
      generic: (r.flags & 2) !== 0,
      specIndex: r.spec ? r.spec - 1 : null,
      gmpIndex: r.gmp ? r.gmp - 1 : null,
      token: r.token ? r.token - 1 : null,
      signatureChecksum: (r.sigA.toString(16).padStart(8, '0') + r.sigB.toString(16).padStart(8, '0')).toUpperCase()
    };
  };
  return { buf, h, tables, readRecord, describeRecord };
}

function verifyMap(map, file) {
  const { buf, h, tables, readRecord } = map;
  const checkSorted = (table, name) => {
    for (let i = 1; i < table.count; ++i) {
      if (!(table.strings[i - 1] < table.strings[i])) throw new Error(name + ' table is not strictly sorted at ' + i);
    }
  };
  checkSorted(tables.prefix, 'prefix'); checkSorted(tables.method, 'method'); checkSorted(tables.param, 'param'); checkSorted(tables.typeSig, 'typeSig');
  if (tables.param.strings[0] !== '') throw new Error('param table must start with the empty parameter list');
  if (h.recordCount === 0) throw new Error('record count is zero');
  let prev = null;
  let maxRva = 0;
  for (let i = 0; i < h.recordCount; ++i) {
    const r = readRecord(i);
    if (r.typeId >= tables.prefix.count || r.methodId >= tables.method.count || r.paramId >= tables.param.count || r.typeSigId >= tables.typeSig.count) {
      throw new Error('record ' + i + ' references an out-of-range string id');
    }
    if (r.rva === 0) throw new Error('record ' + i + ' has a zero RVA');
    if (h.moduleIdentity && r.rva >= h.imageSize) throw new Error('record ' + i + ' RVA exceeds image size');
    if (r.rva > maxRva) maxRva = r.rva;
    const key = [r.typeId, r.methodId, r.paramId, r.rva, r.typeSigId, r.sigA, r.sigB];
    if (prev) {
      for (let k = 0; k < key.length; ++k) {
        if (key[k] < prev[k]) throw new Error('records are not sorted at ' + i + ' (field ' + k + ')');
        if (key[k] > prev[k]) break;
      }
    }
    prev = key;
  }
  const digest = crypto.createHash('sha256').update(buf).digest('hex');
  const sidecar = file + '.sha256';
  let sidecarOk = null;
  if (fs.existsSync(sidecar)) {
    const expected = fs.readFileSync(sidecar, 'utf8').trim().split(/\s+/)[0].toLowerCase();
    sidecarOk = expected === digest;
    if (!sidecarOk) throw new Error('sha256 sidecar mismatch');
  }
  return { digest, sidecarOk, maxRva };
}

function normalizeParam(text) {
  return text.replace(/[ \t\r\n]/g, '');
}

function findString(table, value) {
  let lo = 0;
  let hi = table.count;
  while (lo < hi) {
    const mid = lo + ((hi - lo) >> 1);
    const cmp = table.strings[mid] < value ? -1 : table.strings[mid] > value ? 1 : 0;
    if (cmp < 0) lo = mid + 1; else if (cmp > 0) hi = mid; else return mid;
  }
  return -1;
}

function parseQuery(input) {
  let q = input.trim();
  let wantedRva = null;
  const at = q.lastIndexOf('@');
  if (at >= 0) {
    const suffix = q.slice(at + 1);
    if (!/^0x[0-9a-fA-F]{1,8}$/.test(suffix)) throw new Error('invalid @0xRVA suffix');
    wantedRva = Number.parseInt(suffix.slice(2), 16);
    if (wantedRva === 0) throw new Error('invalid zero RVA');
    q = q.slice(0, at).trim();
  }
  if (!q.includes('$$')) {
    const sep = q.indexOf('::');
    if (sep < 0) throw new Error('symbol must use Type::Method or Type$$Method form');
    q = q.slice(0, sep) + '$$' + q.slice(sep + 2);
  }
  const sep = q.indexOf('$$');
  const typePart = q.slice(0, sep);
  let methodPart = q.slice(sep + 2);
  let param = null;
  const open = methodPart.indexOf('(');
  if (open >= 0) {
    if (!methodPart.endsWith(')') || methodPart.indexOf('(', open + 1) >= 0 || methodPart.indexOf(')', open) !== methodPart.length - 1) {
      throw new Error('malformed parameter list');
    }
    param = normalizeParam(methodPart.slice(open + 1, -1));
    methodPart = methodPart.slice(0, open);
  }
  return { typePart, methodPart, param, wantedRva };
}

function main() {
  const opts = parseArgs(process.argv);
  const map = loadMap(path.resolve(opts.map));
  if (opts.verify) {
    const v = verifyMap(map, path.resolve(opts.map));
    const summary = {
      map: path.resolve(opts.map),
      bytes: map.buf.length,
      sha256: v.digest,
      sidecarOk: v.sidecarOk,
      game: map.h.gameId + '/' + map.h.gameVersion,
      module: map.h.module,
      moduleIdentity: Boolean(map.h.moduleIdentity),
      moduleImageSize: '0x' + map.h.imageSize.toString(16),
      records: map.h.recordCount,
      scriptMethods: map.h.scriptMethodCount,
      genericRows: map.h.genericRowCount,
      genericJoined: map.h.genericJoinedCount,
      genericNoBody: map.h.genericNoBodyCount,
      coreTargets: map.h.coreTargetCount,
      typePrefixes: map.tables.prefix.count,
      methodSuffixes: map.tables.method.count,
      parameterLists: map.tables.param.count,
      typeSignatures: map.tables.typeSig.count,
      maxRva: '0x' + v.maxRva.toString(16),
      bodyChecksum: map.h.bodyHashA.toString(16).padStart(8, '0') + map.h.bodyHashB.toString(16).padStart(8, '0')
    };
    if (opts.json) console.log(JSON.stringify(summary, null, 2));
    else console.log('VERIFY PASS: ' + JSON.stringify(summary, null, 2));
  }
  if (!opts.symbol) {
    if (!opts.verify) usage();
    process.exitCode = 0;
    return;
  }
  const q = parseQuery(opts.symbol);
  const typeId = findString(map.tables.prefix, q.typePart);
  const methodId = findString(map.tables.method, q.methodPart);
  if (typeId < 0 || methodId < 0) {
    if (opts.json) console.log(JSON.stringify({ query: opts.symbol, found: false, reason: 'name not found' }));
    else console.log('not found: ' + opts.symbol);
    process.exitCode = 1;
    return;
  }
  let paramId = null;
  if (q.param !== null) {
    paramId = findString(map.tables.param, q.param);
    if (paramId < 0) {
      if (opts.json) console.log(JSON.stringify({ query: opts.symbol, found: false, reason: 'parameter list not found' }));
      else console.log('not found (parameter list): ' + opts.symbol);
      process.exitCode = 1;
      return;
    }
  }
  const matches = [];
  for (let i = 0; i < map.h.recordCount; ++i) {
    const r = map.readRecord(i);
    if (r.typeId !== typeId || r.methodId !== methodId) continue;
    if (paramId !== null && r.paramId !== paramId) continue;
    if (q.wantedRva !== null && r.rva !== q.wantedRva) continue;
    matches.push(map.describeRecord(r));
  }
  if (matches.length === 0) {
    if (opts.json) console.log(JSON.stringify({ query: opts.symbol, found: false, reason: 'no matching record' }));
    else console.log('not found: ' + opts.symbol);
    process.exitCode = 1;
    return;
  }
  const distinctRvas = [...new Set(matches.map((m) => m.rva))];
  const ambiguous = distinctRvas.length > 1;
  const out = {
    query: opts.symbol,
    found: true,
    ambiguous,
    matches: (opts.all || ambiguous) ? matches : [matches[0]]
  };
  if (opts.json) console.log(JSON.stringify(out, null, 2));
  else {
    if (ambiguous) console.log('AMBIGUOUS: ' + matches.length + ' matching records, ' + distinctRvas.length + ' distinct RVAs (append @0xRVA or a parameter list)');
    for (const m of out.matches) {
      console.log(m.alias + (m.parameters ? '(' + m.parameters + ')' : '()'));
      console.log('  dumper: ' + m.name);
      console.log('  rva: ' + m.rva + '  typeSig: ' + m.typeSignature + '  params: ' + (m.parameters || '<empty>'));
      if (m.generic) console.log('  generic: spec=' + m.specIndex + ' gmp=' + m.gmpIndex + ' token=' + m.token);
    }
  }
  process.exitCode = ambiguous ? 2 : 0;
}

try {
  main();
} catch (err) {
  console.error('query-spindle-map: ' + (err && err.message ? err.message : err));
  process.exit(1);
}
