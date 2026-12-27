#!/usr/bin/env node
// Verify schemaVersion 2 signature mappings against a PE image.
// Usage:
//   node tools/verify-core-signatures.mjs
//   node tools/verify-core-signatures.mjs --exe <path> --mapping <path>
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, '..');
const defaultExe = 'D:\\Program Files\\miHoYo Launcher\\games\\Genshin Impact Game\\YuanShen.exe';
const defaultMapping = path.join(repoRoot, 'mappings', 'genshin', '7.3.0', 'core.json');

function usage() {
  console.log('Usage: node tools/verify-core-signatures.mjs [--exe <exe>] [--mapping <core.json>]');
}

let exePath = defaultExe;
let mappingPath = defaultMapping;
for (let i = 2; i < process.argv.length; ++i) {
  const arg = process.argv[i];
  if (arg === '--exe' && i + 1 < process.argv.length) {
    exePath = process.argv[++i];
  } else if (arg === '--mapping' && i + 1 < process.argv.length) {
    mappingPath = process.argv[++i];
  } else if (arg === '--help' || arg === '-h') {
    usage();
    process.exit(0);
  } else {
    console.error('Unknown argument: ' + arg);
    usage();
    process.exit(2);
  }
}

function parsePattern(text) {
  if (typeof text !== 'string' || text.trim() === '') throw new Error('empty scan pattern');
  const tokens = text.trim().split(/\s+/);
  const bytes = Buffer.alloc(tokens.length);
  const mask = Buffer.alloc(tokens.length);
  tokens.forEach((token, i) => {
    if (token === '?' || token === '??') {
      bytes[i] = 0;
      mask[i] = 0;
      return;
    }
    if (!/^[0-9A-Fa-f]{2}$/.test(token)) {
      throw new Error('invalid pattern token: ' + token);
    }
    bytes[i] = parseInt(token, 16);
    mask[i] = 1;
  });
  let fixed = 0;
  let bestStart = 0;
  let bestLength = 0;
  for (let i = 0; i < tokens.length;) {
    if (mask[i] === 0) {
      ++i;
      continue;
    }
    const start = i;
    while (i < tokens.length && mask[i] !== 0) ++i;
    fixed += i - start;
    if (i - start > bestLength) {
      bestLength = i - start;
      bestStart = start;
    }
  }
  if (fixed < 4) throw new Error('pattern needs at least 4 fixed bytes');
  if (bestLength < 2) throw new Error('pattern needs a fixed anchor of at least 2 consecutive bytes');
  const anchor = Buffer.from(bytes.subarray(bestStart, bestStart + bestLength));
  return { bytes, mask, size: tokens.length, anchor, anchorOffset: bestStart };
}

function loadPeSections(filePath) {
  const file = fs.readFileSync(filePath);
  if (file.length < 0x40) throw new Error('file is too small to be a PE image');
  if (file[0] !== 0x4d || file[1] !== 0x5a) throw new Error('missing MZ signature');
  const peOffset = file.readUInt32LE(0x3c);
  if (peOffset + 24 > file.length) throw new Error('invalid e_lfanew');
  if (file.toString('ascii', peOffset, peOffset + 4) !== 'PE\0\0') throw new Error('missing PE signature');
  const sectionCount = file.readUInt16LE(peOffset + 6);
  const optionalSize = file.readUInt16LE(peOffset + 20);
  const optional = peOffset + 24;
  if (file.readUInt16LE(optional) !== 0x20b) throw new Error('expected PE32+ image');
  const imageBase = file.readBigUInt64LE(optional + 24);
  const sizeOfImage = file.readUInt32LE(optional + 56);
  const sectionTable = optional + optionalSize;
  const sections = [];
  for (let i = 0; i < sectionCount; ++i) {
    const offset = sectionTable + i * 40;
    if (offset + 40 > file.length) throw new Error('section table exceeds file');
    const name = file.toString('ascii', offset, offset + 8).replace(/\0+$/, '');
    const virtualSize = file.readUInt32LE(offset + 8);
    const virtualAddress = file.readUInt32LE(offset + 12);
    const rawSize = file.readUInt32LE(offset + 16);
    const rawPointer = file.readUInt32LE(offset + 20);
    const characteristics = file.readUInt32LE(offset + 36);
    if ((characteristics & 0x20000000) === 0) continue;
    const size = virtualSize !== 0 ? virtualSize : rawSize;
    if (size === 0) continue;
    let data;
    if (rawSize >= size) {
      if (rawPointer + size > file.length) throw new Error('section raw data exceeds file');
      data = file.subarray(rawPointer, rawPointer + size);
    } else {
      if (rawPointer + rawSize > file.length) throw new Error('section raw data exceeds file');
      data = Buffer.alloc(size);
      file.copy(data, 0, rawPointer, rawPointer + rawSize);
    }
    sections.push({ name, virtualAddress, virtualSize: size, data });
  }
  if (sections.length === 0) throw new Error('no executable sections found');
  return { imageBase, sizeOfImage, sections };
}

function rvaByte(image, rva) {
  for (const section of image.sections) {
    const offset = rva - section.virtualAddress;
    if (offset >= 0 && offset < section.data.length) return section.data[offset];
  }
  return null;
}

function findMatches(pattern, sections) {
  const hits = [];
  for (const section of sections) {
    if (pattern.size > section.data.length) continue;
    const limit = section.data.length - pattern.size;
    let searchFrom = pattern.anchorOffset;
    const maxAnchorPos = limit + pattern.anchorOffset;
    while (searchFrom <= maxAnchorPos) {
      const anchorPos = section.data.indexOf(pattern.anchor, searchFrom);
      if (anchorPos < 0 || anchorPos > maxAnchorPos) break;
      const startPos = anchorPos - pattern.anchorOffset;
      if (startPos >= 0 && startPos <= limit) {
        let matched = true;
        for (let i = 0; i < pattern.size; ++i) {
          if (pattern.mask[i] !== 0 && section.data[startPos + i] !== pattern.bytes[i]) {
            matched = false;
            break;
          }
        }
        if (matched) {
          hits.push({
            address: section.virtualAddress + startPos,
            section,
            startPos,
          });
          if (hits.length >= 2) return hits;
        }
      }
      searchFrom = anchorPos + 1;
    }
  }
  return hits;
}

function hex(value) {
  return '0x' + value.toString(16).toUpperCase();
}

function main() {
  const mapping = JSON.parse(fs.readFileSync(mappingPath, 'utf8'));
  if (mapping.schemaVersion !== 2) {
    throw new Error('mapping schemaVersion must be 2, got ' + mapping.schemaVersion);
  }
  if (!Array.isArray(mapping.targets) || mapping.targets.length === 0) {
    throw new Error('mapping.targets must be a non-empty array');
  }
  const image = loadPeSections(exePath);
  console.log('image: ' + exePath);
  console.log('mapping: ' + mappingPath + ' (' + mapping.targets.length + ' targets)');
  console.log('executable sections: ' + image.sections.map((s) => s.name + '@' + hex(s.virtualAddress) + '+' + hex(s.virtualSize)).join(', '));
  let prologues = 0;
  for (const target of mapping.targets) {
    if (Object.prototype.hasOwnProperty.call(target, 'rva')) {
      throw new Error('target ' + target.id + ' contains a hardcoded rva');
    }
    if (!target.scan || typeof target.scan !== 'object') {
      throw new Error('target ' + target.id + ' is missing scan');
    }
    const pattern = parsePattern(target.scan.pattern);
    const hits = findMatches(pattern, image.sections);
    if (hits.length === 0) throw new Error('target ' + target.id + ': signature matched 0 locations');
    if (hits.length > 1) {
      throw new Error('target ' + target.id + ': signature is ambiguous (matched ' + hex(hits[0].address) + ' and ' + hex(hits[1].address) + ')');
    }
    const hit = hits[0];
    const resolve = target.scan.resolve || 'direct';
    let targetRva;
    if (resolve === 'direct') {
      targetRva = hit.address + (target.scan.addend || 0);
    } else if (resolve === 'rip') {
      const dispOffset = target.scan.dispOffset;
      const instrSize = target.scan.instrSize;
      if (!Number.isInteger(dispOffset) || !Number.isInteger(instrSize) ||
          dispOffset < 0 || instrSize <= 0 || dispOffset + 4 > instrSize || instrSize > pattern.size) {
        throw new Error('target ' + target.id + ': invalid RIP resolver fields');
      }
      const displacement = hit.section.data.readInt32LE(hit.startPos + dispOffset);
      targetRva = hit.address + instrSize + displacement + (target.scan.addend || 0);
    } else {
      throw new Error('target ' + target.id + ': unsupported resolve mode ' + resolve);
    }
    if (targetRva < 0 || targetRva >= image.sizeOfImage) {
      throw new Error('target ' + target.id + ': resolved RVA ' + hex(targetRva) + ' is outside the image');
    }
    let verified = '';
    if (typeof target.prologue === 'string' && target.prologue.trim() !== '') {
      const expected = target.prologue.trim().split(/\s+/).map((x) => parseInt(x, 16));
      for (let i = 0; i < expected.length; ++i) {
        const actual = rvaByte(image, targetRva + i);
        if (actual === null || actual !== expected[i]) {
          throw new Error('target ' + target.id + ': prologue mismatch at RVA ' + hex(targetRva + i));
        }
      }
      verified = ', prologue verified';
      ++prologues;
    }
    console.log('[ok] ' + target.id + ' -> rva=' + hex(targetRva) + ' mode=' + resolve + verified);
  }
  console.log('SIGNATURE VERIFY PASS: ' + mapping.targets.length + ' targets unique, ' + prologues + ' prologues verified');
}

try {
  main();
} catch (error) {
  console.error('SIGNATURE VERIFY FAIL: ' + (error && error.message ? error.message : String(error)));
  process.exit(1);
}
