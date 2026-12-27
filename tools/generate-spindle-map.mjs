#!/usr/bin/env node
// Generate mappings/<game>/<version>/spindle.map from the v5 dump inputs.
// Usage: node tools/generate-spindle-map.mjs [options]
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, '..');
const defaults = {
  script: path.join(repoRoot, 'research', 'genshin-7.3.0', 'analysis', 'rebuild_v5', 'dump', 'script.json'),
  generic: path.join(repoRoot, 'research', 'genshin-7.3.0', 'analysis', 'rebuild_v5', 'generic_rvas.tsv'),
  targets: path.join(repoRoot, 'research', 'genshin-7.3.0', 'targets.json'),
  out: path.join(repoRoot, 'mappings', 'genshin', '7.3.0', 'spindle.map'),
  exe: ''
};

function usage() {
  console.log('Usage: node tools/generate-spindle-map.mjs [--script <script.json>] [--generic <generic_rvas.tsv>]');
  console.log('       [--targets <targets.json>] [--out <spindle.map>] [--exe <YuanShen.exe>] [--quiet]');
}

function parseArgs(argv) {
  const opts = { ...defaults, quiet: false };
  for (let i = 2; i < argv.length; ++i) {
    const a = argv[i];
    if (a === '--script' || a === '--generic' || a === '--targets' || a === '--out' || a === '--exe') {
      if (i + 1 >= argv.length) throw new Error('missing value for ' + a);
      opts[a.slice(2)] = argv[++i];
    } else if (a === '--quiet') {
      opts.quiet = true;
    } else if (a === '--help' || a === '-h') {
      usage();
      process.exit(0);
    } else {
      throw new Error('unknown argument: ' + a);
    }
  }
  return opts;
}

function sha256(buf) {
  return crypto.createHash('sha256').update(buf).digest();
}

function fnvPairUpdate(a, b, bytes) {
  for (let i = 0; i < bytes.length; ++i) {
    const c = bytes[i];
    a = Math.imul(a ^ c, 0x01000193) >>> 0;
    b = Math.imul(b ^ c, 0x85ebca6b) >>> 0;
  }
  return [a, b];
}

function fnvPairString(text) {
  let a = 0x811c9dc5;
  let b = 0x9e3779b9;
  for (let i = 0; i < text.length; ++i) {
    const c = text.charCodeAt(i);
    if (c > 0x7f) throw new Error('non-ASCII character in symbol text');
    a = Math.imul(a ^ c, 0x01000193) >>> 0;
    b = Math.imul(b ^ c, 0x85ebca6b) >>> 0;
  }
  return [a, b];
}

function hashBytes(bytes) {
  return fnvPairUpdate(0x811c9dc5, 0x9e3779b9, bytes);
}

function assertAscii(value, what, allowEmpty = false) {
  if (typeof value !== 'string' || (!allowEmpty && value.length === 0)) throw new Error(what + ' must be a non-empty string');
  for (let i = 0; i < value.length; ++i) {
    const c = value.charCodeAt(i);
    if (c < 0x20 || c > 0x7e) throw new Error(what + ' contains non-printable/non-ASCII characters: ' + value.slice(0, 80));
  }
}

function parseParamsFromSignature(signature, methodName) {
  if (typeof signature !== 'string') throw new Error('signature missing for ' + methodName);
  const open = signature.indexOf(' (');
  if (open < 0 || !signature.endsWith(');')) throw new Error('unexpected signature format for ' + methodName + ': ' + signature);
  const inside = signature.slice(open + 2, -2);
  const parts = inside.length === 0 ? [] : inside.split(', ');
  const params = [];
  for (const part of parts) {
    const sp = part.lastIndexOf(' ');
    if (sp <= 0) throw new Error('unexpected parameter text for ' + methodName + ': ' + part);
    const type = part.slice(0, sp);
    const name = part.slice(sp + 1);
    if (name === '__this') continue;
    if (name === 'method' && /^const MethodInfo(?:_[0-9A-Fa-f]+)?\*$/.test(type)) continue;
    params.push(type);
  }
  return { params: params.join(',') };
}

function normalizeUnit(text) {
  return text
    .replace(/\x60\d+/g, '')
    .replace(/\s+/g, '')
    .replace(/(?:[A-Za-z_][A-Za-z0-9_]*\.)+/g, '')
    .replace(/__TypeDef_/g, '__TD_');
}

function splitGenericArgs(inner) {
  const parts = [];
  let depth = 0;
  let cur = '';
  for (const ch of inner) {
    if (ch === '<') ++depth;
    else if (ch === '>') --depth;
    if (ch === ',' && depth === 0) {
      parts.push(cur);
      cur = '';
    } else {
      cur += ch;
    }
  }
  parts.push(cur);
  return parts;
}

function normalizeType(text) {
  let t = normalizeUnit(text);
  if (t.endsWith('>') && t.includes('<')) {
    const lt = t.indexOf('<');
    const base = t.slice(0, lt);
    const args = t.slice(lt + 1, -1);
    return base + '<' + splitGenericArgs(args).map(normalizeType).join(',') + '>';
  }
  return t;
}

function normalizedScriptKey(name) {
  const idx = name.indexOf('$$');
  return normalizeType(name.slice(0, idx)) + '$$' + normalizeType(name.slice(idx + 2));
}

function normalizedTsvKey(row) {
  const args = (value) => value ? value.split('|').map(normalizeType).join(',') : '';
  let type = normalizeType(row.declaringType);
  if (row.classArgs) type += '<' + args(row.classArgs) + '>';
  let method = normalizeType(row.name);
  if (row.methodArgs) method += '<' + args(row.methodArgs) + '>';
  return type + '$$' + method;
}

function parseTsv(text, sourceName) {
  const lines = text.split(/\r?\n/);
  while (lines.length && lines[lines.length - 1] === '') lines.pop();
  if (lines.length === 0) throw new Error(sourceName + ' is empty');
  const header = lines[0].split('\t');
  const required = ['token', 'specIndex', 'declaringType', 'name', 'classInstIndex', 'methodInstIndex', 'gmpIndex', 'rva', 'classArgs', 'methodArgs'];
  for (const col of required) {
    if (!header.includes(col)) throw new Error(sourceName + ' missing column ' + col);
  }
  const idx = Object.fromEntries(header.map((h, i) => [h, i]));
  const rows = [];
  for (let i = 1; i < lines.length; ++i) {
    if (!lines[i]) continue;
    const cells = lines[i].split('\t');
    if (cells.length !== header.length) throw new Error(sourceName + ' line ' + (i + 1) + ' has ' + cells.length + ' columns');
    const row = {};
    for (const col of required) row[col] = cells[idx[col]];
    rows.push(row);
  }
  return rows;
}

function parseExeIdentity(exePath) {
  const file = fs.readFileSync(exePath);
  if (file.length < 0x400) throw new Error('executable too small: ' + exePath);
  if (file.toString('ascii', 0, 2) !== 'MZ') throw new Error('missing MZ header: ' + exePath);
  const pe = file.readUInt32LE(0x3c);
  if (pe + 0x108 > file.length) throw new Error('invalid PE header offset: ' + exePath);
  if (file.toString('ascii', pe, pe + 4) !== 'PE\0\0') throw new Error('missing PE signature: ' + exePath);
  const machine = file.readUInt16LE(pe + 4);
  if (machine !== 0x8664) throw new Error('executable is not x64: ' + exePath);
  const timestamp = file.readUInt32LE(pe + 8);
  const opt = pe + 24;
  if (file.readUInt16LE(opt) !== 0x20b) throw new Error('executable is not PE32+: ' + exePath);
  const imageSize = file.readUInt32LE(opt + 56);
  return {
    imageSize,
    timestamp,
    fileSize: file.length,
    sha256: crypto.createHash('sha256').update(file).digest()
  };
}

const MAGIC = Buffer.from('SPNDMAP\0', 'ascii');
const HEADER_SIZE = 512;
const RECORD_SIZE = 48;
const FLAG_MODULE_IDENTITY = 0x1;
const FLAG_GENERIC_METADATA = 0x2;
const FLAG_SORTED_RECORDS = 0x4;
const FLAG_HAS_COMPOSITE_KEY = 0x8;

function alignUp(value, alignment) {
  return (value + alignment - 1) & ~(alignment - 1);
}

function buildStringTable(strings) {
  const offsets = new Uint32Array(strings.length + 1);
  let total = 0;
  for (let i = 0; i < strings.length; ++i) {
    offsets[i] = total;
    total += Buffer.byteLength(strings[i], 'utf8') + 1;
  }
  offsets[strings.length] = total;
  const data = Buffer.alloc(total);
  for (let i = 0; i < strings.length; ++i) {
    const off = offsets[i];
    data.write(strings[i], off, 'utf8');
    data[off + Buffer.byteLength(strings[i], 'utf8')] = 0;
  }
  return { offsets, data, byteLength: total };
}

function writeFixedString(buf, offset, size, text) {
  const bytes = Buffer.from(text, 'utf8');
  if (bytes.length + 1 > size) throw new Error('metadata string too long: ' + text);
  bytes.copy(buf, offset);
  buf[offset + bytes.length] = 0;
}

function main() {
  const opts = parseArgs(process.argv);
  const started = Date.now();
  const log = (...args) => { if (!opts.quiet) console.log(...args); };

  const targetsBuf = fs.readFileSync(opts.targets);
  const targets = JSON.parse(targetsBuf.toString('utf8'));
  if (!targets || typeof targets !== 'object') throw new Error('targets JSON root must be an object');
  if (!Array.isArray(targets.targets)) throw new Error('targets.targets must be an array');
  const gameId = String(targets.gameId || '');
  const gameVersion = String(targets.gameVersion || '');
  const moduleName = String(targets.module || '');
  if (!gameId || !gameVersion || !moduleName) throw new Error('targets JSON needs gameId, gameVersion, module');
  assertAscii(gameId, 'gameId'); assertAscii(gameVersion, 'gameVersion'); assertAscii(moduleName, 'module');

  const genericBuf = fs.readFileSync(opts.generic);
  const genericRows = parseTsv(genericBuf.toString('utf8'), opts.generic);
  const tsvByRva = new Map();
  let genericNoBodyCount = 0;
  for (let i = 0; i < genericRows.length; ++i) {
    const row = genericRows[i];
    if (!row.rva) { ++genericNoBodyCount; continue; }
    if (!/^0x[0-9A-Fa-f]+$/.test(row.rva)) throw new Error('invalid generic rva at row ' + (i + 2) + ': ' + row.rva);
    const rva = Number.parseInt(row.rva, 16);
    if (!Number.isSafeInteger(rva) || rva <= 0 || rva > 0xffffffff) throw new Error('generic rva out of range at row ' + (i + 2));
    let group = tsvByRva.get(rva);
    if (!group) { group = []; tsvByRva.set(rva, group); }
    group.push({ row, index: i });
  }

  const scriptBuf = fs.readFileSync(opts.script);
  const script = JSON.parse(scriptBuf.toString('utf8'));
  if (!script || !Array.isArray(script.ScriptMethod)) throw new Error('script.json missing ScriptMethod array');
  const rawMethods = script.ScriptMethod;
  log('inputs: script=' + rawMethods.length + ' methods, generic=' + genericRows.length + ' rows (' + genericNoBodyCount + ' without body), targets=' + targets.targets.length);

  const prefixSet = new Set();
  const suffixSet = new Set();
  const paramSet = new Set(['']);
  const typeSigSet = new Set();
  const methods = new Array(rawMethods.length);
  const scriptByRva = new Map();
  let minRva = 0xffffffff;
  let maxRva = 0;

  for (let i = 0; i < rawMethods.length; ++i) {
    const raw = rawMethods[i];
    if (!raw || typeof raw.Name !== 'string' || typeof raw.Signature !== 'string' || typeof raw.TypeSignature !== 'string') {
      throw new Error('invalid ScriptMethod entry at ' + i);
    }
    const name = raw.Name;
    const sep = name.indexOf('$$');
    if (sep <= 0 || sep !== name.lastIndexOf('$$')) throw new Error('method name must contain exactly one $$: ' + name);
    const prefix = name.slice(0, sep);
    const suffix = name.slice(sep + 2);
    assertAscii(prefix, 'type prefix'); assertAscii(suffix, 'method suffix', true);
    const addr = raw.Address;
    if (!Number.isInteger(addr) || addr <= 0 || addr > 0xffffffff) throw new Error('method RVA invalid for ' + name + ': ' + addr);
    const { params } = parseParamsFromSignature(raw.Signature, name);
    assertAscii(params, 'parameter list', true);
    const typeSig = raw.TypeSignature;
    assertAscii(typeSig, 'type signature');
    const [sigA, sigB] = fnvPairString(raw.Signature);
    prefixSet.add(prefix); suffixSet.add(suffix); paramSet.add(params); typeSigSet.add(typeSig);
    methods[i] = {
      prefix, suffix, params, typeSig, rva: addr, sigA, sigB,
      prefixId: 0, suffixId: 0, paramId: 0, typeSigId: 0,
      flags: 0, specIndex: 0, gmpIndex: 0, token: 0, normKey: null
    };
    if (tsvByRva.has(addr)) {
      let group = scriptByRva.get(addr);
      if (!group) { group = []; scriptByRva.set(addr, group); }
      group.push(i);
    }
    if (addr < minRva) minRva = addr;
    if (addr > maxRva) maxRva = addr;
  }
  if (scriptByRva.size !== tsvByRva.size) throw new Error('generic row RVA groups do not match script method groups');

  const byString = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
  const prefixStrings = [...prefixSet].sort(byString);
  const suffixStrings = [...suffixSet].sort(byString);
  const paramStrings = [...paramSet].sort(byString);
  const typeSigStrings = [...typeSigSet].sort(byString);
  const prefixId = new Map(prefixStrings.map((s, i) => [s, i]));
  const suffixId = new Map(suffixStrings.map((s, i) => [s, i]));
  const paramId = new Map(paramStrings.map((s, i) => [s, i]));
  const typeSigId = new Map(typeSigStrings.map((s, i) => [s, i]));
  for (const m of methods) {
    m.prefixId = prefixId.get(m.prefix);
    m.suffixId = suffixId.get(m.suffix);
    m.paramId = paramId.get(m.params);
    m.typeSigId = typeSigId.get(m.typeSig);
    m.prefix = null; m.suffix = null; m.params = null; m.typeSig = null;
  }
  log('string tables: prefixes=' + prefixStrings.length + ', methods=' + suffixStrings.length + ', params=' + paramStrings.length + ', typeSigs=' + typeSigStrings.length);

  let genericJoinedCount = 0;
  let joinMismatch = 0;
  for (const [rva, tsvGroup] of tsvByRva) {
    const scriptGroup = scriptByRva.get(rva);
    if (!scriptGroup || scriptGroup.length !== tsvGroup.length) {
      throw new Error('generic join count mismatch at RVA 0x' + rva.toString(16) + ': script=' + (scriptGroup ? scriptGroup.length : 0) + ' tsv=' + tsvGroup.length);
    }
    const scriptSorted = scriptGroup.map((mi) => {
      const m = methods[mi];
      m.normKey = normalizedScriptKey(rawMethods[mi].Name);
      return { key: m.normKey, index: mi };
    }).sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : a.index - b.index));
    const tsvSorted = tsvGroup.map((entry) => ({ key: normalizedTsvKey(entry.row), entry }))
      .sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : a.entry.index - b.entry.index));
    for (let j = 0; j < scriptSorted.length; ++j) {
      if (scriptSorted[j].key !== tsvSorted[j].key) {
        ++joinMismatch;
        if (joinMismatch <= 3) console.error('join mismatch at 0x' + rva.toString(16) + ': ' + scriptSorted[j].key + ' != ' + tsvSorted[j].key);
        continue;
      }
      const m = methods[scriptSorted[j].index];
      const row = tsvSorted[j].entry.row;
      const spec = Number.parseInt(row.specIndex, 10);
      const gmp = Number.parseInt(row.gmpIndex, 10);
      const token = Number.parseInt(row.token, 10);
      if (!Number.isSafeInteger(spec) || spec < 0 || spec > 0xffffffff) throw new Error('invalid specIndex for RVA 0x' + rva.toString(16));
      if (!Number.isSafeInteger(gmp) || gmp < 0 || gmp > 0xffffffff) throw new Error('invalid gmpIndex for RVA 0x' + rva.toString(16));
      if (!Number.isSafeInteger(token) || token < 0 || token > 0xffffffff) throw new Error('invalid token for RVA 0x' + rva.toString(16));
      m.flags |= FLAG_GENERIC_METADATA;
      m.specIndex = spec + 1;
      m.gmpIndex = gmp + 1;
      m.token = token + 1;
    }
    for (const mi of scriptGroup) methods[mi].normKey = null;
    ++genericJoinedCount;
  }
  if (joinMismatch !== 0) throw new Error('generic metadata join mismatches: ' + joinMismatch);
  let joinedRows = 0;
  for (const m of methods) if (m.flags & FLAG_GENERIC_METADATA) ++joinedRows;
  if (joinedRows !== genericRows.length - genericNoBodyCount) throw new Error('generic row join count mismatch: ' + joinedRows + ' vs ' + (genericRows.length - genericNoBodyCount));
  log('generic join: ' + joinedRows + ' instantiations attached, ' + genericNoBodyCount + ' bodyless');

  let imageSize = 0;
  let moduleTimestamp = 0;
  let moduleFileSize = 0;
  let moduleSha = Buffer.alloc(32);
  if (opts.exe) {
    const info = parseExeIdentity(opts.exe);
    imageSize = info.imageSize; moduleTimestamp = info.timestamp; moduleFileSize = info.fileSize; moduleSha = info.sha256;
    if (maxRva >= imageSize) throw new Error('method RVA 0x' + maxRva.toString(16) + ' exceeds image size 0x' + imageSize.toString(16));
  }

  methods.sort((a, b) => {
    if (a.prefixId !== b.prefixId) return a.prefixId - b.prefixId;
    if (a.suffixId !== b.suffixId) return a.suffixId - b.suffixId;
    if (a.paramId !== b.paramId) return a.paramId - b.paramId;
    if (a.rva !== b.rva) return a.rva - b.rva;
    if (a.typeSigId !== b.typeSigId) return a.typeSigId - b.typeSigId;
    if (a.sigA !== b.sigA) return a.sigA - b.sigA;
    return a.sigB - b.sigB;
  });
  log('sorted records in ' + (Date.now() - started) + ' ms');

  const prefixTable = buildStringTable(prefixStrings);
  const suffixTable = buildStringTable(suffixStrings);
  const paramTable = buildStringTable(paramStrings);
  const typeSigTable = buildStringTable(typeSigStrings);
  let cursor = HEADER_SIZE;
  const loc = {};
  const place = (name, alignment, bytes) => {
    cursor = alignUp(cursor, alignment);
    loc[name + '_offset'] = cursor;
    cursor += bytes;
    loc[name + '_size'] = bytes;
  };
  place('prefix_offsets', 4, prefixTable.offsets.byteLength);
  place('prefix_data', 8, prefixTable.data.length);
  place('suffix_offsets', 4, suffixTable.offsets.byteLength);
  place('suffix_data', 8, suffixTable.data.length);
  place('param_offsets', 4, paramTable.offsets.byteLength);
  place('param_data', 8, paramTable.data.length);
  place('typesig_offsets', 4, typeSigTable.offsets.byteLength);
  place('typesig_data', 8, typeSigTable.data.length);
  place('records', 8, methods.length * RECORD_SIZE);
  const totalSize = cursor;
  if (totalSize > 0xffffffff) throw new Error('map exceeds 4 GiB');

  const out = Buffer.alloc(totalSize);
  MAGIC.copy(out, 0);
  out.writeUInt32LE(1, 0x08);
  out.writeUInt32LE(HEADER_SIZE, 0x0c);
  out.writeUInt32LE(totalSize, 0x10);
  let flags = FLAG_SORTED_RECORDS | FLAG_HAS_COMPOSITE_KEY;
  if (opts.exe) flags |= FLAG_MODULE_IDENTITY;
  if (joinedRows > 0) flags |= FLAG_GENERIC_METADATA;
  out.writeUInt32LE(flags, 0x14);
  out.writeUInt32LE(methods.length, 0x18);
  out.writeUInt32LE(RECORD_SIZE, 0x1c);
  const writeTableHeader = (base, count, table, name) => {
    out.writeUInt32LE(count, base + 0);
    out.writeUInt32LE(loc[name + '_offsets_offset'], base + 4);
    out.writeUInt32LE(loc[name + '_data_offset'], base + 8);
    out.writeUInt32LE(table.data.length, base + 12);
  };
  writeTableHeader(0x20, prefixStrings.length, prefixTable, 'prefix');
  writeTableHeader(0x30, suffixStrings.length, suffixTable, 'suffix');
  writeTableHeader(0x40, paramStrings.length, paramTable, 'param');
  writeTableHeader(0x50, typeSigStrings.length, typeSigTable, 'typesig');
  out.writeUInt32LE(loc.records_offset, 0x60);
  out.writeUInt32LE(loc.records_size, 0x64);
  out.writeUInt32LE(rawMethods.length, 0x68);
  out.writeUInt32LE(genericRows.length, 0x6c);
  out.writeUInt32LE(joinedRows, 0x70);
  out.writeUInt32LE(genericNoBodyCount, 0x74);
  out.writeUInt32LE(targets.targets.length, 0x78);
  out.writeUInt32LE(imageSize, 0x7c);
  out.writeUInt32LE(moduleTimestamp, 0x80);
  out.writeUInt32LE(moduleFileSize, 0x84);
  out.writeUInt32LE(opts.exe ? 1 : 0, 0x88);
  moduleSha.copy(out, 0x98);
  sha256(scriptBuf).copy(out, 0xb8);
  sha256(genericBuf).copy(out, 0xd8);
  sha256(targetsBuf).copy(out, 0xf8);
  writeFixedString(out, 0x118, 32, gameId);
  writeFixedString(out, 0x138, 32, gameVersion);
  writeFixedString(out, 0x158, 64, moduleName);
  writeFixedString(out, 0x198, 32, 'spindle-map/1');

  const copySection = (name, buffer) => {
    if (buffer.length !== loc[name + '_size']) throw new Error('section size mismatch ' + name);
    buffer.copy(out, loc[name + '_offset']);
  };
  copySection('prefix_offsets', Buffer.from(prefixTable.offsets.buffer, prefixTable.offsets.byteOffset, prefixTable.offsets.byteLength));
  copySection('prefix_data', prefixTable.data);
  copySection('suffix_offsets', Buffer.from(suffixTable.offsets.buffer, suffixTable.offsets.byteOffset, suffixTable.offsets.byteLength));
  copySection('suffix_data', suffixTable.data);
  copySection('param_offsets', Buffer.from(paramTable.offsets.buffer, paramTable.offsets.byteOffset, paramTable.offsets.byteLength));
  copySection('param_data', paramTable.data);
  copySection('typesig_offsets', Buffer.from(typeSigTable.offsets.buffer, typeSigTable.offsets.byteOffset, typeSigTable.offsets.byteLength));
  copySection('typesig_data', typeSigTable.data);

  let ro = loc.records_offset;
  for (const m of methods) {
    out.writeUInt32LE(m.prefixId, ro + 0);
    out.writeUInt32LE(m.suffixId, ro + 4);
    out.writeUInt32LE(m.paramId, ro + 8);
    out.writeUInt32LE(m.rva, ro + 12);
    out.writeUInt32LE(m.typeSigId, ro + 16);
    out.writeUInt32LE(m.flags, ro + 20);
    out.writeUInt32LE(m.specIndex, ro + 24);
    out.writeUInt32LE(m.gmpIndex, ro + 28);
    out.writeUInt32LE(m.token, ro + 32);
    out.writeUInt32LE(0, ro + 36);
    out.writeUInt32LE(m.sigA, ro + 40);
    out.writeUInt32LE(m.sigB, ro + 44);
    ro += RECORD_SIZE;
  }
  const [bodyA, bodyB] = hashBytes(out.subarray(HEADER_SIZE, totalSize));
  out.writeUInt32LE(bodyA, 0x90);
  out.writeUInt32LE(bodyB, 0x94);

  fs.mkdirSync(path.dirname(path.resolve(opts.out)), { recursive: true });
  fs.writeFileSync(opts.out, out);
  const digest = crypto.createHash('sha256').update(out).digest('hex');
  fs.writeFileSync(path.resolve(opts.out) + '.sha256', digest + '  ' + path.basename(opts.out) + '\n', 'utf8');

  console.log('wrote ' + path.resolve(opts.out) + ' (' + totalSize + ' bytes, ' + methods.length + ' records)');
  console.log('sha256 ' + digest);
  console.log('stats: prefixes=' + prefixStrings.length + ' methods=' + suffixStrings.length + ' params=' + paramStrings.length +
              ' genericJoined=' + joinedRows + ' genericNoBody=' + genericNoBodyCount + ' coreTargets=' + targets.targets.length +
              ' rvaRange=0x' + minRva.toString(16) + '..0x' + maxRva.toString(16) + ' elapsedMs=' + (Date.now() - started));
}

try {
  main();
} catch (err) {
  console.error('generate-spindle-map: ' + (err && err.stack ? err.stack : err));
  process.exit(1);
}
