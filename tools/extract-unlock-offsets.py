#!/usr/bin/env python3
"""Recover unlock field offsets from a Genshin executable using mapping anchors.

This is an offline maintainer tool, not a runtime feature.  It resolves the
schemaVersion 2 targets in mappings/genshin/<version>/core.json against a PE
image, decodes fields embedded in wildcarded anchor instructions, and extracts
additional structural offsets from disassembled anchor functions.

Requirements for binary extraction:
    pip install pefile capstone

Usage:
    python tools/extract-unlock-offsets.py --check
    python tools/extract-unlock-offsets.py --json out/unlock-offsets.json
    python tools/extract-unlock-offsets.py --validate-spec
    python tools/extract-unlock-offsets.py --exe <YuanShen.exe> --mapping <core.json>

--validate-spec runs without pefile/capstone and without the game binary.
--check exits non-zero when a required anchor/static rule no longer matches its
7.3.0 baseline; optional/partial rules and known needs-anchor entries are still
printed and summarized.
"""
from __future__ import annotations

import argparse
import json
import re
import struct
import sys
from collections import defaultdict
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_EXE = Path(r"D:\Program Files\miHoYo Launcher\games\Genshin Impact Game\YuanShen.exe")
DEFAULT_MAPPING = REPO_ROOT / "mappings" / "genshin" / "7.3.0" / "core.json"
DEFAULT_SPEC = Path(__file__).resolve().parent / "unlock-offset-rules.json"
DEFAULT_DUMP = REPO_ROOT / "research" / "genshin-7.3.0" / "analysis" / "rebuild_v5" / "dump" / "dump.cs"

ENCODINGS = {"u8": 1, "u32": 4}
ARG_ROOTS = {"arg:rcx", "arg:rdx", "arg:r8", "arg:r9"}

# 32/16/8-bit names -> canonical 64-bit GPR names.  This keeps base tracking
# correct when an instruction clobbers a sub-register.
_ALIASES = {
    "eax": "rax", "ax": "rax", "al": "rax", "ah": "rax",
    "ebx": "rbx", "bx": "rbx", "bl": "rbx", "bh": "rbx",
    "ecx": "rcx", "cx": "rcx", "cl": "rcx", "ch": "rcx",
    "edx": "rdx", "dx": "rdx", "dl": "rdx", "dh": "rdx",
    "esi": "rsi", "si": "rsi", "sil": "rsi",
    "edi": "rdi", "di": "rdi", "dil": "rdi",
    "ebp": "rbp", "bp": "rbp", "bpl": "rbp",
    "esp": "rsp", "sp": "rsp", "spl": "rsp",
}
for _n in range(8, 16):
    for _suffix in ("d", "w", "b"):
        _ALIASES[f"r{_n}{_suffix}"] = f"r{_n}"

GPR64 = {
    "rax", "rbx", "rcx", "rdx", "rsi", "rdi", "rbp", "rsp",
    "r8", "r9", "r10", "r11", "r12", "r13", "r14", "r15",
}
CALLER_SAVED = {"rax", "rcx", "rdx", "r8", "r9", "r10", "r11"}


class ToolError(RuntimeError):
    pass


def as_int(value, where: str) -> int:
    if isinstance(value, bool) or value is None:
        raise ToolError(f"{where}: expected integer, got {value!r}")
    if isinstance(value, int):
        return value
    if isinstance(value, str):
        try:
            return int(value, 0)
        except ValueError as exc:
            raise ToolError(f"{where}: invalid integer {value!r}") from exc
    raise ToolError(f"{where}: expected integer, got {type(value).__name__}")


def opt_int(mapping: dict, key: str, where: str):
    if key not in mapping or mapping[key] is None:
        return None
    return as_int(mapping[key], f"{where}.{key}")


def canonical_reg(name: str) -> str:
    low = name.lower()
    return _ALIASES.get(low, low)


def hexv(value: int) -> str:
    return f"0x{value:X}"


def parse_pattern(text: str) -> dict:
    if not isinstance(text, str) or not text.strip():
        raise ToolError("empty scan pattern")
    tokens = text.strip().split()
    data = bytearray(len(tokens))
    mask = bytearray(len(tokens))
    for i, token in enumerate(tokens):
        if token in ("?", "??"):
            continue
        if len(token) != 2:
            raise ToolError(f"invalid pattern token: {token}")
        try:
            data[i] = int(token, 16)
        except ValueError as exc:
            raise ToolError(f"invalid pattern token: {token}") from exc
        mask[i] = 1
    fixed = sum(mask)
    best_start = best_len = 0
    i = 0
    while i < len(tokens):
        if not mask[i]:
            i += 1
            continue
        start = i
        while i < len(tokens) and mask[i]:
            i += 1
        if i - start > best_len:
            best_len = i - start
            best_start = start
    if fixed < 4:
        raise ToolError("pattern needs at least 4 fixed bytes")
    if best_len < 2:
        raise ToolError("pattern needs a fixed anchor of at least 2 consecutive bytes")
    return {
        "size": len(tokens),
        "data": bytes(data),
        "mask": bytes(mask),
        "anchor": bytes(data[best_start:best_start + best_len]),
        "anchorOffset": best_start,
    }


class PEImage:
    def __init__(self, path: Path):
        try:
            import pefile
        except ImportError as exc:
            raise ToolError("pefile is required for binary extraction: pip install pefile capstone") from exc
        self.path = path
        if not path.is_file():
            raise ToolError(f"executable not found: {path}")
        self.pe = pefile.PE(str(path), fast_load=True)
        self.image_base = int(self.pe.OPTIONAL_HEADER.ImageBase)
        self.size_of_image = int(self.pe.OPTIONAL_HEADER.SizeOfImage)
        self.exec_sections = []
        self.all_sections = []
        for section in self.pe.sections:
            name = section.Name.rstrip(b"\0").decode("ascii", errors="replace")
            rva = int(section.VirtualAddress)
            raw_size = int(section.SizeOfRawData)
            virtual_size = int(section.Misc_VirtualSize)
            size = virtual_size if virtual_size else raw_size
            raw = section.get_data()
            if len(raw) >= size:
                data = raw[:size]
            else:
                data = raw + b"\0" * (size - len(raw))
            entry = {"name": name, "rva": rva, "size": size, "data": data}
            self.all_sections.append(entry)
            if section.Characteristics & 0x20000000:
                self.exec_sections.append(entry)

    def read_rva(self, rva: int, size: int) -> bytes | None:
        if rva < 0 or size < 0:
            return None
        for section in self.all_sections:
            off = rva - section["rva"]
            if 0 <= off and off + size <= len(section["data"]):
                return section["data"][off:off + size]
        return None

    def u8(self, rva: int) -> int | None:
        data = self.read_rva(rva, 1)
        return data[0] if data else None

    def u32(self, rva: int) -> int | None:
        data = self.read_rva(rva, 4)
        return struct.unpack("<I", data)[0] if data else None

    def i32(self, rva: int) -> int | None:
        data = self.read_rva(rva, 4)
        return struct.unpack("<i", data)[0] if data else None

    def find_matches(self, pattern: dict, limit: int = 2) -> list[int]:
        hits = []
        anchor = pattern["anchor"]
        anchor_offset = pattern["anchorOffset"]
        size = pattern["size"]
        data_bytes = pattern["data"]
        mask = pattern["mask"]
        for section in self.exec_sections:
            section_data = section["data"]
            if size > len(section_data):
                continue
            max_start = len(section_data) - size
            search_from = 0
            while True:
                pos = section_data.find(anchor, search_from)
                if pos < 0:
                    break
                start = pos - anchor_offset
                if 0 <= start <= max_start:
                    matched = True
                    for i in range(size):
                        if mask[i] and section_data[start + i] != data_bytes[i]:
                            matched = False
                            break
                    if matched:
                        hits.append(section["rva"] + start)
                        if len(hits) >= limit:
                            return hits
                search_from = pos + 1
        return hits

    def read_function(self, rva: int, max_bytes: int) -> bytes:
        data = self.read_rva(rva, max_bytes)
        if data is None:
            # Near the end of a section: read what is available.
            chunks = []
            for section in self.all_sections:
                off = rva - section["rva"]
                if 0 <= off < len(section["data"]):
                    chunks.append(section["data"][off:off + max_bytes])
                    break
            data = b"".join(chunks)
        return data


def load_mapping(path: Path) -> dict:
    try:
        mapping = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise ToolError(f"failed to read mapping {path}: {exc}") from exc
    if mapping.get("schemaVersion") != 2:
        raise ToolError(f"mapping schemaVersion must be 2, got {mapping.get('schemaVersion')!r}")
    targets = mapping.get("targets")
    if not isinstance(targets, list) or not targets:
        raise ToolError("mapping.targets must be a non-empty array")
    seen = set()
    for target in targets:
        tid = target.get("id")
        if not isinstance(tid, str) or not tid:
            raise ToolError("mapping target without id")
        if tid in seen:
            raise ToolError(f"duplicate mapping target id: {tid}")
        seen.add(tid)
        if "rva" in target:
            raise ToolError(f"target {tid} contains a hardcoded rva")
        scan = target.get("scan")
        if not isinstance(scan, dict) or not isinstance(scan.get("pattern"), str):
            raise ToolError(f"target {tid} is missing scan.pattern")
    return mapping


def resolve_targets(image: PEImage, mapping: dict) -> tuple[dict, int]:
    targets = {}
    prologues = 0
    for target in mapping["targets"]:
        tid = target["id"]
        scan = target["scan"]
        pattern = parse_pattern(scan["pattern"])
        hits = image.find_matches(pattern, limit=2)
        if len(hits) == 0:
            raise ToolError(f"target {tid}: signature matched 0 locations")
        if len(hits) > 1:
            raise ToolError(f"target {tid}: signature is ambiguous ({hexv(hits[0])}, {hexv(hits[1])})")
        hit_rva = hits[0]
        mode = scan.get("resolve", "direct")
        addend = as_int(scan.get("addend", 0), f"{tid}.scan.addend")
        if mode == "direct":
            target_rva = hit_rva + addend
        elif mode == "rip":
            disp_offset = as_int(scan.get("dispOffset"), f"{tid}.scan.dispOffset")
            instr_size = as_int(scan.get("instrSize"), f"{tid}.scan.instrSize")
            pattern_size = pattern["size"]
            if (disp_offset < 0 or instr_size <= 0 or disp_offset + 4 > instr_size or instr_size > pattern_size):
                raise ToolError(f"target {tid}: invalid RIP resolver fields")
            disp = image.i32(hit_rva + disp_offset)
            if disp is None:
                raise ToolError(f"target {tid}: RIP displacement outside image")
            target_rva = hit_rva + instr_size + disp + addend
        else:
            raise ToolError(f"target {tid}: unsupported resolve mode {mode!r}")
        if target_rva < 0 or target_rva >= image.size_of_image:
            raise ToolError(f"target {tid}: resolved RVA {hexv(target_rva)} is outside the image")
        prologue_text = target.get("prologue", "")
        if isinstance(prologue_text, str) and prologue_text.strip():
            expected = prologue_text.strip().split()
            for i, token in enumerate(expected):
                actual = image.u8(target_rva + i)
                want = int(token, 16)
                if actual is None or actual != want:
                    raise ToolError(
                        f"target {tid}: prologue mismatch at RVA {hexv(target_rva + i)} "
                        f"(expected {want:02X}, got {actual if actual is None else f'{actual:02X}'})"
                    )
            prologues += 1
        targets[tid] = {
            "rva": target_rva,
            "hitRva": hit_rva,
            "prologue": bool(isinstance(prologue_text, str) and prologue_text.strip()),
        }
    return targets, prologues


class DumpLayout:
    """Compute field offsets from the field order in a rebuild_v5 dump.cs.

    The v5 dump lists IL2CPP fields in metadata order and marks offsets as
    0xFFFFFFFF.  For auto-layout classes/structs the native layout follows the
    dumped field order with natural alignment; classes carry the 16-byte
    Il2CppObject header.  Only the layout subset needed by unlock rules is
    modelled: primitive/enum/struct/class/pointer, arrays, Nullable<T>, and
    class inheritance.
    """

    PRIM = {
        "bool": (1, 1), "byte": (1, 1), "sbyte": (1, 1), "char": (2, 2),
        "short": (2, 2), "ushort": (2, 2), "int": (4, 4), "uint": (4, 4),
        "float": (4, 4), "long": (8, 8), "ulong": (8, 8), "double": (8, 8),
        "decimal": (16, 8), "IntPtr": (8, 8), "UIntPtr": (8, 8),
    }
    MODS = {
        "public", "private", "protected", "internal", "static", "sealed",
        "abstract", "readonly", "new", "unsafe", "volatile", "partial",
        "const", "fixed",
    }
    TYPE_RE = re.compile(
        r"^(?P<indent>[ \t]*)(?P<mods>(?:(?:public|private|protected|internal|static|sealed|abstract|readonly|unsafe|partial)\s+)*)"
        r"(?P<kind>class|struct|enum|interface)\s+(?P<name>[^\s:]+)"
        r"(?:\s*:\s*(?P<bases>[^{]+?))?\s*//\s*TypeDefIndex:\s*(?P<idx>\d+)\s*$"
    )
    NS_RE = re.compile(r"^// Namespace:\s*(.*)$")

    def __init__(self, path: Path):
        self.path = path
        self.types: dict[str, dict] = {}
        self.aliases: dict[str, list[str]] = defaultdict(list)
        self._size_cache: dict[str, tuple[int, int]] = {}
        self._field_cache: dict[str, list[tuple]] = {}
        self._parse()

    @staticmethod
    def _align_up(value: int, align: int) -> int:
        return (value + align - 1) // align * align if align > 1 else value

    def _parse(self) -> None:
        ns = ""
        current = None
        in_fields = False
        with self.path.open("r", encoding="utf-8", errors="replace") as handle:
            for raw in handle:
                line = raw.rstrip("\r\n")
                m = self.NS_RE.match(line)
                if m:
                    ns = m.group(1).strip()
                    continue
                if current is None:
                    m = self.TYPE_RE.match(line)
                    if m:
                        name = m.group("name")
                        kind = m.group("kind")
                        full = name if "." in name or not ns else f"{ns}.{name}"
                        bases = [b.strip() for b in (m.group("bases") or "").split(",") if b.strip()]
                        current = {
                            "name": name, "full": full, "namespace": ns,
                            "kind": kind, "bases": bases, "fields": [],
                            "index": int(m.group("idx")),
                        }
                        self.types[full] = current
                        self.aliases[name.split(".")[-1]].append(full)
                    continue
                stripped = line.strip()
                if stripped in ("}", "{}"):
                    self.types[current["full"]] = current
                    current = None
                    in_fields = False
                    continue
                if stripped == "// Fields":
                    in_fields = True
                    continue
                if not stripped or stripped.startswith("//"):
                    in_fields = False
                    continue
                if not in_fields:
                    continue
                decl = re.sub(r"\s*//.*$", "", stripped).strip()
                if not decl.endswith(";"):
                    continue
                decl = decl[:-1].strip()
                if "=" in decl:
                    continue
                toks = decl.split()
                mods = set()
                while toks and toks[0] in self.MODS:
                    mods.add(toks.pop(0))
                if not toks or "static" in mods or "const" in mods:
                    continue
                name = toks[-1]
                typ = " ".join(toks[:-1]).strip()
                if typ and not typ.endswith("<"):
                    current["fields"].append((typ, name))

    def _resolve(self, type_name: str, context_ns: str = "") -> str | None:
        t = type_name.strip()
        if not t or ("[" in t and t.endswith("]")) or "<" in t:
            return None
        if t in self.types:
            return t
        if "." in t:
            cand = f"{context_ns}.{t}" if context_ns else ""
            if cand and cand in self.types:
                return cand
            matches = [name for name in self.types if name == t or name.endswith("." + t)]
            if len(matches) == 1:
                return matches[0]
            if matches:
                unity = [name for name in matches if name.startswith("UnityEngine.")]
                if len(unity) == 1:
                    return unity[0]
            return None
        parts = context_ns.split(".") if context_ns else []
        for i in range(len(parts), -1, -1):
            cand = ".".join(parts[:i] + [t]) if i else t
            if cand in self.types:
                return cand
        candidates = self.aliases.get(t, [])
        if len(candidates) == 1:
            return candidates[0]
        if candidates:
            unity = [name for name in candidates if name.startswith("UnityEngine.")]
            if len(unity) == 1:
                return unity[0]
            sizes = set()
            first = None
            for name in candidates:
                try:
                    size = self._size_and_align(name, "", set())[0]
                except ToolError:
                    continue
                sizes.add(size)
                first = first or name
            if first is not None and len(sizes) == 1:
                return first
        return None

    def _size_and_align(self, type_str: str, context_ns: str, stack: set) -> tuple[int, int]:
        t = type_str.strip()
        if t.endswith("]") and "[" in t:
            return 8, 8
        if t in self.PRIM:
            return self.PRIM[t]
        if t in ("string", "object"):
            return 8, 8
        if t.startswith("Nullable<") and t.endswith(">"):
            inner = t[len("Nullable<"):-1]
            size, align = self._size_and_align(inner, context_ns, stack)
            align = max(align, 1)
            return self._align_up(size + 1, align), align
        if "<" in t:
            base = t.split("<", 1)[0].strip()
            full = self._resolve(base, context_ns)
            if full and self.types[full]["kind"] == "struct":
                raise ToolError(f"unsupported inline generic struct {t!r}")
            return 8, 8
        full = self._resolve(t, context_ns)
        if full is None:
            raise ToolError(f"dump.cs: unknown type {t!r} in namespace {context_ns!r}")
        record = self.types[full]
        if record["kind"] in ("class", "interface"):
            return 8, 8
        return self._size_of_record(full, stack)

    def _size_of_record(self, full: str, stack: set) -> tuple[int, int]:
        if full in self._size_cache:
            return self._size_cache[full]
        if full in stack:
            raise ToolError(f"dump.cs: recursive layout for {full}")
        record = self.types[full]
        if record["kind"] == "enum":
            size, align = 4, 4
            for typ, name in record["fields"]:
                if name == "value__":
                    try:
                        size, align = self._size_and_align(typ, record["namespace"], stack | {full})
                    except ToolError:
                        pass
            self._size_cache[full] = (size, align)
            return size, align
        fields = self._field_layout(full, stack | {full})
        data_size = max([off + size for _, off, size, _, _ in fields] + [0])
        if record["kind"] == "class":
            result = (self._align_up(data_size, 8) + 0x10, 8)
        else:
            align = max([al for _, _, _, al, _ in fields] + [1])
            result = (self._align_up(data_size, align), align)
        self._size_cache[full] = result
        return result

    def _field_layout(self, full: str, stack: set) -> list[tuple]:
        if full in self._field_cache:
            return self._field_cache[full]
        record = self.types[full]
        out: list[tuple] = []
        if record["kind"] == "class" and record["bases"]:
            base_full = self._resolve(record["bases"][0], record["namespace"])
            if base_full:
                base_record = self.types[base_full]
                if base_record["kind"] == "class":
                    out.extend(self._field_layout(base_full, stack))
        cursor = max([off + size for _, off, size, _, _ in out] + [0])
        for typ, name in record["fields"]:
            size, align = self._size_and_align(typ, record["namespace"], stack)
            cursor = self._align_up(cursor, align)
            out.append((name, cursor, size, align, typ))
            cursor += size
        self._field_cache[full] = out
        return out

    def field_offset(self, type_name: str, field_path: str) -> tuple[int, list[dict]]:
        full = self._resolve(type_name, "")
        if full is None:
            raise ToolError(f"dump.cs: unknown type {type_name!r}")
        record = self.types[full]
        total = 0x10 if record["kind"] == "class" else 0
        cur = record
        evidence = []
        parts = field_path.split(".")
        for idx, part in enumerate(parts):
            matches = [f for f in self._field_layout(cur["full"], {cur["full"]}) if f[0] == part]
            if len(matches) != 1:
                raise ToolError(f"dump.cs: field {part!r} not found exactly once in {cur['full']}")
            name, off, size, _, typ = matches[0]
            total += off
            evidence.append({
                "type": cur["full"], "field": name, "fieldType": typ,
                "relativeOffset": hexv(off), "size": size,
            })
            if idx + 1 < len(parts):
                next_full = self._resolve(typ, cur["namespace"])
                if next_full is None:
                    raise ToolError(f"dump.cs: cannot resolve nested field type {typ!r}")
                cur = self.types[next_full]
                if cur["kind"] == "class":
                    total += 0x10
        return total, evidence


class Disassembler:
    def __init__(self):
        try:
            from capstone import Cs, CS_ARCH_X86, CS_MODE_64
            from capstone import x86 as cs_x86
        except ImportError as exc:
            raise ToolError("capstone is required for binary extraction: pip install pefile capstone") from exc
        self.cs_x86 = cs_x86
        self.md = Cs(CS_ARCH_X86, CS_MODE_64)
        self.md.detail = True
        self._reg_name_cache = {}

    def reg_name(self, insn, reg_id) -> str:
        return (insn.reg_name(reg_id) or "").lower()

    def analyze(self, image: PEImage, entry_rva: int, max_bytes: int = 0x2000) -> dict:
        """Linear sweep with simple register-origin tracking.

        Returned accesses include both accesses relative to entry ABI root
        registers (arg:rcx, arg:rdx, arg:r8, arg:r9 and one-level pointer
        derivations such as *[arg:rcx+0x18]) and raw-register accesses for
        instructions whose base origin is unknown (for example a RIP-relative
        singleton loaded into RCX).  Stack-relative accesses are excluded from
        the candidate access list.
        """
        code = image.read_function(entry_rva, max_bytes)
        state = {reg: (f"arg:{reg}", 0) for reg in ("rcx", "rdx", "r8", "r9")}
        state["rsp"] = ("rsp", 0)
        accesses = []
        instructions = []
        stop_rva = entry_rva + len(code)
        for insn in self.md.disasm(code, entry_rva):
            mnemonic = insn.mnemonic.lower()
            mem_ops = []
            for op in insn.operands:
                if op.type == self.cs_x86.X86_OP_MEM:
                    mem_ops.append(op)
            imm = None
            for op in insn.operands:
                if op.type == self.cs_x86.X86_OP_IMM:
                    imm = int(op.imm)
                    break
            inst_record = {
                "rva": int(insn.address),
                "offset": int(insn.address) - entry_rva,
                "mnemonic": mnemonic,
                "text": f"{insn.mnemonic} {insn.op_str}".strip(),
                "size": int(insn.size),
                "imm": imm,
            }
            instructions.append(inst_record)
            if mnemonic != "lea":
                for op in mem_ops:
                    base_raw = self.reg_name(insn, op.mem.base) if op.mem.base else ""
                    base = canonical_reg(base_raw) if base_raw else ""
                    if base == "rip":
                        resolved = int(insn.address) + int(insn.size) + int(op.mem.disp)
                        accesses.append({
                            "kind": "rip",
                            "resolved": resolved,
                            "offset": int(insn.address) - entry_rva,
                            "rva": int(insn.address),
                            "mnemonic": mnemonic,
                            "text": inst_record["text"],
                            "size": int(op.size),
                            "imm": imm,
                        })
                        continue
                    root = None
                    base_offset = 0
                    if base in state:
                        root, base_offset = state[base]
                    if root == "rsp":
                        continue
                    read_bit, write_bit = self._access_bits(insn, op, mnemonic)
                    if root is not None:
                        value = base_offset + int(op.mem.disp)
                        mode = "root"
                    else:
                        value = int(op.mem.disp)
                        mode = "raw"
                    accesses.append({
                        "kind": mode,
                        "value": value,
                        "rawDisp": int(op.mem.disp),
                        "root": root,
                        "rawBase": base_raw,
                        "size": int(op.size),
                        "read": read_bit,
                        "write": write_bit,
                        "offset": int(insn.address) - entry_rva,
                        "rva": int(insn.address),
                        "mnemonic": mnemonic,
                        "text": inst_record["text"],
                        "imm": imm,
                    })
            if mnemonic.startswith("ret"):
                break
            if mnemonic == "jmp":
                # Stop at indirect tail jumps and at direct jumps outside the
                # bounded analysis window; conditional jumps keep the linear
                # sweep on the fall-through path.
                if not insn.operands or insn.operands[0].type != self.cs_x86.X86_OP_IMM:
                    break
                jump_target = int(insn.operands[0].imm)
                if not (entry_rva <= jump_target < stop_rva):
                    break
            self._update_state(insn, mnemonic, state)
            if len(instructions) > 6000:
                break
        return {
            "entry": entry_rva,
            "end": instructions[-1]["rva"] + instructions[-1]["size"] if instructions else entry_rva,
            "instructions": instructions,
            "accesses": accesses,
            "next": stop_rva,
        }

    def _access_bits(self, insn, op, mnemonic: str) -> tuple[bool, bool]:
        access = getattr(op, "access", 0) or 0
        if access:
            return bool(access & 1), bool(access & 2)
        # Conservative fallback for capstone builds without operand access info.
        if mnemonic in ("cmp", "test", "push"):
            return True, False
        operands = insn.operands
        idx = next((i for i, item in enumerate(operands) if item is op), -1)
        if mnemonic.startswith("mov") or mnemonic in ("stosd", "stosq", "stosb", "stosw"):
            return True, idx == 0
        return True, True

    def _update_state(self, insn, mnemonic: str, state: dict) -> None:
        x86 = self.cs_x86
        ops = insn.operands
        if mnemonic in ("mov", "movzx", "movsx", "movsxd", "movss", "movsd", "movaps", "movups", "movapd", "movdqa", "movdqu", "movd", "movq"):
            if len(ops) >= 2 and ops[0].type == x86.X86_OP_REG:
                dst_raw = self.reg_name(insn, ops[0].reg)
                dst = canonical_reg(dst_raw)
                if dst not in GPR64:
                    return
                src = ops[1]
                is_full_mov = mnemonic in ("mov", "movaps", "movups", "movapd", "movdqa", "movdqu")
                if src.type == x86.X86_OP_REG and is_full_mov and dst_raw in GPR64:
                    src_raw = self.reg_name(insn, src.reg)
                    src_can = canonical_reg(src_raw)
                    if src_raw in GPR64 and src_can in state:
                        state[dst] = state[src_can]
                    else:
                        state.pop(dst, None)
                elif src.type == x86.X86_OP_MEM and is_full_mov and dst_raw in GPR64:
                    base_raw = self.reg_name(insn, src.mem.base) if src.mem.base else ""
                    base = canonical_reg(base_raw)
                    root = state.get(base, (None, 0))[0] if base else None
                    if root and root != "rsp" and not src.mem.index and int(src.size) == 8:
                        eff = state[base][1] + int(src.mem.disp)
                        state[dst] = (f"*[{root}+{eff:#x}]", 0)
                    else:
                        state.pop(dst, None)
                else:
                    state.pop(dst, None)
            return
        if mnemonic == "lea":
            if len(ops) >= 2 and ops[0].type == x86.X86_OP_REG and ops[1].type == x86.X86_OP_MEM:
                dst_raw = self.reg_name(insn, ops[0].reg)
                dst = canonical_reg(dst_raw)
                if dst not in GPR64:
                    return
                mem = ops[1].mem
                base_raw = self.reg_name(insn, mem.base) if mem.base else ""
                base = canonical_reg(base_raw) if base_raw else ""
                if base in state and not mem.index:
                    root, off = state[base]
                    state[dst] = (root, off + int(mem.disp))
                else:
                    state.pop(dst, None)
            return
        if mnemonic == "call":
            for reg in CALLER_SAVED:
                state.pop(reg, None)
            return
        if mnemonic in ("cmp", "test", "push", "nop", "nopw", "nopl", "prefetcht0", "lfence", "mfence", "sfence", "cdqe", "cdq", "cqo"):
            return
        if mnemonic in ("add", "sub") and len(ops) >= 2 and ops[0].type == x86.X86_OP_REG and ops[1].type == x86.X86_OP_IMM:
            dst_raw = self.reg_name(insn, ops[0].reg)
            dst = canonical_reg(dst_raw)
            if dst in state:
                root, off = state[dst]
                delta = int(ops[1].imm) if mnemonic == "add" else -int(ops[1].imm)
                state[dst] = (root, off + delta)
            return
        if mnemonic == "xor" and len(ops) >= 2 and ops[0].type == x86.X86_OP_REG and ops[1].type == x86.X86_OP_REG:
            dst_raw = self.reg_name(insn, ops[0].reg)
            dst = canonical_reg(dst_raw)
            src = canonical_reg(self.reg_name(insn, ops[1].reg))
            if dst == src:
                state.pop(dst, None)
                return
        if mnemonic in ("pop",):
            if ops and ops[0].type == x86.X86_OP_REG:
                dst = canonical_reg(self.reg_name(insn, ops[0].reg))
                if dst in GPR64:
                    state.pop(dst, None)
            return
        if mnemonic.startswith("j") or mnemonic.startswith("set") or mnemonic in ("cmovz", "cmovnz", "cmove", "cmovne"):
            return
        # Unknown instruction: clear any explicit GPR destination so a tracked
        # base cannot survive a clobber.
        if ops and ops[0].type == x86.X86_OP_REG:
            dst = canonical_reg(self.reg_name(insn, ops[0].reg))
            if dst in GPR64:
                state.pop(dst, None)


def make_predicate(rule: dict, where: str):
    base = rule.get("base")
    raw_base = rule.get("rawBase")
    size = opt_int(rule, "size", where)
    sizes = None
    if "sizes" in rule:
        sizes = [as_int(x, f"{where}.sizes") for x in rule["sizes"]]
    min_v = opt_int(rule, "min", where)
    max_v = opt_int(rule, "max", where)
    align = opt_int(rule, "align", where)
    mnemonic = rule.get("mnemonic")
    if isinstance(mnemonic, str):
        mnemonics = {mnemonic.lower()}
    elif isinstance(mnemonic, list):
        mnemonics = {str(x).lower() for x in mnemonic}
    else:
        mnemonics = None
    immediate = opt_int(rule, "immediate", where)
    access = rule.get("access")
    if access not in (None, "read", "write", "any"):
        raise ToolError(f"{where}.access must be read, write or any")

    def matches(acc: dict) -> bool:
        if acc.get("kind") == "rip":
            return False
        if base is not None:
            if acc.get("kind") != "root" or acc.get("root") != base:
                return False
        if raw_base is not None:
            if acc.get("rawBase") != str(raw_base).lower():
                return False
        if size is not None and acc.get("size") != size:
            return False
        if sizes is not None and acc.get("size") not in sizes:
            return False
        value = acc.get("value")
        if min_v is not None and value < min_v:
            return False
        if max_v is not None and value > max_v:
            return False
        if align and (value % align != 0):
            return False
        if mnemonics is not None and acc.get("mnemonic") not in mnemonics:
            return False
        if immediate is not None and acc.get("imm") != immediate:
            return False
        if access == "read" and not acc.get("read"):
            return False
        if access == "write" and not acc.get("write"):
            return False
        return True

    return matches


def evidence_of(acc: dict) -> dict:
    return {
        "value": acc.get("value"),
        "address": hexv(acc["rva"]),
        "offset": hexv(acc["offset"]),
        "size": acc["size"],
        "mnemonic": acc["mnemonic"],
        "text": acc["text"],
        "base": acc.get("root") or acc.get("rawBase"),
        "rawBase": acc.get("rawBase"),
        "read": acc.get("read", False),
        "write": acc.get("write", False),
    }


def collect_candidates(rule: dict, analysis: dict, where: str) -> list[dict]:
    matches = make_predicate(rule, where)
    by_value = {}
    for acc in analysis["accesses"]:
        if not matches(acc):
            continue
        value = int(acc["value"])
        by_value.setdefault(value, []).append(acc)
    out = []
    for value in sorted(by_value):
        evidence = sorted(by_value[value], key=lambda a: a["rva"])
        out.append({
            "value": value,
            "count": len(evidence),
            "evidence": [evidence_of(a) for a in evidence],
        })
    return out


class Extractor:
    def __init__(self, image: PEImage, mapping: dict, spec: dict, dump_layout: DumpLayout | None = None):
        self.image = image
        self.mapping = mapping
        self.spec = spec
        self.dump_layout = dump_layout
        self.targets, self.prologue_count = resolve_targets(image, mapping)
        self.target_ids = {t["id"] for t in mapping["targets"]}
        self.da = Disassembler()
        self._analysis_cache = {}

    def analysis(self, target_id: str, max_bytes: int = 0x2000) -> dict:
        key = (target_id, max_bytes)
        if key not in self._analysis_cache:
            if target_id not in self.targets:
                raise ToolError(f"rule references unknown mapping target: {target_id}")
            self._analysis_cache[key] = self.da.analyze(
                self.image, self.targets[target_id]["rva"], max_bytes
            )
        return self._analysis_cache[key]

    def anchor_value(self, anchor: str, offset: int, encoding: str) -> tuple[int, dict | None]:
        if anchor not in self.targets:
            raise ToolError(f"anchor rule references unknown mapping target: {anchor}")
        size = ENCODINGS.get(encoding)
        if size is None:
            raise ToolError(f"unsupported encoding {encoding!r}")
        rva = self.targets[anchor]["rva"] + offset
        data = self.image.read_rva(rva, size)
        if data is None:
            return 0, None
        if encoding == "u8":
            value = data[0]
        else:
            value = struct.unpack("<I", data)[0]
        return value, {
            "anchor": anchor,
            "anchorRva": hexv(self.targets[anchor]["rva"]),
            "readRva": hexv(rva),
            "offset": hexv(offset),
            "encoding": encoding,
            "size": size,
        }

    def evaluate_anchor_rules(self) -> tuple[list[dict], dict]:
        results = []
        values = {}
        for idx, rule in enumerate(self.spec.get("anchorRules", [])):
            where = f"anchorRules[{idx}]"
            field = rule["field"]
            anchor = rule["anchor"]
            offset = as_int(rule["offset"], f"{where}.offset")
            encoding = rule["encoding"]
            baseline = as_int(rule["baseline"], f"{where}.baseline") if "baseline" in rule else None
            required = bool(rule.get("required", True))
            value, info = self.anchor_value(anchor, offset, encoding)
            errors = []
            if info is None:
                errors.append(f"cannot read {hexv(offset)} at {anchor}")
            else:
                self._check_range(rule, value, where, errors)
            values[field] = value
            status = "invalid" if errors else ("verified" if baseline is None or value == baseline else "changed")
            results.append({
                "field": field,
                "kind": "anchor",
                "anchor": anchor,
                "offset": hexv(offset),
                "encoding": encoding,
                "value": value,
                "baseline": baseline,
                "required": required,
                "status": status,
                "errors": errors,
                "evidence": info,
                "note": rule.get("note", ""),
            })
        return results, values

    def _check_range(self, rule: dict, value: int, where: str, errors: list) -> None:
        min_v = opt_int(rule, "min", where)
        max_v = opt_int(rule, "max", where)
        align = opt_int(rule, "align", where)
        if rule.get("nonzero") and value == 0:
            errors.append("value is zero")
        if min_v is not None and value < min_v:
            errors.append(f"value {hexv(value)} below minimum {hexv(min_v)}")
        if max_v is not None and value > max_v:
            errors.append(f"value {hexv(value)} above maximum {hexv(max_v)}")
        if align and value % align:
            errors.append(f"value {hexv(value)} is not aligned to {align}")

    def evaluate_anchor_checks(self, anchor_values: dict) -> list[dict]:
        out = []
        for idx, check in enumerate(self.spec.get("anchorChecks", [])):
            where = f"anchorChecks[{idx}]"
            kind = check.get("kind", "readEqualsField")
            if kind == "readEqualsField":
                anchor = check["anchor"]
                offset = as_int(check["offset"], f"{where}.offset")
                encoding = check["encoding"]
                delta = as_int(check.get("delta", 0), f"{where}.delta")
                actual, info = self.anchor_value(anchor, offset, encoding)
                field = check["field"]
                expected = anchor_values.get(field)
                ok = expected is not None and actual == ((expected + delta) & 0xFFFFFFFF)
                status = "verified" if ok else "invalid"
                errors = [] if ok else [
                    f"read {hexv(actual)} != {field} ({hexv(expected) if expected is not None else 'missing'}) + {hexv(delta)}"
                ]
                out.append({
                    "kind": kind,
                    "field": field,
                    "anchor": anchor,
                    "offset": hexv(offset),
                    "value": actual,
                    "expected": None if expected is None else expected + delta,
                    "status": status,
                    "errors": errors,
                    "evidence": info,
                })
            elif kind == "fieldsDiffer":
                left = anchor_values.get(check["left"])
                right = anchor_values.get(check["right"])
                ok = left is not None and right is not None and left != right
                out.append({
                    "kind": kind,
                    "left": check["left"],
                    "right": check["right"],
                    "leftValue": left,
                    "rightValue": right,
                    "status": "verified" if ok else "invalid",
                    "errors": [] if ok else [f"{check['left']} and {check['right']} must differ"],
                })
            else:
                raise ToolError(f"{where}: unsupported anchor check kind {kind!r}")
        return out

    def evaluate_link_checks(self) -> list[dict]:
        out = []
        for idx, check in enumerate(self.spec.get("linkChecks", [])):
            where = f"linkChecks[{idx}]"
            anchor = check["anchor"]
            target = check["target"]
            if anchor not in self.targets:
                raise ToolError(f"{where}: unknown anchor {anchor}")
            if target not in self.targets:
                raise ToolError(f"{where}: unknown target {target}")
            instr_off = as_int(check.get("instructionOffset", 0), f"{where}.instructionOffset")
            rel_off = as_int(check.get("relOffset", 1), f"{where}.relOffset")
            instr_size = as_int(check.get("instrSize", 5), f"{where}.instrSize")
            addend = as_int(check.get("addend", 0), f"{where}.addend")
            base_rva = self.targets[anchor]["rva"] + instr_off
            rel = self.image.i32(base_rva + rel_off)
            expected = self.targets[target]["rva"]
            actual = None if rel is None else base_rva + instr_size + rel + addend
            ok = actual == expected
            out.append({
                "anchor": anchor,
                "target": target,
                "instructionOffset": hexv(instr_off),
                "relOffset": hexv(rel_off),
                "instrSize": instr_size,
                "actual": None if actual is None else hexv(actual),
                "expected": hexv(expected),
                "status": "verified" if ok else "invalid",
                "errors": [] if ok else [f"resolved {actual if actual is None else hexv(actual)} != {hexv(expected)}"],
            })
        return out

    def evaluate_byte_checks(self) -> list[dict]:
        out = []
        for idx, check in enumerate(self.spec.get("byteChecks", [])):
            where = f"byteChecks[{idx}]"
            anchor = check["anchor"]
            if anchor not in self.targets:
                raise ToolError(f"{where}: unknown anchor {anchor}")
            offset = as_int(check["offset"], f"{where}.offset")
            expected = bytes.fromhex(check["bytes"])
            rva = self.targets[anchor]["rva"] + offset
            actual = self.image.read_rva(rva, len(expected))
            ok = actual == expected
            out.append({
                "anchor": anchor,
                "offset": hexv(offset),
                "actual": actual.hex(" ").upper() if actual is not None else None,
                "expected": expected.hex(" ").upper(),
                "status": "verified" if ok else "invalid",
                "errors": [] if ok else [f"bytes at {anchor}+{hexv(offset)} differ from expected"],
            })
        return out

    def evaluate_binary_rules(self) -> list[dict]:
        out = []
        for idx, rule in enumerate(self.spec.get("binaryRules", [])):
            where = f"binaryRules[{idx}]"
            kind = rule.get("kind", "displacement")
            if kind == "displacement":
                out.append(self._eval_displacement(rule, where))
            elif kind == "candidate_set":
                out.append(self._eval_candidate_set(rule, where))
            elif kind == "max_access_extent":
                out.append(self._eval_max_extent(rule, where))
            elif kind == "call_return_bias":
                out.append(self._eval_call_return_bias(rule, where))
            elif kind == "shared_rip":
                out.append(self._eval_shared_rip(rule, where))
            else:
                raise ToolError(f"{where}: unsupported binary rule kind {kind!r}")
        return out

    def _rule_base(self, rule: dict, where: str) -> dict:
        return {
            "field": rule.get("field"),
            "fields": rule.get("fields"),
            "kind": rule.get("kind", "displacement"),
            "function": rule.get("function"),
            "baseline": rule.get("baseline"),
            "required": bool(rule.get("required", True)),
            "note": rule.get("note", ""),
        }

    def _baseline_value(self, rule: dict, where: str):
        if "baseline" not in rule:
            return None
        baseline = rule["baseline"]
        if isinstance(baseline, list):
            return [as_int(x, f"{where}.baseline[]") for x in baseline]
        return as_int(baseline, f"{where}.baseline")

    def _eval_displacement(self, rule: dict, where: str) -> dict:
        target = rule["function"]
        max_bytes = as_int(rule.get("maxBytes", 0x2000), f"{where}.maxBytes")
        analysis = self.analysis(target, max_bytes)
        candidates = collect_candidates(rule, analysis, where)
        baseline = self._baseline_value(rule, where)
        pick = rule.get("pick", "unique")
        result = self._rule_base(rule, where)
        result.update({
            "target": target,
            "candidates": candidates,
            "baseline": baseline,
            "pick": pick,
            "errors": [],
        })
        values = [c["value"] for c in candidates]
        errors = result["errors"]
        if not values:
            result["value"] = None
            result["status"] = "no_evidence"
            errors.append("no matching access found")
            return result
        if pick == "unique":
            if len(values) != 1:
                result["value"] = None
                result["status"] = "ambiguous"
                errors.append(f"expected one unique candidate, found {len(values)}")
                return result
            result["value"] = values[0]
            result["status"] = "verified" if baseline is None or values[0] == baseline else "changed"
            if baseline is not None and values[0] != baseline:
                errors.append(f"selected {hexv(values[0])} != baseline {hexv(baseline)}")
            return result
        if pick == "baseline":
            if baseline is None:
                raise ToolError(f"{where}: pick=baseline requires baseline")
            if isinstance(baseline, list):
                raise ToolError(f"{where}: pick=baseline expects a scalar field baseline")
            if baseline in values:
                result["value"] = baseline
                result["status"] = "prior_guided"
                result["alternatives"] = [hexv(v) for v in values if v != baseline]
                return result
            result["value"] = None
            result["status"] = "prior_not_found"
            errors.append(f"baseline {hexv(baseline)} not among candidates {', '.join(hexv(v) for v in values)}")
            return result
        raise ToolError(f"{where}: unsupported pick mode {pick!r}")

    def _eval_candidate_set(self, rule: dict, where: str) -> dict:
        target = rule["function"]
        max_bytes = as_int(rule.get("maxBytes", 0x2000), f"{where}.maxBytes")
        analysis = self.analysis(target, max_bytes)
        candidates = collect_candidates(rule, analysis, where)
        values = [c["value"] for c in candidates]
        baseline = self._baseline_value(rule, where)
        baseline_set = set(baseline or [])
        value_set = set(values)
        result = self._rule_base(rule, where)
        result.update({
            "target": target,
            "candidates": candidates,
            "values": values,
            "baseline": baseline,
            "errors": [],
        })
        if not values:
            result["status"] = "no_evidence"
            result["errors"].append("no matching access found")
            return result
        if baseline is None:
            result["status"] = "extracted"
            return result
        result["matchedBaseline"] = sorted(value_set & baseline_set)
        result["missingBaseline"] = sorted(baseline_set - value_set)
        result["extraCandidates"] = sorted(value_set - baseline_set)
        if value_set == baseline_set:
            result["status"] = "verified"
        else:
            result["status"] = "partial"
            if result["missingBaseline"]:
                result["errors"].append("missing baseline values: " + ", ".join(hexv(v) for v in result["missingBaseline"]))
            if result["extraCandidates"]:
                result["errors"].append("extra candidates: " + ", ".join(hexv(v) for v in result["extraCandidates"]))
        return result

    def _eval_max_extent(self, rule: dict, where: str) -> dict:
        target = rule["function"]
        max_bytes = as_int(rule.get("maxBytes", 0x2000), f"{where}.maxBytes")
        analysis = self.analysis(target, max_bytes)
        matches = make_predicate(rule, where)
        accesses = [a for a in analysis["accesses"] if a.get("kind") != "rip" and matches(a)]
        baseline = self._baseline_value(rule, where)
        result = self._rule_base(rule, where)
        result.update({"target": target, "baseline": baseline, "candidates": [], "errors": []})
        if not accesses:
            result["value"] = None
            result["status"] = "no_evidence"
            result["errors"].append("no matching access found")
            return result
        last = max(accesses, key=lambda a: (a["value"] + a["size"], a["rva"]))
        extent = last["value"] + last["size"]
        result["value"] = extent
        result["extentEvidence"] = {
            "lastOffset": hexv(last["value"]),
            "lastSize": last["size"],
            "address": hexv(last["rva"]),
            "text": last["text"],
            "accessCount": len(accesses),
            "minOffset": hexv(min(a["value"] for a in accesses)),
        }
        result["candidates"] = [{"value": extent, "count": 1, "evidence": [evidence_of(last)]}]
        if baseline is None:
            result["status"] = "extracted"
        elif extent == baseline:
            result["status"] = "verified"
        else:
            result["status"] = "changed"
            result["errors"].append(f"extent {hexv(extent)} != baseline {hexv(baseline)}")
        return result

    def _eval_call_return_bias(self, rule: dict, where: str) -> dict:
        target = rule["function"]
        called = rule["target"]
        max_bytes = as_int(rule.get("maxBytes", 0x2000), f"{where}.maxBytes")
        analysis = self.analysis(target, max_bytes)
        if called not in self.targets:
            raise ToolError(f"{where}: unknown called target {called}")
        wanted = self.targets[called]["rva"]
        matches = []
        for insn in analysis["instructions"]:
            if insn["mnemonic"] != "call" or insn["imm"] is None:
                continue
            if int(insn["imm"]) == wanted:
                matches.append(insn)
        baseline = self._baseline_value(rule, where)
        result = self._rule_base(rule, where)
        result.update({"target": target, "calledTarget": called, "baseline": baseline, "errors": [], "candidates": []})
        if not matches:
            result["value"] = None
            result["status"] = "no_evidence"
            result["errors"].append(f"call to {called} not found in {target}")
            return result
        call_candidates = []
        for match in matches:
            bias = (match["rva"] + match["size"]) - self.targets[target]["rva"]
            call_candidates.append((bias, match))
        result["candidates"] = [
            {
                "value": bias,
                "count": 1,
                "evidence": [{
                    "value": bias,
                    "address": hexv(match["rva"]),
                    "offset": hexv(match["offset"]),
                    "size": match["size"],
                    "text": match["text"],
                }],
            }
            for bias, match in call_candidates
        ]
        selected = None
        if baseline is not None:
            selected = next((pair for pair in call_candidates if pair[0] == baseline), None)
        if selected is None and len(call_candidates) == 1:
            selected = call_candidates[0]
        if selected is None:
            selected = call_candidates[0]
        bias, insn = selected
        result["value"] = bias
        result["evidence"] = {
            "callAddress": hexv(insn["rva"]),
            "callOffset": hexv(insn["offset"]),
            "callSize": insn["size"],
            "returnBias": hexv(bias),
            "text": insn["text"],
            "matchCount": len(matches),
        }
        result["alternatives"] = [hexv(v) for v, _ in call_candidates if v != bias]
        if len(call_candidates) > 1 and baseline is not None and bias == baseline:
            # The mapped site has both the type-3 and type-6 call sites; the
            # baseline selects the type-3 call at +5.  Alternatives stay in
            # the report so a shifted layout is still visible.
            result["status"] = "verified"
        elif baseline is None:
            result["status"] = "extracted" if len(call_candidates) == 1 else "ambiguous"
            if len(call_candidates) > 1:
                result["errors"].append(f"multiple calls to {called}: {len(matches)}")
        elif bias == baseline:
            result["status"] = "verified"
        else:
            result["status"] = "changed"
            result["errors"].append(f"bias {hexv(bias)} != baseline {hexv(baseline)} (candidates: {', '.join(hexv(v) for v, _ in call_candidates)})")
        return result

    def _eval_shared_rip(self, rule: dict, where: str) -> dict:
        specs = rule["fields"]
        if len(specs) != 2:
            raise ToolError(f"{where}: shared_rip expects exactly two fields")
        baseline = self._baseline_value(rule, where)
        max_bytes = as_int(rule.get("maxBytes", 0x2000), f"{where}.maxBytes")
        per_function = []
        for item in specs:
            func = item["function"]
            analysis = self.analysis(func, max_bytes)
            by_target = {}
            for acc in analysis["accesses"]:
                if acc.get("kind") != "rip":
                    continue
                resolved = int(acc["resolved"])
                prev = by_target.get(resolved)
                if prev is None or acc["offset"] < prev["offset"]:
                    by_target[resolved] = acc
            per_function.append((item, func, by_target))
        left_item, left_func, left_map = per_function[0]
        right_item, right_func, right_map = per_function[1]
        common = sorted(set(left_map) & set(right_map))
        pairs = []
        for resolved in common:
            a = left_map[resolved]
            b = right_map[resolved]
            pairs.append({
                "resolved": resolved,
                "offsets": [int(a["offset"]), int(b["offset"])],
                "evidence": [
                    {"function": left_func, "offset": hexv(a["offset"]), "rva": hexv(a["rva"]),
                     "text": a["text"], "resolved": hexv(resolved)},
                    {"function": right_func, "offset": hexv(b["offset"]), "rva": hexv(b["rva"]),
                     "text": b["text"], "resolved": hexv(resolved)},
                ],
            })
        result = {
            "kind": "shared_rip",
            "fields": [left_item["field"], right_item["field"]],
            "functions": [left_func, right_func],
            "baseline": baseline,
            "required": bool(rule.get("required", True)),
            "note": rule.get("note", ""),
            "pairs": pairs,
            "errors": [],
            "candidates": [],
        }
        if not pairs:
            result["status"] = "no_evidence"
            result["values"] = None
            result["errors"].append("no shared RIP-relative global found between functions")
            return result
        selected = None
        if len(pairs) == 1:
            selected = pairs[0]
        elif baseline is not None:
            for pair in pairs:
                if pair["offsets"] == baseline:
                    selected = pair
                    break
        if selected is None:
            result["status"] = "ambiguous"
            result["values"] = None
            result["errors"].append(f"multiple shared RIP-relative globals: {len(pairs)}; use baseline to disambiguate")
            return result
        result["values"] = selected["offsets"]
        result["resolved"] = hexv(selected["resolved"])
        result["evidence"] = selected["evidence"]
        result["candidates"] = [{"value": selected["offsets"], "count": len(pairs), "evidence": selected["evidence"]}]
        if len(pairs) == 1 and baseline is None:
            result["status"] = "extracted"
        elif baseline is not None and selected["offsets"] == baseline:
            result["status"] = "verified" if len(pairs) == 1 else "prior_guided"
        else:
            result["status"] = "changed"
            result["errors"].append(f"offsets {selected['offsets']} != baseline {baseline}")
        return result

    def evaluate_unresolved(self) -> list[dict]:
        out = []
        for idx, entry in enumerate(self.spec.get("needsAnchor", [])):
            where = f"needsAnchor[{idx}]"
            out.append({
                "field": entry["field"],
                "baseline": as_int(entry["baseline"], f"{where}.baseline") if "baseline" in entry else None,
                "reason": entry.get("reason", ""),
                "status": "needs_anchor",
            })
        return out

    def evaluate_layout_rules(self) -> list[dict]:
        out = []
        for idx, rule in enumerate(self.spec.get("layoutRules", [])):
            where = f"layoutRules[{idx}]"
            kind = rule.get("kind", "field")
            field = rule["field"]
            type_name = rule["type"]
            required = bool(rule.get("required", True))
            baseline = rule.get("baseline")
            item = {
                "field": field,
                "kind": "layout",
                "layoutKind": kind,
                "type": type_name,
                "required": required,
                "status": "skipped_no_dump",
                "errors": [],
                "note": rule.get("note", ""),
                "source": "dump.cs",
            }
            if self.dump_layout is None:
                item["value"] = None
                item["values"] = None
                item["baseline"] = baseline
                out.append(item)
                continue
            try:
                if kind == "fields":
                    paths = rule["fields"]
                    values = []
                    evidence = []
                    for path in paths:
                        value, ev = self.dump_layout.field_offset(type_name, path)
                        values.append(value)
                        evidence.append({"fieldPath": path, "offset": hexv(value), "evidence": ev})
                    expected = [as_int(v, f"{where}.baseline[]") for v in baseline]
                    item["values"] = values
                    item["value"] = None
                    item["baseline"] = expected
                    item["evidence"] = evidence
                    ok = values == expected
                    item["status"] = "verified" if ok else "changed"
                    if not ok:
                        item["errors"].append(
                            "layout offsets " + str([hexv(v) for v in values]) +
                            " != baseline " + str([hexv(v) for v in expected])
                        )
                else:
                    path = rule["fieldPath"]
                    value, ev = self.dump_layout.field_offset(type_name, path)
                    expected = as_int(baseline, f"{where}.baseline")
                    item["value"] = value
                    item["values"] = None
                    item["baseline"] = expected
                    item["fieldPath"] = path
                    item["evidence"] = ev
                    ok = value == expected
                    item["status"] = "verified" if ok else "changed"
                    if not ok:
                        item["errors"].append(f"layout offset {hexv(value)} != baseline {hexv(expected)}")
            except (ToolError, KeyError, ValueError) as exc:
                item["value"] = None
                item["values"] = None
                item["status"] = "invalid"
                item["errors"].append(str(exc))
            out.append(item)
        return out

    def evaluate_constants(self) -> list[dict]:
        out = []
        for idx, entry in enumerate(self.spec.get("constants", [])):
            where = f"constants[{idx}]"
            out.append({
                "field": entry["field"],
                "value": as_int(entry["value"], f"{where}.value"),
                "reason": entry.get("reason", ""),
                "status": "constant",
            })
        return out


def validate_spec_structure(spec: dict, mapping: dict) -> None:
    if spec.get("schemaVersion") != 1:
        raise ToolError(f"spec.schemaVersion must be 1, got {spec.get('schemaVersion')!r}")
    targets = {t["id"]: t for t in mapping["targets"]}
    if not targets:
        raise ToolError("mapping has no targets")
    anchor_fields = set()
    for idx, rule in enumerate(spec.get("anchorRules", [])):
        where = f"anchorRules[{idx}]"
        for key in ("field", "anchor", "offset", "encoding", "baseline"):
            if key not in rule:
                raise ToolError(f"{where}: missing {key}")
        if rule["field"] in anchor_fields:
            raise ToolError(f"{where}: duplicate anchor field {rule['field']}")
        anchor_fields.add(rule["field"])
        if rule["anchor"] not in targets:
            raise ToolError(f"{where}: unknown anchor target {rule['anchor']}")
        if rule["encoding"] not in ENCODINGS:
            raise ToolError(f"{where}: unsupported encoding {rule['encoding']!r}")
        as_int(rule["baseline"], f"{where}.baseline")
        for key in ("offset", "min", "max", "align"):
            opt_int(rule, key, where)
        pattern = targets[rule["anchor"]]["scan"]["pattern"]
        tokens = pattern.split()
        offset = as_int(rule["offset"], f"{where}.offset")
        size = ENCODINGS[rule["encoding"]]
        if offset + size <= len(tokens):
            fixed = [tokens[offset + i] for i in range(size) if tokens[offset + i] not in ("?", "??")]
            if fixed:
                raise ToolError(
                    f"{where}: field bytes {hexv(offset)}..{hexv(offset + size - 1)} in {rule['anchor']} "
                    "are still fixed in scan.pattern; wildcard them so runtime decoding can follow layout changes"
                )
    for idx, check in enumerate(spec.get("anchorChecks", [])):
        where = f"anchorChecks[{idx}]"
        kind = check.get("kind", "readEqualsField")
        if kind == "readEqualsField":
            if check.get("anchor") not in targets:
                raise ToolError(f"{where}: unknown anchor {check.get('anchor')}")
            if check.get("encoding") not in ENCODINGS:
                raise ToolError(f"{where}: invalid encoding")
            if check.get("field") not in anchor_fields:
                raise ToolError(f"{where}: unknown field {check.get('field')}")
        elif kind == "fieldsDiffer":
            for key in ("left", "right"):
                if check.get(key) not in anchor_fields:
                    raise ToolError(f"{where}: unknown field {check.get(key)}")
        else:
            raise ToolError(f"{where}: unsupported check kind {kind!r}")
    for idx, check in enumerate(spec.get("linkChecks", [])):
        where = f"linkChecks[{idx}]"
        if check.get("anchor") not in targets:
            raise ToolError(f"{where}: unknown anchor {check.get('anchor')}")
        if check.get("target") not in targets:
            raise ToolError(f"{where}: unknown target {check.get('target')}")
        for key in ("instructionOffset", "relOffset", "instrSize", "addend"):
            opt_int(check, key, where)
    for idx, check in enumerate(spec.get("byteChecks", [])):
        where = f"byteChecks[{idx}]"
        if check.get("anchor") not in targets:
            raise ToolError(f"{where}: unknown anchor {check.get('anchor')}")
        as_int(check["offset"], f"{where}.offset")
        try:
            bytes.fromhex(check["bytes"])
        except (KeyError, ValueError) as exc:
            raise ToolError(f"{where}: invalid bytes") from exc
    for idx, rule in enumerate(spec.get("binaryRules", [])):
        where = f"binaryRules[{idx}]"
        kind = rule.get("kind", "displacement")
        if kind in ("displacement", "candidate_set", "max_access_extent"):
            if rule.get("field") is None:
                raise ToolError(f"{where}: missing field")
            if rule.get("function") not in targets:
                raise ToolError(f"{where}: unknown function target {rule.get('function')}")
            for key in ("size", "min", "max", "align", "immediate", "maxBytes"):
                opt_int(rule, key, where)
            if "sizes" in rule:
                for value in rule["sizes"]:
                    as_int(value, f"{where}.sizes[]")
            if rule.get("access") not in (None, "read", "write", "any"):
                raise ToolError(f"{where}: invalid access {rule.get('access')!r}")
        elif kind == "call_return_bias":
            if not rule.get("field"):
                raise ToolError(f"{where}: missing field")
            if rule.get("function") not in targets:
                raise ToolError(f"{where}: unknown function target {rule.get('function')}")
            if rule.get("target") not in targets:
                raise ToolError(f"{where}: unknown called target {rule.get('target')}")
        elif kind == "shared_rip":
            fields = rule.get("fields")
            if not isinstance(fields, list) or len(fields) != 2:
                raise ToolError(f"{where}: shared_rip needs exactly two fields")
            for item in fields:
                if not isinstance(item, dict) or not item.get("field") or item.get("function") not in targets:
                    raise ToolError(f"{where}: invalid shared_rip field entry")
        else:
            raise ToolError(f"{where}: unsupported kind {kind!r}")
        if "baseline" in rule:
            base = rule["baseline"]
            if isinstance(base, list):
                if kind == "displacement":
                    raise ToolError(f"{where}: displacement baseline must be scalar")
                for value in base:
                    as_int(value, f"{where}.baseline[]")
            else:
                as_int(base, f"{where}.baseline")
        if kind == "displacement" and rule.get("pick", "unique") not in ("unique", "baseline"):
            raise ToolError(f"{where}: pick must be unique or baseline")
    seen_layout = set()
    for idx, rule in enumerate(spec.get("layoutRules", [])):
        where = f"layoutRules[{idx}]"
        field = rule.get("field")
        if not field:
            raise ToolError(f"{where}: missing field")
        if field in seen_layout:
            raise ToolError(f"{where}: duplicate layout field {field}")
        seen_layout.add(field)
        if not rule.get("type"):
            raise ToolError(f"{where}: missing type")
        kind = rule.get("kind", "field")
        if kind == "fields":
            paths = rule.get("fields")
            base = rule.get("baseline")
            if not isinstance(paths, list) or not paths:
                raise ToolError(f"{where}: fields must be a non-empty array")
            if not isinstance(base, list) or len(base) != len(paths):
                raise ToolError(f"{where}: baseline must match fields length")
            for value in base:
                as_int(value, f"{where}.baseline[]")
        elif kind == "field":
            if not rule.get("fieldPath"):
                raise ToolError(f"{where}: missing fieldPath")
            if "baseline" not in rule:
                raise ToolError(f"{where}: missing baseline")
            as_int(rule["baseline"], f"{where}.baseline")
        else:
            raise ToolError(f"{where}: unsupported kind {kind!r}")
    seen_unresolved = set()
    for idx, entry in enumerate(spec.get("needsAnchor", [])):
        where = f"needsAnchor[{idx}]"
        field = entry.get("field")
        if not field:
            raise ToolError(f"{where}: missing field")
        if field in seen_unresolved:
            raise ToolError(f"{where}: duplicate field {field}")
        seen_unresolved.add(field)
        if "baseline" in entry:
            as_int(entry["baseline"], f"{where}.baseline")
    for idx, entry in enumerate(spec.get("constants", [])):
        where = f"constants[{idx}]"
        if not entry.get("field"):
            raise ToolError(f"{where}: missing field")
        as_int(entry["value"], f"{where}.value")
    if not spec.get("anchorRules"):
        raise ToolError("spec has no anchorRules")
    if not spec.get("binaryRules"):
        raise ToolError("spec has no binaryRules")


def evaluate_spec(spec: dict, mapping: dict) -> dict:
    validate_spec_structure(spec, mapping)
    return {
        "schemaVersion": spec["schemaVersion"],
        "anchorRules": len(spec.get("anchorRules", [])),
        "anchorChecks": len(spec.get("anchorChecks", [])),
        "linkChecks": len(spec.get("linkChecks", [])),
        "byteChecks": len(spec.get("byteChecks", [])),
        "binaryRules": len(spec.get("binaryRules", [])),
        "layoutRules": len(spec.get("layoutRules", [])),
        "needsAnchor": len(spec.get("needsAnchor", [])),
        "constants": len(spec.get("constants", [])),
    }


def summarize(results: dict) -> dict:
    anchors = results["anchors"]
    anchor_counts = {}
    for item in anchors:
        anchor_counts[item["status"]] = anchor_counts.get(item["status"], 0) + 1
    bin_counts = {}
    for item in results["binaryRules"]:
        bin_counts[item["status"]] = bin_counts.get(item["status"], 0) + 1
    layout_counts = {}
    for item in results["layoutRules"]:
        layout_counts[item["status"]] = layout_counts.get(item["status"], 0) + 1
    failures = []
    for item in anchors:
        if item["required"] and item["status"] not in ("verified",):
            failures.append({"kind": "anchor", "field": item["field"], "status": item["status"], "errors": item["errors"]})
    for item in results["anchorChecks"]:
        if item["status"] != "verified":
            failures.append({"kind": "anchorCheck", "field": item.get("field") or item.get("left"), "status": item["status"], "errors": item["errors"]})
    for item in results["linkChecks"]:
        if item["status"] != "verified":
            failures.append({"kind": "linkCheck", "anchor": item["anchor"], "target": item["target"], "status": item["status"], "errors": item["errors"]})
    for item in results["byteChecks"]:
        if item["status"] != "verified":
            failures.append({"kind": "byteCheck", "anchor": item["anchor"], "status": item["status"], "errors": item["errors"]})
    for item in results["binaryRules"]:
        if item["required"] and item["status"] not in ("verified", "prior_guided", "extracted"):
            failures.append({"kind": "binaryRule", "field": item.get("field") or item.get("fields"), "status": item["status"], "errors": item.get("errors", [])})
    for item in results["layoutRules"]:
        if item["required"] and item["status"] not in ("verified", "skipped_no_dump"):
            failures.append({"kind": "layoutRule", "field": item.get("field"), "status": item["status"], "errors": item.get("errors", [])})
    anchor_required = sum(1 for x in anchors if x["required"])
    anchor_verified_required = sum(1 for x in anchors if x["required"] and x["status"] == "verified")
    bin_required = sum(1 for x in results["binaryRules"] if x["required"])
    bin_ok_required = sum(1 for x in results["binaryRules"] if x["required"] and x["status"] in ("verified", "prior_guided", "extracted"))
    layout_required = sum(1 for x in results["layoutRules"] if x["required"])
    layout_ok_required = sum(1 for x in results["layoutRules"] if x["required"] and x["status"] in ("verified", "skipped_no_dump"))
    unverified_optional = [
        {"field": x.get("field") or x.get("fields"), "status": x["status"],
         "missing": x.get("missingBaseline"), "extra": x.get("extraCandidates")}
        for x in results["binaryRules"] if not x["required"] and x["status"] != "verified"
    ]
    return {
        "ok": len(failures) == 0,
        "anchorCounts": anchor_counts,
        "binaryCounts": bin_counts,
        "layoutCounts": layout_counts,
        "anchorRequired": anchor_required,
        "anchorVerifiedRequired": anchor_verified_required,
        "binaryRequired": bin_required,
        "binaryOkRequired": bin_ok_required,
        "layoutRequired": layout_required,
        "layoutOkRequired": layout_ok_required,
        "needsAnchor": len(results["needsAnchor"]),
        "constants": len(results["constants"]),
        "optionalPartial": unverified_optional,
        "failures": failures,
    }


def print_report(report: dict, verbose: bool) -> None:
    print(f"image: {report['image']}")
    print(f"mapping: {report['mapping']} ({report['targetCount']} targets)")
    print(f"targets: {report['resolvedTargets']} resolved, {report['prologuesVerified']} prologues verified")
    print("\nAnchor-decoded fields:")
    for item in report["anchors"]:
        value = hexv(item["value"])
        line = f"  {item['field']:42} = {value:>10}  [{item['status']}]  {item['anchor']}+{item['offset']} ({item['encoding']})"
        print(line)
        if verbose and item.get("errors"):
            for err in item["errors"]:
                print(f"      ! {err}")
        if verbose and item["anchor"]:
            ev = item.get("evidence") or {}
            if ev:
                print(f"      rva {ev.get('readRva')} anchor {ev.get('anchorRva')}")
    print("\nAnchor cross-checks:")
    for item in report["anchorChecks"]:
        if item["kind"] == "readEqualsField":
            print(f"  {item['status']:9} {item['anchor']}+{item['offset']} = {hexv(item['value'])} (expect {hexv(item['expected']) if item.get('expected') is not None else 'n/a'}, {item['field']})")
        else:
            print(f"  {item['status']:9} {item['left']} != {item['right']} ({hexv(item['leftValue'])} vs {hexv(item['rightValue'])})")
    print("\nLink checks:")
    for item in report["linkChecks"]:
        print(f"  {item['status']:9} {item['anchor']}+{item['instructionOffset']} -> {item['target']} ({item['actual']}, expect {item['expected']})")
    if report["byteChecks"]:
        print("\nByte checks:")
        for item in report["byteChecks"]:
            print(f"  {item['status']:9} {item['anchor']}+{item['offset']} = {item['actual']} (expect {item['expected']})")
    print("\nBinary-extracted fields:")
    for item in report["binaryRules"]:
        kind = item["kind"]
        ident = item.get("field") or "+".join(item.get("fields") or [])
        if kind == "displacement":
            val = hexv(item["value"]) if item.get("value") is not None else "UNRESOLVED"
            extra = ""
            if item.get("alternatives"):
                extra = "  alternatives: " + ", ".join(item["alternatives"])
            print(f"  {ident:42} = {val:>10}  [{item['status']}]  {item['target']} ({kind}){extra}")
            if verbose:
                for cand in item["candidates"]:
                    print(f"      candidate {hexv(cand['value'])} x{cand['count']} {cand['evidence'][0]['text']}")
        elif kind == "candidate_set":
            found = ", ".join(hexv(v) for v in item["values"])
            print(f"  {ident:42} = [{found}]  [{item['status']}]  {item['target']} ({kind})")
            if item.get("baseline") is not None:
                print(f"      baseline matched: {', '.join(hexv(v) for v in item.get('matchedBaseline', [])) or '-'}")
                print(f"      missing: {', '.join(hexv(v) for v in item.get('missingBaseline', [])) or '-'}; extras: {', '.join(hexv(v) for v in item.get('extraCandidates', [])) or '-'}")
        elif kind == "max_access_extent":
            val = hexv(item["value"]) if item.get("value") is not None else "UNRESOLVED"
            print(f"  {ident:42} = {val:>10}  [{item['status']}]  {item['target']} ({kind})")
            if verbose and item.get("extentEvidence"):
                print(f"      {item['extentEvidence']}")
        elif kind == "call_return_bias":
            val = hexv(item["value"]) if item.get("value") is not None else "UNRESOLVED"
            extra = ""
            if item.get("alternatives"):
                extra = "  alternatives: " + ", ".join(item["alternatives"])
            print(f"  {ident:42} = {val:>10}  [{item['status']}]  {item['target']} -> {item['calledTarget']} ({kind}){extra}")
        elif kind == "shared_rip":
            vals = item.get("values")
            values = ", ".join(hexv(v) for v in vals) if vals else "UNRESOLVED"
            print(f"  {ident:42} = [{values}]  [{item['status']}]  {item['functions'][0]} / {item['functions'][1]} ({kind})")
            if verbose and item.get("evidence"):
                for ev in item["evidence"]:
                    print(f"      {ev['function']}+{ev['offset']}: {ev['text']} -> {ev['resolved']}")
        else:
            print(f"  {ident}: {item}")
        if verbose and item.get("errors") and item["status"] not in ("partial",):
            for err in item["errors"]:
                print(f"      ! {err}")
    if report["layoutRules"]:
        print("\nDump.cs layout-derived fields:")
        for item in report["layoutRules"]:
            if item.get("layoutKind") == "fields":
                vals = item.get("values")
                text = "[" + ", ".join(hexv(v) for v in vals) + "]" if vals else "UNRESOLVED"
                print(f"  {item['field']:42} = {text:>10}  [{item['status']}]  {item['type']} ({item.get('layoutKind')})")
                if verbose and item.get("evidence"):
                    for ev in item["evidence"]:
                        print(f"      {ev['fieldPath']} -> {ev['offset']}")
            else:
                val = hexv(item["value"]) if item.get("value") is not None else "UNRESOLVED"
                print(f"  {item['field']:42} = {val:>10}  [{item['status']}]  {item['type']}.{item.get('fieldPath', '')}")
                if verbose and item.get("evidence"):
                    for ev in item["evidence"]:
                        print(f"      {ev['type']}.{ev['field']} (+{ev['relativeOffset']}, {ev['fieldType']})")
            if verbose and item.get("note"):
                print(f"      note: {item['note']}")
            if verbose and item.get("errors") and item["status"] != "skipped_no_dump":
                for err in item["errors"]:
                    print(f"      ! {err}")
    if report["needsAnchor"]:
        print("\nKnown fields needing a new mapping anchor:")
        for item in report["needsAnchor"]:
            print(f"  {item['field']:42} = {hexv(item['baseline']) if item.get('baseline') is not None else '?'}")
            if verbose and item.get("reason"):
                print(f"      {item['reason']}")
    if report["constants"]:
        print("\nNon-extracted constants (ABI/semantic):")
        for item in report["constants"]:
            print(f"  {item['field']:42} = {hexv(item['value']):>10}")
            if verbose and item.get("reason"):
                print(f"      {item['reason']}")
    s = report["summary"]
    print("\nSummary:")
    print(f"  anchor fields: {s['anchorVerifiedRequired']}/{s['anchorRequired']} required verified, statuses={s['anchorCounts']}")
    print(f"  binary rules: {s['binaryOkRequired']}/{s['binaryRequired']} required resolved, statuses={s['binaryCounts']}")
    print(f"  layout rules: {s['layoutOkRequired']}/{s['layoutRequired']} required resolved, statuses={s['layoutCounts']}")
    print(f"  needs-anchor entries: {s['needsAnchor']}; ABI/semantic constants: {s['constants']}")
    if s["optionalPartial"]:
        print("  optional partial/candidate-set rules:")
        for item in s["optionalPartial"]:
            missing = ", ".join(hexv(v) for v in item["missing"]) if item.get("missing") else "-"
            extra = ", ".join(hexv(v) for v in item["extra"]) if item.get("extra") else "-"
            print(f"    {item['field']}: {item['status']} (missing={missing}, extra={extra})")
    if s["ok"]:
        print(f"SELF TEST PASS: {report['resolvedTargets']} targets, {report['prologuesVerified']} prologues, "
              f"{s['anchorVerifiedRequired']}/{s['anchorRequired']} anchor fields, "
              f"{s['binaryOkRequired']}/{s['binaryRequired']} required binary rules, "
              f"{s['layoutOkRequired']}/{s['layoutRequired']} dump-layout rules, "
              f"{s['needsAnchor']} needs-anchor")
    else:
        print(f"SELF TEST FAIL: {len(s['failures'])} failure(s)")
        for failure in s["failures"]:
            print(f"  {failure['kind']}: {failure.get('field') or failure.get('anchor')} [{failure['status']}] {failure.get('errors')}")


def build_report(extractor: Extractor, spec: dict) -> dict:
    anchors, anchor_values = extractor.evaluate_anchor_rules()
    anchor_checks = extractor.evaluate_anchor_checks(anchor_values)
    link_checks = extractor.evaluate_link_checks()
    byte_checks = extractor.evaluate_byte_checks()
    binary_rules = extractor.evaluate_binary_rules()
    layout_rules = extractor.evaluate_layout_rules()
    unresolved = extractor.evaluate_unresolved()
    constants = extractor.evaluate_constants()
    report = {
        "schemaVersion": 1,
        "tool": "tools/extract-unlock-offsets.py",
        "image": str(extractor.image.path),
        "mapping": str(extractor.mapping.get("path", "")) if isinstance(extractor.mapping, dict) else "",
        "mappingGameId": extractor.mapping.get("gameId"),
        "mappingGameVersion": extractor.mapping.get("gameVersion"),
        "dump": str(extractor.dump_layout.path) if extractor.dump_layout else None,
        "targetCount": len(extractor.mapping["targets"]),
        "resolvedTargets": len(extractor.targets),
        "prologuesVerified": extractor.prologue_count,
        "anchors": anchors,
        "anchorChecks": anchor_checks,
        "linkChecks": link_checks,
        "byteChecks": byte_checks,
        "binaryRules": binary_rules,
        "layoutRules": layout_rules,
        "needsAnchor": unresolved,
        "constants": constants,
    }
    report["summary"] = summarize(report)
    return report


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Recover unlock field offsets from core.json anchors and mapped functions."
    )
    parser.add_argument("--exe", default=str(DEFAULT_EXE), help="path to YuanShen.exe")
    parser.add_argument("--mapping", default=str(DEFAULT_MAPPING), help="path to core.json")
    parser.add_argument("--spec", default=str(DEFAULT_SPEC), help="path to unlock-offset-rules.json")
    parser.add_argument("--dump", default=str(DEFAULT_DUMP), help="path to rebuild_v5 dump.cs for layout rules")
    parser.add_argument("--json", help="write the full report as JSON to this path")
    parser.add_argument("--check", action="store_true", help="exit non-zero if a required rule no longer matches its baseline")
    parser.add_argument("--validate-spec", action="store_true", help="validate spec against mapping without loading the binary")
    parser.add_argument("--verbose", "-v", action="store_true", help="print candidate/evidence details")
    args = parser.parse_args(argv)

    spec_path = Path(args.spec)
    mapping_path = Path(args.mapping)
    try:
        spec = json.loads(spec_path.read_text(encoding="utf-8"))
        mapping = load_mapping(mapping_path)
        if args.validate_spec:
            info = evaluate_spec(spec, mapping)
            print(
                "SPEC VALID: "
                f"{info['anchorRules']} anchor fields, {info['binaryRules']} binary rules, "
                f"{info['layoutRules']} layout rules, {info['needsAnchor']} needs-anchor entries, "
                f"{info['linkChecks']} link checks, {info['byteChecks']} byte checks, "
                f"{info['constants']} constants"
            )
            return 0
        validate_spec_structure(spec, mapping)
        image = PEImage(Path(args.exe))
        dump_path = Path(args.dump)
        dump_layout = DumpLayout(dump_path) if dump_path.is_file() else None
        if dump_layout is None:
            print(f"WARN: dump.cs not found at {dump_path}; layout rules skipped", file=sys.stderr)
        extractor = Extractor(image, mapping, spec, dump_layout=dump_layout)
        extractor.mapping["path"] = str(mapping_path)
        report = build_report(extractor, spec)
        if args.json:
            out_path = Path(args.json)
            out_path.parent.mkdir(parents=True, exist_ok=True)
            out_path.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
            print(f"report: {out_path}")
        print_report(report, args.verbose)
        if args.check and not report["summary"]["ok"]:
            return 1
        return 0
    except ToolError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
