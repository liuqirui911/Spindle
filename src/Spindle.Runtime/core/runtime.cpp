#include "spindle_runtime.h"
#include "spindle_adapter.h"
#include "spindle_adapter_services.h"
#include "overlay_ui.hpp"
#include "context_thunk.hpp"
#include "default_config.hpp"
#include "spindle_json.hpp"
#include "spindle_util.hpp"
#include "symbol_map.hpp"

#include <spindle/genshin.h>

#include <MinHook.h>
#include "hde/hde64.h"

#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>

#include <algorithm>
#include <array>
#include <atomic>
#include <cerrno>
#include <cstdarg>
#include <cstddef>
#include <cstdlib>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <functional>
#include <limits>
#include <map>
#include <memory>
#include <mutex>
#include <set>
#include <string>
#include <string_view>
#include <thread>
#include <unordered_map>
#include <utility>
#include <vector>

using namespace spindle;

namespace {

constexpr char kRuntimeVersion[] = "0.1.0";
constexpr uint32_t kResultSchemaVersion = 1;
constexpr int64_t kMappingSchemaVersion = 2;
constexpr size_t kMaxScanPatternBytes = 4096;
constexpr size_t kMinScanFixedBytes = 4;
constexpr size_t kMinScanAnchorBytes = 2;

enum class ScanResolveMode { Direct, RipRelative };

struct FixedRun {
    size_t offset = 0;
    size_t length = 0;
};

struct ScanPattern {
    std::vector<uint8_t> bytes;
    std::vector<uint8_t> mask;  // 1 = fixed byte, 0 = wildcard
    ScanResolveMode resolve = ScanResolveMode::Direct;
    uint32_t disp_offset = 0;
    uint32_t instr_size = 0;
    int32_t addend = 0;
    size_t anchor_offset = 0;
    std::vector<uint8_t> anchor;
    std::vector<FixedRun> fixed_runs;
    size_t rare_offset = 0;
    uint8_t rare_byte = 0;
    size_t second_offset = 0;
    uint8_t second_byte = 0;
};

struct MappingTarget {
    std::string id;
    std::vector<std::string> aliases;
    ScanPattern scan;
    uintptr_t resolved_address = 0;
    bool has_address = false;
    std::vector<uint8_t> prologue;
    std::string signature;
    std::string role;
    bool reserved_adapter = false;
    bool validated = false;
    bool is_global = false;
};

struct Mapping {
    bool loaded = false;
    std::string game_id;
    std::string game_version;
    std::string module;
    std::vector<MappingTarget> targets;

    const MappingTarget* Find(std::string_view symbol) const {
        for (const auto& t : targets) {
            if (t.id == symbol) return &t;
            for (const auto& alias : t.aliases) {
                if (alias == symbol) return &t;
            }
        }
        for (const auto& t : targets) {
            if (util::EqualsNoCase(util::Utf8ToWide(t.id), util::Utf8ToWide(std::string(symbol)))) return &t;
            for (const auto& alias : t.aliases) {
                if (util::EqualsNoCase(util::Utf8ToWide(alias), util::Utf8ToWide(std::string(symbol)))) return &t;
            }
        }
        return nullptr;
    }
};

struct Manifest {
    std::wstring dir;
    std::string manifest_path;
    std::string id;
    std::string version;
    std::string entry;
    std::wstring dll_path;
    std::vector<std::pair<std::string, std::string>> dependencies;
    std::vector<std::string> mod_dependencies;
    bool version_mismatch = false;
};

struct ModRecord {
    std::string id;
    std::string version;
    std::wstring mod_dir;
    std::wstring config_dir;
    std::wstring dll_path;
    HMODULE module = nullptr;
    SpindleModEntrypointFn main_fn = nullptr;
    SpindleModEntrypointFn client_fn = nullptr;
    SpindleModContext context{};
    bool main_called = false;
    bool version_mismatch = false;
    std::atomic<uint32_t> blocked_hook_attempts{0};
};

struct Subscription {
    SpindleSubscription id = 0;
    std::string event_id;
    SpindleEventCallback callback = nullptr;
    void* user = nullptr;
    int32_t priority = 0;
    uint64_t order = 0;
    const SpindleModContext* context = nullptr;
};

struct HookNode {
    SpindleHookHandle handle = 0;
    uintptr_t target = 0;
    void* detour = nullptr;
    void* original_stub = nullptr;
    void* context_thunk = nullptr;  // generated entry thunk for context hooks
    int32_t priority = 0;
    uint64_t order = 0;
    bool enabled = false;
    bool adapter_owned = false;
    bool uses_context = false;
};

struct PhysicalHook {
    uintptr_t target = 0;
    void* trampoline = nullptr;
    void* head_stub = nullptr;
    size_t resume_size = 0;
    std::string label;
    bool uses_context = false;
    bool pending_enable = false;
    std::vector<HookNode> nodes;
};

using AdapterGetInfoFn = int32_t (SPINDLE_CALL*)(SpindleAdapterInfo*);
using AdapterInitializeFn = int32_t (SPINDLE_CALL*)(const SpindleAdapterHost*);
using AdapterShutdownFn = void (SPINDLE_CALL*)();
using AdapterGetModApiFn = const void* (SPINDLE_CALL*)();

struct RuntimeState {
    bool initialized = false;
    bool adapter_initialized = false;

    HMODULE main_module = nullptr;
    uintptr_t main_base = 0;

    std::wstring request_path;
    std::wstring runtime_dir;
    std::wstring adapter_dir;
    std::wstring adapter_module;
    std::wstring mods_dir;
    std::wstring config_dir;
    std::wstring log_dir;
    std::wstring log_path;
    std::wstring mapping_dir;
    std::wstring mapping_path;
    std::wstring result_path;

    std::string game_id;
    std::string game_version;

    std::string adapter_id;
    std::string adapter_version;
    std::string adapter_game_version;
    bool adapter_info_valid = false;

    std::string fail_stage;
    std::string fail_message;

    Mapping mapping;
    std::unique_ptr<SymbolMap> symbol_map;

    HMODULE adapter_module_handle = nullptr;
    AdapterGetInfoFn adapter_get_info = nullptr;
    AdapterInitializeFn adapter_initialize = nullptr;
    AdapterShutdownFn adapter_shutdown = nullptr;
    AdapterGetModApiFn adapter_get_mod_api = nullptr;
    const void* adapter_mod_api = nullptr;

    std::vector<std::unique_ptr<ModRecord>> mods;
    std::unordered_map<std::string, ModRecord*> mod_by_id;
};

RuntimeState g_state;
std::atomic<bool> g_client_dispatched{false};
SpindleRuntimeServices g_services{};
SpindleApi g_mod_api{};
bool g_services_ready = false;

std::mutex g_log_mutex;
HANDLE g_log_handle = INVALID_HANDLE_VALUE;
bool g_log_keep_open = false;
std::mutex g_hook_mutex;
std::map<uintptr_t, PhysicalHook> g_physical_hooks;
bool g_defer_hook_enable = false;
/* Removed nodes are never freed immediately: another thread may still be
   executing their entry thunk or callback. They are reclaimed at shutdown
   after every physical hook has been removed from the target. */
std::vector<void*> g_retired_stubs;
SpindleHookHandle g_next_hook_handle = 1;
uint64_t g_next_hook_order = 1;
std::mutex g_minhook_init_mutex;
std::atomic<bool> g_minhook_initialized{false};

std::mutex g_event_mutex;
std::vector<Subscription> g_subscriptions;
SpindleSubscription g_next_subscription = 1;
uint64_t g_next_subscription_order = 1;

const char* LevelName(int32_t level) {
    switch (level) {
        case SPINDLE_LOG_TRACE: return "TRACE";
        case SPINDLE_LOG_DEBUG: return "DEBUG";
        case SPINDLE_LOG_INFO: return "INFO";
        case SPINDLE_LOG_WARN: return "WARN";
        case SPINDLE_LOG_ERROR: return "ERROR";
        default: return "LOG";
    }
}

void BeginLogBatch() {
    std::lock_guard<std::mutex> lock(g_log_mutex);
    g_log_keep_open = true;
}

void EndLogBatch() {
    std::lock_guard<std::mutex> lock(g_log_mutex);
    g_log_keep_open = false;
    if (g_log_handle != INVALID_HANDLE_VALUE) {
        CloseHandle(g_log_handle);
        g_log_handle = INVALID_HANDLE_VALUE;
    }
}

struct ScopedLogBatch {
    ScopedLogBatch() { BeginLogBatch(); }
    ~ScopedLogBatch() { EndLogBatch(); }
};

void LogMessage(int32_t level, const std::string& message) {
    if (message.empty()) return;
    SYSTEMTIME st{};
    GetLocalTime(&st);
    std::string line = util::FormatString("%04u-%02u-%02u %02u:%02u:%02u.%03u [%lu:%lu] [%s] %s\r\n",
                                           st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond,
                                           st.wMilliseconds, static_cast<unsigned long>(GetCurrentProcessId()),
                                           static_cast<unsigned long>(GetCurrentThreadId()), LevelName(level),
                                           message.c_str());
    std::lock_guard<std::mutex> lock(g_log_mutex);
    if (!g_state.log_path.empty()) {
        if (g_log_handle == INVALID_HANDLE_VALUE) {
            g_log_handle = CreateFileW(g_state.log_path.c_str(), FILE_APPEND_DATA,
                                       FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, nullptr,
                                       OPEN_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
        }
        if (g_log_handle != INVALID_HANDLE_VALUE) {
            DWORD written = 0;
            WriteFile(g_log_handle, line.data(), static_cast<DWORD>(line.size()), &written, nullptr);
            if (!g_log_keep_open) {
                CloseHandle(g_log_handle);
                g_log_handle = INVALID_HANDLE_VALUE;
            }
        }
    }
    OutputDebugStringA(line.c_str());
}

void RuntimeLog(int32_t level, const char* fmt, ...) {
    va_list args;
    va_start(args, fmt);
    va_list copy;
    va_copy(copy, args);
    int needed = std::vsnprintf(nullptr, 0, fmt, copy);
    va_end(copy);
    if (needed <= 0) {
        va_end(args);
        return;
    }
    std::string msg(static_cast<size_t>(needed), '\0');
    std::vsnprintf(msg.data(), msg.size() + 1, fmt, args);
    va_end(args);
    LogMessage(level, msg);
}

int32_t Fail(const char* stage, int32_t code, std::string message) {
    g_state.fail_stage = stage != nullptr ? stage : "unknown";
    g_state.fail_message = std::move(message);
    return code;
}

bool FileExists(const std::wstring& path) {
    DWORD attrs = GetFileAttributesW(path.c_str());
    return attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0;
}

bool DirectoryExists(const std::wstring& path) {
    DWORD attrs = GetFileAttributesW(path.c_str());
    return attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0;
}

std::vector<std::wstring> ListMappingVersionDirs(const std::wstring& game_dir, const wchar_t* filename) {
    std::vector<std::wstring> versions;
    std::error_code ec;
    std::filesystem::directory_iterator it(std::filesystem::path(game_dir), ec);
    if (ec) return versions;
    for (const auto& entry : it) {
        std::error_code entry_ec;
        if (!entry.is_directory(entry_ec) || entry_ec) continue;
        const std::wstring name = entry.path().filename().wstring();
        if (!util::IsDottedNumericVersion(name)) continue;
        if (!FileExists(util::JoinPath(entry.path().wstring(), std::wstring(filename)))) continue;
        versions.push_back(name);
    }
    std::sort(versions.begin(), versions.end(), [](const std::wstring& a, const std::wstring& b) {
        const int cmp = util::CompareDottedVersions(a, b);
        if (cmp != 0) return cmp > 0;
        return a > b;
    });
    return versions;
}

bool ReadSafeMemory(uintptr_t address, void* out, size_t length) {
    if (address == 0 || out == nullptr || length == 0) return false;
    uintptr_t cursor = address;
    size_t done = 0;
    while (done < length) {
        MEMORY_BASIC_INFORMATION mbi{};
        if (VirtualQuery(reinterpret_cast<LPCVOID>(cursor), &mbi, sizeof(mbi)) == 0) return false;
        if (mbi.State != MEM_COMMIT) return false;
        if ((mbi.Protect & PAGE_NOACCESS) != 0 || (mbi.Protect & PAGE_GUARD) != 0) return false;
        uintptr_t region_end = reinterpret_cast<uintptr_t>(mbi.BaseAddress) + mbi.RegionSize;
        if (region_end <= cursor) return false;
        size_t chunk = std::min<size_t>(static_cast<size_t>(region_end - cursor), length - done);
        std::memcpy(static_cast<uint8_t*>(out) + done, reinterpret_cast<const void*>(cursor), chunk);
        cursor += chunk;
        done += chunk;
    }
    return true;
}

bool IsAsciiSpace(char c) {
    return c == ' ' || c == '\t' || c == '\r' || c == '\n';
}

int HexDigitValue(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

bool ParseScanPattern(const std::string& text, ScanPattern& out, std::string& error) {
    out = ScanPattern{};
    size_t pos = 0;
    while (pos < text.size()) {
        while (pos < text.size() && IsAsciiSpace(text[pos])) ++pos;
        if (pos >= text.size()) break;
        size_t end = pos;
        while (end < text.size() && !IsAsciiSpace(text[end])) ++end;
        std::string token = text.substr(pos, end - pos);
        if (token == "?" || token == "??") {
            out.bytes.push_back(0);
            out.mask.push_back(0);
        } else if (token.size() == 2) {
            int hi = HexDigitValue(token[0]);
            int lo = HexDigitValue(token[1]);
            if (hi < 0 || lo < 0) {
                error = util::FormatString("invalid signature token '%s'", token.c_str());
                return false;
            }
            out.bytes.push_back(static_cast<uint8_t>((hi << 4) | lo));
            out.mask.push_back(1);
        } else {
            error = util::FormatString("invalid signature token '%s' (expected two hex digits or ??)", token.c_str());
            return false;
        }
        if (out.bytes.size() > kMaxScanPatternBytes) {
            error = util::FormatString("signature pattern exceeds %zu bytes", kMaxScanPatternBytes);
            return false;
        }
        pos = end;
    }
    if (out.bytes.empty()) {
        error = "signature pattern is empty";
        return false;
    }

    size_t fixed_count = 0;
    size_t best_start = 0;
    size_t best_length = 0;
    size_t i = 0;
    while (i < out.mask.size()) {
        if (out.mask[i] == 0) {
            ++i;
            continue;
        }
        size_t run_start = i;
        while (i < out.mask.size() && out.mask[i] != 0) ++i;
        size_t run_length = i - run_start;
        out.fixed_runs.push_back(FixedRun{run_start, run_length});
        fixed_count += run_length;
        if (run_length > best_length) {
            best_length = run_length;
            best_start = run_start;
        }
    }
    if (fixed_count < kMinScanFixedBytes) {
        error = util::FormatString("signature needs at least %zu fixed bytes", kMinScanFixedBytes);
        return false;
    }
    if (best_length < kMinScanAnchorBytes) {
        error = util::FormatString("signature needs a fixed anchor of at least %zu consecutive bytes", kMinScanAnchorBytes);
        return false;
    }
    out.anchor_offset = best_start;
    out.anchor.assign(out.bytes.begin() + static_cast<std::ptrdiff_t>(best_start),
                      out.bytes.begin() + static_cast<std::ptrdiff_t>(best_start + best_length));
    out.rare_offset = best_start;
    out.rare_byte = out.bytes[best_start];
    out.second_offset = best_start + 1;
    out.second_byte = out.bytes[best_start + 1];
    return true;
}

bool ParsePrologue(const std::string& text, std::vector<uint8_t>& out) {
    out.clear();
    const char* p = text.c_str();
    while (*p != '\0') {
        while (*p == ' ' || *p == '\t' || *p == '\r' || *p == '\n') ++p;
        if (*p == '\0') break;
        char* end = nullptr;
        errno = 0;
        unsigned long value = std::strtoul(p, &end, 16);
        if (errno != 0 || end == p || value > 0xFF) return false;
        out.push_back(static_cast<uint8_t>(value));
        if (*end != '\0' && *end != ' ' && *end != '\t' && *end != '\r' && *end != '\n') return false;
        p = end;
    }
    return !out.empty();
}

struct ExecutableSection {
    uintptr_t start = 0;
    const uint8_t* data = nullptr;
    size_t size = 0;
};

bool IsReadableMemoryRange(uintptr_t address, size_t length) {
    if (address == 0 || length == 0) return false;
    uintptr_t cursor = address;
    uintptr_t end = 0;
    if (address > std::numeric_limits<uintptr_t>::max() - length) return false;
    end = address + length;
    while (cursor < end) {
        MEMORY_BASIC_INFORMATION mbi{};
        if (VirtualQuery(reinterpret_cast<LPCVOID>(cursor), &mbi, sizeof(mbi)) != sizeof(mbi)) return false;
        if (mbi.State != MEM_COMMIT) return false;
        if ((mbi.Protect & PAGE_NOACCESS) != 0 || (mbi.Protect & PAGE_GUARD) != 0) return false;
        uintptr_t region_end = reinterpret_cast<uintptr_t>(mbi.BaseAddress) + mbi.RegionSize;
        if (region_end <= cursor) return false;
        cursor = std::min(region_end, end);
    }
    return true;
}

bool CollectExecutableSections(std::vector<ExecutableSection>& out, uintptr_t& image_end,
                               std::string& error) {
    out.clear();
    image_end = 0;
    uintptr_t base = g_state.main_base;
    if (base == 0) {
        error = "main module base is zero";
        return false;
    }
    IMAGE_DOS_HEADER dos{};
    if (!ReadSafeMemory(base, &dos, sizeof(dos))) {
        error = "cannot read DOS header of main module";
        return false;
    }
    if (dos.e_magic != IMAGE_DOS_SIGNATURE) {
        error = "main module has invalid DOS signature";
        return false;
    }
    if (dos.e_lfanew < 0 || static_cast<size_t>(dos.e_lfanew) > 0x100000) {
        error = "main module has invalid e_lfanew";
        return false;
    }
    const uintptr_t nt_address = base + static_cast<size_t>(dos.e_lfanew);
    IMAGE_NT_HEADERS64 nt{};
    if (!ReadSafeMemory(nt_address, &nt, sizeof(nt))) {
        error = "cannot read NT headers of main module";
        return false;
    }
    if (nt.Signature != IMAGE_NT_SIGNATURE) {
        error = "main module has invalid PE signature";
        return false;
    }
    if (nt.OptionalHeader.Magic != IMAGE_NT_OPTIONAL_HDR64_MAGIC) {
        error = "main module is not a PE32+ x64 image";
        return false;
    }
    if (nt.OptionalHeader.SizeOfImage == 0) {
        error = "main module has zero SizeOfImage";
        return false;
    }
    const uint64_t image_end64 = static_cast<uint64_t>(base) + nt.OptionalHeader.SizeOfImage;
    if (image_end64 > static_cast<uint64_t>(std::numeric_limits<uintptr_t>::max())) {
        error = "main module image range overflows uintptr_t";
        return false;
    }
    image_end = static_cast<uintptr_t>(image_end64);

    const uint16_t section_count = nt.FileHeader.NumberOfSections;
    if (section_count == 0 || section_count > 256) {
        error = util::FormatString("main module has invalid section count %u", section_count);
        return false;
    }
    const size_t section_table_offset = static_cast<size_t>(dos.e_lfanew) +
                                        offsetof(IMAGE_NT_HEADERS64, OptionalHeader) +
                                        nt.FileHeader.SizeOfOptionalHeader;
    for (uint16_t i = 0; i < section_count; ++i) {
        IMAGE_SECTION_HEADER section{};
        const uintptr_t section_header_address = base + section_table_offset +
                                                 static_cast<size_t>(i) * sizeof(IMAGE_SECTION_HEADER);
        if (!ReadSafeMemory(section_header_address, &section, sizeof(section))) {
            error = "cannot read section table of main module";
            return false;
        }
        if ((section.Characteristics & IMAGE_SCN_MEM_EXECUTE) == 0) continue;
        uint64_t virtual_size = section.Misc.VirtualSize != 0 ? section.Misc.VirtualSize
                                                               : section.SizeOfRawData;
        if (virtual_size == 0) continue;
        const uint64_t section_start = static_cast<uint64_t>(base) + section.VirtualAddress;
        const uint64_t section_end = section_start + virtual_size;
        if (section_start < base || section_end < section_start || section_end > image_end) {
            error = util::FormatString("executable section %u lies outside the module image", i);
            return false;
        }
        if (!IsReadableMemoryRange(static_cast<uintptr_t>(section_start), static_cast<size_t>(virtual_size))) {
            error = util::FormatString("executable section %u is not readable at 0x%llX", i,
                                       static_cast<unsigned long long>(section_start));
            return false;
        }
        ExecutableSection exec;
        exec.start = static_cast<uintptr_t>(section_start);
        exec.data = reinterpret_cast<const uint8_t*>(section_start);
        exec.size = static_cast<size_t>(virtual_size);
        out.push_back(exec);
    }
    if (out.empty()) {
        error = "main module has no executable sections";
        return false;
    }
    return true;
}

struct ScanMatchResult {
    size_t count = 0;
    uintptr_t first = 0;
    uintptr_t second = 0;
};

struct ScanTile {
    size_t section_index = 0;
    size_t start = 0;
    size_t end = 0;
};

void PreparePatternRareBytes(const std::vector<ExecutableSection>& sections,
                             std::vector<MappingTarget>& targets) {
    size_t total_bytes = 0;
    for (const auto& section : sections) total_bytes += section.size;
    if (total_bytes == 0) return;

    const size_t step = std::max<size_t>(1, total_bytes / 65536);
    std::array<uint32_t, 256> freq{};
    for (const auto& section : sections) {
        for (size_t i = 0; i < section.size; i += step) {
            ++freq[section.data[i]];
        }
    }

    for (auto& target : targets) {
        auto& pat = target.scan;
        if (pat.bytes.empty()) continue;
        bool has_best = false;
        size_t best_off = pat.anchor_offset;
        uint32_t best_freq = std::numeric_limits<uint32_t>::max();
        bool has_second = false;
        size_t second_off = pat.anchor_offset;
        uint32_t second_freq = std::numeric_limits<uint32_t>::max();

        for (size_t i = 0; i < pat.mask.size(); ++i) {
            if (pat.mask[i] == 0) continue;
            const uint32_t f = freq[pat.bytes[i]];
            if (!has_best || f < best_freq) {
                if (has_best) {
                    has_second = true;
                    second_off = best_off;
                    second_freq = best_freq;
                }
                has_best = true;
                best_off = i;
                best_freq = f;
            } else if (!has_second || f < second_freq) {
                has_second = true;
                second_off = i;
                second_freq = f;
            }
        }
        if (has_best) {
            pat.rare_offset = best_off;
            pat.rare_byte = pat.bytes[best_off];
        }
        if (has_second) {
            pat.second_offset = second_off;
            pat.second_byte = pat.bytes[second_off];
        } else if (has_best) {
            pat.second_offset = best_off;
            pat.second_byte = pat.bytes[best_off];
        }
    }
}

std::vector<ScanMatchResult> ScanAllTargetsParallel(
    const std::vector<ExecutableSection>& sections,
    const std::vector<MappingTarget>& targets) {
    const size_t target_count = targets.size();
    std::vector<ScanMatchResult> results(target_count);
    if (target_count == 0 || sections.empty()) return results;

    constexpr size_t kTileBytes = 512 * 1024;
    size_t total_bytes = 0;
    std::vector<ScanTile> tiles;
    for (size_t si = 0; si < sections.size(); ++si) {
        const size_t sec_size = sections[si].size;
        total_bytes += sec_size;
        for (size_t off = 0; off < sec_size; off += kTileBytes) {
            tiles.push_back(ScanTile{si, off, std::min(sec_size, off + kTileBytes)});
        }
    }
    if (tiles.empty()) return results;

    const unsigned hw = std::thread::hardware_concurrency();
    const size_t max_workers = std::min<size_t>(std::max<unsigned>(1, hw), 16);
    const size_t worker_count = (total_bytes < 1024 * 1024 || tiles.size() <= 1)
                                    ? 1
                                    : std::min(max_workers, tiles.size());

    std::vector<std::atomic<size_t>> global_counts(target_count);
    for (auto& c : global_counts) c.store(0, std::memory_order_relaxed);
    std::atomic<size_t> next_tile{0};

    std::vector<std::vector<std::vector<uintptr_t>>> worker_hits(worker_count);
    for (auto& w : worker_hits) w.resize(target_count);

    auto run_worker = [&](size_t worker_idx) {
        auto& my_hits = worker_hits[worker_idx];
        for (;;) {
            const size_t tile_idx = next_tile.fetch_add(1, std::memory_order_relaxed);
            if (tile_idx >= tiles.size()) break;
            const ScanTile tile = tiles[tile_idx];
            const ExecutableSection& section = sections[tile.section_index];

            for (size_t ti = 0; ti < target_count; ++ti) {
                if (global_counts[ti].load(std::memory_order_relaxed) >= 2) continue;
                const ScanPattern& pattern = targets[ti].scan;
                const size_t pattern_size = pattern.bytes.size();
                if (pattern_size == 0 || pattern_size > section.size) continue;
                const size_t max_start = section.size - pattern_size + 1;
                if (tile.start >= max_start) continue;
                const size_t tile_end = std::min(tile.end, max_start);

                size_t search_from = tile.start;
                while (search_from < tile_end) {
                    const uint8_t* begin = section.data + search_from + pattern.rare_offset;
                    const size_t available = tile_end - search_from;
                    const uint8_t* hit = static_cast<const uint8_t*>(
                        std::memchr(begin, pattern.rare_byte, available));
                    if (hit == nullptr) break;
                    const size_t start_pos = static_cast<size_t>(hit - section.data) - pattern.rare_offset;
                    if (section.data[start_pos + pattern.second_offset] == pattern.second_byte &&
                        std::memcmp(section.data + start_pos + pattern.anchor_offset,
                                    pattern.anchor.data(), pattern.anchor.size()) == 0) {
                        bool matched = true;
                        for (const auto& run : pattern.fixed_runs) {
                            if (run.offset == pattern.anchor_offset && run.length == pattern.anchor.size()) {
                                continue;
                            }
                            if (std::memcmp(section.data + start_pos + run.offset,
                                            pattern.bytes.data() + run.offset, run.length) != 0) {
                                matched = false;
                                break;
                            }
                        }
                        if (matched) {
                            my_hits[ti].push_back(section.start + start_pos);
                            const size_t total = global_counts[ti].fetch_add(1, std::memory_order_relaxed) + 1;
                            if (total >= 2) break;
                        }
                    }
                    search_from = start_pos + 1;
                }
            }
        }
    };

    if (worker_count == 1) {
        run_worker(0);
    } else {
        std::vector<std::thread> threads;
        threads.reserve(worker_count - 1);
        for (size_t wi = 1; wi < worker_count; ++wi) {
            threads.emplace_back(run_worker, wi);
        }
        run_worker(0);
        for (auto& t : threads) t.join();
    }

    for (size_t ti = 0; ti < target_count; ++ti) {
        std::vector<uintptr_t> merged;
        for (size_t wi = 0; wi < worker_count; ++wi) {
            const auto& h = worker_hits[wi][ti];
            merged.insert(merged.end(), h.begin(), h.end());
        }
        std::sort(merged.begin(), merged.end());
        ScanMatchResult r;
        r.count = merged.size();
        if (!merged.empty()) r.first = merged[0];
        if (merged.size() >= 2) r.second = merged[1];
        results[ti] = r;
    }
    return results;
}

int32_t FinalizeResolvedTarget(MappingTarget& target, const ScanMatchResult& matches,
                               uintptr_t image_end, std::string& detail) {
    if (matches.count == 0) {
        detail = "signature matched 0 locations in executable sections";
        return SPINDLE_ERR_MAPPING;
    }
    if (matches.count > 1) {
        detail = util::FormatString("signature is ambiguous: matched multiple locations (0x%llX and 0x%llX)",
                                    static_cast<unsigned long long>(matches.first),
                                    static_cast<unsigned long long>(matches.second));
        return SPINDLE_ERR_MAPPING;
    }

    int64_t resolved = 0;
    if (target.scan.resolve == ScanResolveMode::Direct) {
        resolved = static_cast<int64_t>(matches.first) + static_cast<int64_t>(target.scan.addend);
    } else {
        int32_t displacement = 0;
        if (!ReadSafeMemory(matches.first + target.scan.disp_offset, &displacement, sizeof(displacement))) {
            detail = "cannot read RIP-relative displacement from matched instruction";
            return SPINDLE_ERR_MAPPING;
        }
        resolved = static_cast<int64_t>(matches.first) + static_cast<int64_t>(target.scan.instr_size) +
                   static_cast<int64_t>(displacement) + static_cast<int64_t>(target.scan.addend);
    }
    if (resolved < static_cast<int64_t>(g_state.main_base) ||
        resolved >= static_cast<int64_t>(image_end)) {
        detail = util::FormatString("resolved address 0x%llX lies outside the main module image",
                                    static_cast<unsigned long long>(resolved));
        return SPINDLE_ERR_MAPPING;
    }
    target.resolved_address = static_cast<uintptr_t>(resolved);
    target.has_address = true;
    return SPINDLE_OK;
}

bool ValidateTargetBytes(const MappingTarget& target, std::string& detail) {
    if (!target.has_address) {
        detail = "target has no resolved address";
        return false;
    }
    const uintptr_t address = target.resolved_address;
    if (target.prologue.empty()) {
        detail = "target has no prologue bytes to validate";
        return false;
    }
    std::vector<uint8_t> actual(target.prologue.size(), 0);
    if (!ReadSafeMemory(address, actual.data(), actual.size())) {
        detail = util::FormatString("cannot read target memory at 0x%llX",
                                    static_cast<unsigned long long>(address));
        return false;
    }
    if (std::memcmp(actual.data(), target.prologue.data(), target.prologue.size()) != 0) {
        detail = util::FormatString("prologue mismatch at 0x%llX: expected [%s], actual [%s]",
                                    static_cast<unsigned long long>(address),
                                    util::HexBytes(target.prologue.data(), target.prologue.size()).c_str(),
                                    util::HexBytes(actual.data(), actual.size()).c_str());
        return false;
    }
    return true;
}

std::wstring DefaultAdapterModuleName() {
    if (g_state.game_id == "genshin") return L"SpindleAdapter.Genshin.dll";
    std::wstring name = util::Utf8ToWide(g_state.game_id);
    if (!name.empty()) {
        if (name[0] >= L'a' && name[0] <= L'z') name[0] = static_cast<wchar_t>(name[0] - L'a' + L'A');
    }
    return L"SpindleAdapter." + name + L".dll";
}

std::wstring FindAdapterPath() {
    std::wstring module_name = g_state.adapter_module.empty() ? DefaultAdapterModuleName() : g_state.adapter_module;
    std::vector<std::wstring> candidates;
    if (!g_state.adapter_dir.empty()) {
        candidates.push_back(util::JoinPath(g_state.adapter_dir, module_name));
        candidates.push_back(util::JoinPath(util::JoinPath(g_state.adapter_dir, L"genshin"), module_name));
        candidates.push_back(util::JoinPath(util::JoinPath(g_state.adapter_dir, L"adapters"), module_name));
    }
    if (!g_state.runtime_dir.empty()) {
        candidates.push_back(util::JoinPath(util::JoinPath(util::JoinPath(g_state.runtime_dir, L"adapters"), L"genshin"), module_name));
        candidates.push_back(util::JoinPath(util::JoinPath(g_state.runtime_dir, L"adapters"), module_name));
        candidates.push_back(util::JoinPath(g_state.runtime_dir, module_name));
    }
    for (const auto& candidate : candidates) {
        if (FileExists(candidate)) return candidate;
    }
    return candidates.empty() ? module_name : candidates.front();
}

int32_t LoadMapping(const std::wstring& path, const std::string& expected_game_version, std::string& error) {
    std::string text;
    if (!util::ReadTextFile(path, text)) {
        error = util::FormatString("failed to read mapping file %ls: %s",
                                   path.c_str(), util::Win32ErrorMessage(GetLastError()).c_str());
        return SPINDLE_ERR_IO;
    }
    json::Value root;
    std::string parse_error;
    if (!json::Parse(text, root, parse_error)) {
        error = "mapping JSON parse failed: " + parse_error;
        return SPINDLE_ERR_PARSE;
    }
    if (!root.IsObject()) {
        error = "mapping root must be an object";
        return SPINDLE_ERR_MAPPING;
    }
    if (root.GetInt("schemaVersion", -1) != kMappingSchemaVersion) {
        error = util::FormatString("unsupported mapping schemaVersion (expected %lld)",
                                   static_cast<long long>(kMappingSchemaVersion));
        return SPINDLE_ERR_MAPPING;
    }

    Mapping mapping;
    mapping.game_id = root.GetString("gameId");
    mapping.game_version = root.GetString("gameVersion");
    mapping.module = root.GetString("module");
    if (mapping.game_id != g_state.game_id || mapping.game_version != expected_game_version) {
        error = util::FormatString("mapping targets %s/%s but expected %s/%s",
                                   mapping.game_id.c_str(), mapping.game_version.c_str(),
                                   g_state.game_id.c_str(), expected_game_version.c_str());
        return SPINDLE_ERR_GAME_VERSION;
    }

    std::wstring actual_module = util::FileName(util::ModulePath(nullptr));
    if (!mapping.module.empty() && !util::EqualsNoCase(actual_module, util::Utf8ToWide(mapping.module))) {
        error = util::FormatString("mapping module '%s' does not match main module '%ls'",
                                   mapping.module.c_str(), actual_module.c_str());
        return SPINDLE_ERR_GAME_VERSION;
    }

    const json::Value* targets_value = root.Find("targets");
    if (targets_value == nullptr || !targets_value->IsArray()) {
        error = "mapping.targets must be an array";
        return SPINDLE_ERR_MAPPING;
    }
    for (const auto& item : targets_value->AsArray()) {
        if (!item.IsObject()) {
            error = "mapping target entry must be an object";
            return SPINDLE_ERR_MAPPING;
        }
        MappingTarget target;
        target.id = item.GetString("id");
        if (target.id.empty()) {
            error = "mapping target missing id";
            return SPINDLE_ERR_MAPPING;
        }
        const json::Value* aliases = item.Find("aliases");
        if (aliases != nullptr && aliases->IsArray()) {
            for (const auto& alias : aliases->AsArray()) {
                if (alias.IsString()) target.aliases.push_back(alias.AsString());
            }
        }
        if (item.Find("rva") != nullptr) {
            error = util::FormatString("target '%s' must not define a hardcoded rva; use scan.pattern",
                                       target.id.c_str());
            return SPINDLE_ERR_MAPPING;
        }
        const json::Value* scan_value = item.Find("scan");
        if (scan_value == nullptr || !scan_value->IsObject()) {
            error = util::FormatString("target '%s' requires a scan object with pattern", target.id.c_str());
            return SPINDLE_ERR_MAPPING;
        }
        const std::string pattern_text = scan_value->GetString("pattern");
        if (pattern_text.empty()) {
            error = util::FormatString("target '%s' scan.pattern is missing", target.id.c_str());
            return SPINDLE_ERR_MAPPING;
        }
        std::string pattern_error;
        if (!ParseScanPattern(pattern_text, target.scan, pattern_error)) {
            error = util::FormatString("target '%s' has invalid scan.pattern: %s",
                                       target.id.c_str(), pattern_error.c_str());
            return SPINDLE_ERR_MAPPING;
        }
        const std::string resolve = scan_value->GetString("resolve", "direct");
        if (resolve == "direct") {
            target.scan.resolve = ScanResolveMode::Direct;
        } else if (resolve == "rip") {
            target.scan.resolve = ScanResolveMode::RipRelative;
        } else {
            error = util::FormatString("target '%s' has unsupported scan.resolve '%s' (expected direct or rip)",
                                       target.id.c_str(), resolve.c_str());
            return SPINDLE_ERR_MAPPING;
        }
        const int64_t addend = scan_value->GetInt("addend", 0);
        if (addend < std::numeric_limits<int32_t>::min() || addend > std::numeric_limits<int32_t>::max()) {
            error = util::FormatString("target '%s' scan.addend is out of range", target.id.c_str());
            return SPINDLE_ERR_MAPPING;
        }
        target.scan.addend = static_cast<int32_t>(addend);
        if (target.scan.resolve == ScanResolveMode::RipRelative) {
            const json::Value* disp_value = scan_value->Find("dispOffset");
            const json::Value* instr_value = scan_value->Find("instrSize");
            if (disp_value == nullptr || !disp_value->IsInt() ||
                instr_value == nullptr || !instr_value->IsInt()) {
                error = util::FormatString("target '%s' scan.resolve 'rip' requires integer dispOffset and instrSize",
                                           target.id.c_str());
                return SPINDLE_ERR_MAPPING;
            }
            const int64_t disp_offset = disp_value->AsInt();
            const int64_t instr_size = instr_value->AsInt();
            if (disp_offset < 0 || instr_size <= 0 ||
                disp_offset + 4 > instr_size ||
                static_cast<uint64_t>(instr_size) > target.scan.bytes.size()) {
                error = util::FormatString("target '%s' has invalid RIP resolve fields (dispOffset=%lld, instrSize=%lld)",
                                           target.id.c_str(), static_cast<long long>(disp_offset),
                                           static_cast<long long>(instr_size));
                return SPINDLE_ERR_MAPPING;
            }
            target.scan.disp_offset = static_cast<uint32_t>(disp_offset);
            target.scan.instr_size = static_cast<uint32_t>(instr_size);
        }
        const json::Value* prologue = item.Find("prologue");
        if (prologue != nullptr && prologue->IsString()) {
            if (!ParsePrologue(prologue->AsString(), target.prologue)) {
                error = util::FormatString("target '%s' has invalid prologue", target.id.c_str());
                return SPINDLE_ERR_MAPPING;
            }
        }
        target.signature = item.GetString("signature");
        target.role = item.GetString("role");
        target.is_global = item.GetString("kind") == "global";
        std::string reserved = item.GetString("reserved");
        target.reserved_adapter = reserved == "adapter" || target.role == "frame_entry";
        mapping.targets.push_back(std::move(target));
    }

    std::vector<ExecutableSection> sections;
    uintptr_t image_end = 0;
    std::string section_error;
    if (!CollectExecutableSections(sections, image_end, section_error)) {
        error = "signature scan setup failed: " + section_error;
        return SPINDLE_ERR_MAPPING;
    }
    PreparePatternRareBytes(sections, mapping.targets);
    const std::vector<ScanMatchResult> scan_results = ScanAllTargetsParallel(sections, mapping.targets);
    size_t prologue_verified = 0;
    for (size_t i = 0; i < mapping.targets.size(); ++i) {
        auto& target = mapping.targets[i];
        std::string detail;
        const int32_t status = FinalizeResolvedTarget(target, scan_results[i], image_end, detail);
        if (status != SPINDLE_OK) {
            error = util::FormatString("target '%s': %s", target.id.c_str(), detail.c_str());
            return status;
        }
        RuntimeLog(SPINDLE_LOG_INFO,
                   "signature resolved: target='%s' address=0x%llX rva=0x%llX pattern=%zu bytes",
                   target.id.c_str(), static_cast<unsigned long long>(target.resolved_address),
                   static_cast<unsigned long long>(target.resolved_address - g_state.main_base),
                   target.scan.bytes.size());
        if (!target.prologue.empty()) {
            if (!ValidateTargetBytes(target, detail)) {
                error = util::FormatString("target '%s': %s", target.id.c_str(), detail.c_str());
                return SPINDLE_ERR_PROLOGUE;
            }
            target.validated = true;
            ++prologue_verified;
        }
    }

    g_state.mapping = std::move(mapping);
    g_state.mapping.loaded = true;
    RuntimeLog(SPINDLE_LOG_INFO,
               "mapping loaded: %s (%zu targets resolved by signature scan, %zu prologues verified)",
               util::WideToUtf8(path).c_str(), g_state.mapping.targets.size(), prologue_verified);
    return SPINDLE_OK;
}

int32_t ResolveSymbol(const char* symbol_id, uintptr_t* out_address, const char** out_signature) {
    if (symbol_id == nullptr || out_address == nullptr) return SPINDLE_ERR_INVALID_ARGUMENT;
    if (g_state.mapping.loaded) {
        const MappingTarget* target = g_state.mapping.Find(symbol_id);
        if (target != nullptr && target->has_address) {
            *out_address = target->resolved_address;
            if (out_signature != nullptr) {
                *out_signature = target->signature.empty() ? "" : target->signature.c_str();
            }
            return SPINDLE_OK;
        }
    }
    if (g_state.symbol_map && g_state.symbol_map->loaded()) {
        std::string detail;
        const int32_t status = g_state.symbol_map->Resolve(symbol_id, out_address, out_signature, &detail);
        if (status == SPINDLE_ERR_CONFLICT) {
            RuntimeLog(SPINDLE_LOG_WARN, "symbol resolution ambiguous for '%s': %s",
                       symbol_id, detail.c_str());
        }
        return status;
    }
    return SPINDLE_ERR_NOT_FOUND;
}

int32_t ValidateTarget(const char* target_id) {
    if (target_id == nullptr) return SPINDLE_ERR_INVALID_ARGUMENT;
    if (!g_state.mapping.loaded) return SPINDLE_ERR_NOT_FOUND;
    const MappingTarget* target = g_state.mapping.Find(target_id);
    if (target == nullptr) return SPINDLE_ERR_NOT_FOUND;
    if (!target->has_address) return SPINDLE_ERR_MAPPING;
    if (target->prologue.empty() || target->validated) return SPINDLE_OK;
    std::string detail;
    if (!ValidateTargetBytes(*target, detail)) {
        RuntimeLog(SPINDLE_LOG_ERROR, "target validation failed for '%s': %s", target->id.c_str(), detail.c_str());
        return SPINDLE_ERR_PROLOGUE;
    }
    const_cast<MappingTarget*>(target)->validated = true;
    return SPINDLE_OK;
}

void* CreateJumpStub(void* target) {
    auto* memory = static_cast<uint8_t*>(VirtualAlloc(nullptr, 64, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE));
    if (memory == nullptr) return nullptr;
    const uint8_t code[8] = {0xFF, 0x25, 0x02, 0x00, 0x00, 0x00, 0x90, 0x90};
    std::memcpy(memory, code, sizeof(code));
    auto* slot = reinterpret_cast<volatile LONG64*>(memory + 8);
    InterlockedExchange64(slot, static_cast<LONG64>(reinterpret_cast<uintptr_t>(target)));
    FlushInstructionCache(GetCurrentProcess(), memory, 16);
    return memory;
}

void UpdateJumpStub(void* stub, void* target) {
    if (stub == nullptr) return;
    auto* slot = reinterpret_cast<volatile LONG64*>(static_cast<uint8_t*>(stub) + 8);
    InterlockedExchange64(slot, static_cast<LONG64>(reinterpret_cast<uintptr_t>(target)));
}

void RebuildHookChainLocked(PhysicalHook& physical) {
    std::vector<HookNode*> active;
    for (auto& node : physical.nodes) {
        if (node.enabled) active.push_back(&node);
    }
    std::sort(active.begin(), active.end(), [](const HookNode* a, const HookNode* b) {
        if (a->priority != b->priority) return a->priority > b->priority;
        return a->order < b->order;
    });

    for (auto& node : physical.nodes) {
        UpdateJumpStub(node.original_stub, physical.trampoline);
    }
    for (size_t i = 0; i < active.size(); ++i) {
        void* next = (i + 1 < active.size()) ? active[i + 1]->detour : physical.trampoline;
        UpdateJumpStub(active[i]->original_stub, next);
    }
    void* head = active.empty() ? physical.trampoline : active.front()->detour;
    UpdateJumpStub(physical.head_stub, head);
    FlushInstructionCache(GetCurrentProcess(), physical.head_stub, 16);
}

bool EnsureMinHookInitialized() {
    std::lock_guard<std::mutex> lock(g_minhook_init_mutex);
    if (g_minhook_initialized.load(std::memory_order_acquire)) return true;
    const MH_STATUS status = MH_Initialize();
    if (status != MH_OK && status != MH_ERROR_ALREADY_INITIALIZED) {
        RuntimeLog(SPINDLE_LOG_ERROR, "MinHook initialize failed: %s", MH_StatusToString(status));
        return false;
    }
    g_minhook_initialized.store(true, std::memory_order_release);
    return true;
}

int32_t HookAttachInternal(const char* target_id, void* detour, void** out_original,
                           const SpindleHookOptions* options, SpindleHookHandle* out_handle,
                           bool adapter_owned);

bool ValidateHookOptions(const SpindleHookOptions* options) {
    return options == nullptr || options->struct_size >= sizeof(SpindleHookOptions);
}

bool ComputeResumeOffset(uintptr_t target, size_t* out_size) {
    if (out_size == nullptr) return false;
    size_t total = 0;
    while (total < 5) {
        hde64s hs{};
        const unsigned len = hde64_disasm(reinterpret_cast<const void*>(target + total), &hs);
        if (len == 0 || (hs.flags & F_ERROR) || total + len > 32) return false;
        total += len;
    }
    *out_size = total;
    return true;
}

/* Remove a just-created physical hook during an attachment rollback. Memory is
   released only after MinHook reports that the target entry was restored. */
bool DestroyPhysicalHookEntryLocked(std::map<uintptr_t, PhysicalHook>::iterator it) {
    PhysicalHook& physical = it->second;
    MH_STATUS status = MH_DisableHook(reinterpret_cast<LPVOID>(physical.target));
    if (status != MH_OK && status != MH_ERROR_DISABLED && status != MH_ERROR_NOT_CREATED) {
        RuntimeLog(SPINDLE_LOG_ERROR, "MH_DisableHook rollback failed for '%s' at 0x%llX: %s",
                   physical.label.c_str(), static_cast<unsigned long long>(physical.target),
                   MH_StatusToString(status));
        return false;
    }
    status = MH_RemoveHook(reinterpret_cast<LPVOID>(physical.target));
    if (status != MH_OK && status != MH_ERROR_NOT_CREATED) {
        RuntimeLog(SPINDLE_LOG_ERROR, "MH_RemoveHook rollback failed for '%s' at 0x%llX: %s",
                   physical.label.c_str(), static_cast<unsigned long long>(physical.target),
                   MH_StatusToString(status));
        return false;
    }
    if (physical.head_stub != nullptr) VirtualFree(physical.head_stub, 0, MEM_RELEASE);
    for (auto& node : physical.nodes) {
        if (node.original_stub != nullptr) VirtualFree(node.original_stub, 0, MEM_RELEASE);
        if (node.context_thunk != nullptr) VirtualFree(node.context_thunk, 0, MEM_RELEASE);
    }
    g_physical_hooks.erase(it);
    return true;
}

void* CreateContextThunk(uintptr_t rip, uintptr_t resume, uintptr_t original, uintptr_t callback) {
    ContextThunkBuilder builder;
    const std::vector<uint8_t> code = builder.Build(rip, resume, original, callback);
    if (code.empty()) return nullptr;
    void* memory = VirtualAlloc(nullptr, code.size(), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (memory == nullptr) return nullptr;
    std::memcpy(memory, code.data(), code.size());
    FlushInstructionCache(GetCurrentProcess(), memory, code.size());
    DWORD old_protect = 0;
    if (!VirtualProtect(memory, code.size(), PAGE_EXECUTE_READ, &old_protect)) {
        VirtualFree(memory, 0, MEM_RELEASE);
        return nullptr;
    }
    return memory;
}

/* Shared physical-hook and logical-node attachment path for mapping targets,
   raw instruction targets and imported API exports. */
int32_t AttachHookCommon(const char* log_target, uintptr_t target_address,
                         const MappingTarget* mapping_target,
                         void* detour, void** out_original,
                         const SpindleHookOptions* options,
                         SpindleHookHandle* out_handle,
                         bool adapter_owned, bool context_abi,
                         SpindleInstructionHookCallback context_callback) {
    if (log_target == nullptr || target_address == 0 || out_handle == nullptr) {
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }
    if (context_abi) {
        if (context_callback == nullptr) return SPINDLE_ERR_INVALID_ARGUMENT;
    } else if (detour == nullptr || out_original == nullptr) {
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }
    if (!ValidateHookOptions(options)) return SPINDLE_ERR_INVALID_ARGUMENT;
    const int32_t priority = options != nullptr ? options->priority : 0;
    const bool enable_now = options == nullptr ? true : ((options->flags & SPINDLE_HOOK_FLAG_ENABLE_NOW) != 0);

    std::lock_guard<std::mutex> lock(g_hook_mutex);
    auto existing = g_physical_hooks.find(target_address);
    const bool created_physical = existing == g_physical_hooks.end();
    if (!created_physical) {
        if (existing->second.uses_context != context_abi) {
            RuntimeLog(SPINDLE_LOG_WARN,
                       "hook rejected: target '%s' is already hooked with a different calling convention",
                       log_target);
            return SPINDLE_ERR_CONFLICT;
        }
    } else {
        if (mapping_target != nullptr && !mapping_target->validated) {
            std::string detail;
            if (!ValidateTargetBytes(*mapping_target, detail)) {
                RuntimeLog(SPINDLE_LOG_ERROR, "hook prologue validation failed for '%s': %s",
                           mapping_target->id.c_str(), detail.c_str());
                return SPINDLE_ERR_PROLOGUE;
            }
            const_cast<MappingTarget*>(mapping_target)->validated = true;
        }
        if (!EnsureMinHookInitialized()) return SPINDLE_ERR_HOOK;

        PhysicalHook physical;
        physical.target = target_address;
        physical.label = log_target;
        physical.uses_context = context_abi;
        if (context_abi) {
            // Decode the original prologue before MinHook overwrites it with
            // the entry jump; the length is needed for ctx->resume_address.
            if (!ComputeResumeOffset(target_address, &physical.resume_size)) {
                RuntimeLog(SPINDLE_LOG_ERROR,
                           "instruction hook rejected for '%s': could not decode instruction length at 0x%llX",
                           log_target, static_cast<unsigned long long>(target_address));
                return SPINDLE_ERR_HOOK;
            }
        }
        physical.head_stub = CreateJumpStub(nullptr);
        if (physical.head_stub == nullptr) {
            RuntimeLog(SPINDLE_LOG_ERROR, "failed to allocate hook entry stub for '%s'", log_target);
            return SPINDLE_ERR_HOOK;
        }
        MH_STATUS status = MH_CreateHook(reinterpret_cast<LPVOID>(target_address), physical.head_stub,
                                         &physical.trampoline);
        if (status != MH_OK) {
            VirtualFree(physical.head_stub, 0, MEM_RELEASE);
            RuntimeLog(SPINDLE_LOG_ERROR, "MH_CreateHook failed for '%s' at 0x%llX: %s",
                       log_target, static_cast<unsigned long long>(target_address), MH_StatusToString(status));
            return SPINDLE_ERR_HOOK;
        }
        UpdateJumpStub(physical.head_stub, physical.trampoline);
        if (g_defer_hook_enable) {
            status = MH_QueueEnableHook(reinterpret_cast<LPVOID>(target_address));
            if (status != MH_OK) {
                const MH_STATUS remove_status = MH_RemoveHook(reinterpret_cast<LPVOID>(target_address));
                if (remove_status == MH_OK) {
                    VirtualFree(physical.head_stub, 0, MEM_RELEASE);
                } else {
                    RuntimeLog(SPINDLE_LOG_ERROR, "MH_RemoveHook cleanup after QueueEnableHook failure failed for '%s': %s",
                               log_target, MH_StatusToString(remove_status));
                }
                RuntimeLog(SPINDLE_LOG_ERROR, "MH_QueueEnableHook failed for '%s' at 0x%llX: %s",
                           log_target, static_cast<unsigned long long>(target_address), MH_StatusToString(status));
                return SPINDLE_ERR_HOOK;
            }
            physical.pending_enable = true;
        } else {
            status = MH_EnableHook(reinterpret_cast<LPVOID>(target_address));
            if (status != MH_OK) {
                const MH_STATUS remove_status = MH_RemoveHook(reinterpret_cast<LPVOID>(target_address));
                if (remove_status == MH_OK) {
                    VirtualFree(physical.head_stub, 0, MEM_RELEASE);
                } else {
                    RuntimeLog(SPINDLE_LOG_ERROR, "MH_RemoveHook cleanup after EnableHook failure failed for '%s': %s",
                               log_target, MH_StatusToString(remove_status));
                }
                RuntimeLog(SPINDLE_LOG_ERROR, "MH_EnableHook failed for '%s' at 0x%llX: %s",
                           log_target, static_cast<unsigned long long>(target_address), MH_StatusToString(status));
                return SPINDLE_ERR_HOOK;
            }
        }
        existing = g_physical_hooks.emplace(target_address, std::move(physical)).first;
    }

    PhysicalHook& physical = existing->second;
    HookNode node;
    node.handle = g_next_hook_handle++;
    node.target = target_address;
    node.original_stub = CreateJumpStub(physical.trampoline);
    if (node.original_stub == nullptr) {
        RuntimeLog(SPINDLE_LOG_ERROR, "failed to allocate original stub for '%s'", log_target);
        if (created_physical) DestroyPhysicalHookEntryLocked(existing);
        return SPINDLE_ERR_HOOK;
    }
    node.priority = priority;
    node.order = g_next_hook_order++;
    node.enabled = enable_now;
    node.adapter_owned = adapter_owned;
    node.uses_context = context_abi;
    if (context_abi) {
        const size_t resume_offset = physical.resume_size;
        if (resume_offset == 0) {
            VirtualFree(node.original_stub, 0, MEM_RELEASE);
            if (created_physical) DestroyPhysicalHookEntryLocked(existing);
            RuntimeLog(SPINDLE_LOG_ERROR, "instruction hook rejected for '%s': missing resume offset",
                       log_target);
            return SPINDLE_ERR_HOOK;
        }
        node.detour = CreateContextThunk(target_address, target_address + resume_offset,
                                         reinterpret_cast<uintptr_t>(node.original_stub),
                                         reinterpret_cast<uintptr_t>(context_callback));
        if (node.detour == nullptr) {
            VirtualFree(node.original_stub, 0, MEM_RELEASE);
            if (created_physical) DestroyPhysicalHookEntryLocked(existing);
            RuntimeLog(SPINDLE_LOG_ERROR, "failed to allocate instruction hook thunk for '%s'", log_target);
            return SPINDLE_ERR_HOOK;
        }
        node.context_thunk = node.detour;
        *out_handle = node.handle;
    } else {
        node.detour = detour;
        *out_original = node.original_stub;
        *out_handle = node.handle;
    }
    physical.nodes.push_back(node);
    RebuildHookChainLocked(physical);
    if (context_abi) {
        RuntimeLog(SPINDLE_LOG_INFO,
                   "hook attached: target='%s' address=0x%llX handle=%llu priority=%d enabled=%d%s kind=instruction",
                   log_target, static_cast<unsigned long long>(target_address),
                   static_cast<unsigned long long>(node.handle), node.priority, enable_now ? 1 : 0,
                   adapter_owned ? " owner=adapter" : " owner=mod");
    } else {
        RuntimeLog(SPINDLE_LOG_INFO, "hook attached: target='%s' address=0x%llX handle=%llu priority=%d enabled=%d%s",
                   log_target, static_cast<unsigned long long>(target_address),
                   static_cast<unsigned long long>(node.handle), node.priority, enable_now ? 1 : 0,
                   adapter_owned ? " owner=adapter" : " owner=mod");
    }
    return SPINDLE_OK;
}

int32_t HookAttachInternal(const char* target_id, void* detour, void** out_original,
                           const SpindleHookOptions* options, SpindleHookHandle* out_handle,
                           bool adapter_owned) {
    if (target_id == nullptr || detour == nullptr || out_original == nullptr || out_handle == nullptr) {
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }
    if (!g_state.mapping.loaded) return SPINDLE_ERR_NOT_FOUND;
    const MappingTarget* target = g_state.mapping.Find(target_id);
    if (target == nullptr || !target->has_address) return SPINDLE_ERR_NOT_FOUND;
    if (!adapter_owned && target->reserved_adapter) {
        RuntimeLog(SPINDLE_LOG_WARN, "mod hook rejected: target '%s' is reserved for the adapter", target->id.c_str());
        return SPINDLE_ERR_CONFLICT;
    }
    if (target->prologue.empty()) {
        RuntimeLog(SPINDLE_LOG_ERROR, "hook rejected: target '%s' has no prologue metadata", target->id.c_str());
        return SPINDLE_ERR_PROLOGUE;
    }
    return AttachHookCommon(target->id.c_str(), target->resolved_address, target, detour, out_original,
                            options, out_handle, adapter_owned, false, nullptr);
}

int32_t HookAttachInstructionInternal(const char* target_id, SpindleInstructionHookCallback callback,
                                      const SpindleHookOptions* options, SpindleHookHandle* out_handle,
                                      bool adapter_owned) {
    if (target_id == nullptr || callback == nullptr || out_handle == nullptr) {
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }
    if (!g_state.mapping.loaded) return SPINDLE_ERR_NOT_FOUND;
    const MappingTarget* target = g_state.mapping.Find(target_id);
    if (target == nullptr || !target->has_address) return SPINDLE_ERR_NOT_FOUND;
    if (!adapter_owned && target->reserved_adapter) {
        RuntimeLog(SPINDLE_LOG_WARN, "mod instruction hook rejected: target '%s' is reserved for the adapter",
                   target->id.c_str());
        return SPINDLE_ERR_CONFLICT;
    }
    if (target->prologue.empty()) {
        RuntimeLog(SPINDLE_LOG_ERROR, "instruction hook rejected: target '%s' has no prologue metadata",
                   target->id.c_str());
        return SPINDLE_ERR_PROLOGUE;
    }
    return AttachHookCommon(target->id.c_str(), target->resolved_address, target, nullptr, nullptr,
                            options, out_handle, adapter_owned, true, callback);
}

int32_t HookAttachApiInternal(const char* module_name, const char* function_name,
                              void* detour, void** out_original,
                              const SpindleHookOptions* options, SpindleHookHandle* out_handle,
                              bool adapter_owned) {
    if (module_name == nullptr || module_name[0] == '\0' || function_name == nullptr ||
        function_name[0] == '\0' || detour == nullptr || out_original == nullptr || out_handle == nullptr) {
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }
    const std::wstring module_wide = util::Utf8ToWide(module_name);
    HMODULE module = GetModuleHandleW(module_wide.c_str());
    if (module == nullptr) {
        RuntimeLog(SPINDLE_LOG_WARN, "api hook rejected: module '%s' is not loaded", module_name);
        return SPINDLE_ERR_NOT_FOUND;
    }
    FARPROC address = GetProcAddress(module, function_name);
    if (address == nullptr) {
        RuntimeLog(SPINDLE_LOG_WARN, "api hook rejected: export '%s!%s' was not found", module_name, function_name);
        return SPINDLE_ERR_NOT_FOUND;
    }
    const std::string label = util::FormatString("api:%s!%s", module_name, function_name);
    return AttachHookCommon(label.c_str(), reinterpret_cast<uintptr_t>(address), nullptr, detour, out_original,
                            options, out_handle, adapter_owned, false, nullptr);
}

HookNode* FindNodeLocked(SpindleHookHandle handle, PhysicalHook** out_physical = nullptr) {
    for (auto& pair : g_physical_hooks) {
        for (auto& node : pair.second.nodes) {
            if (node.handle == handle) {
                if (out_physical != nullptr) *out_physical = &pair.second;
                return &node;
            }
        }
    }
    return nullptr;
}

int32_t HookEnable(SpindleHookHandle handle) {
    std::lock_guard<std::mutex> lock(g_hook_mutex);
    PhysicalHook* physical = nullptr;
    HookNode* node = FindNodeLocked(handle, &physical);
    if (node == nullptr) return SPINDLE_ERR_NOT_FOUND;
    node->enabled = true;
    RebuildHookChainLocked(*physical);
    return SPINDLE_OK;
}

int32_t HookDisable(SpindleHookHandle handle) {
    std::lock_guard<std::mutex> lock(g_hook_mutex);
    PhysicalHook* physical = nullptr;
    HookNode* node = FindNodeLocked(handle, &physical);
    if (node == nullptr) return SPINDLE_ERR_NOT_FOUND;
    node->enabled = false;
    RebuildHookChainLocked(*physical);
    return SPINDLE_OK;
}

int32_t HookRemove(SpindleHookHandle handle) {
    std::lock_guard<std::mutex> lock(g_hook_mutex);
    for (auto it = g_physical_hooks.begin(); it != g_physical_hooks.end(); ++it) {
        PhysicalHook& physical = it->second;
        for (auto node_it = physical.nodes.begin(); node_it != physical.nodes.end(); ++node_it) {
            if (node_it->handle != handle) continue;
            // Defer freeing code that a concurrent caller may still be inside
            // (entry thunk, callback return stub, or original jump stub).
            if (node_it->original_stub != nullptr) g_retired_stubs.push_back(node_it->original_stub);
            if (node_it->context_thunk != nullptr) g_retired_stubs.push_back(node_it->context_thunk);
            physical.nodes.erase(node_it);
            // Rebuild publishes head_stub -> trampoline when no nodes remain;
            // the physical hook and its trampoline stay installed until shutdown.
            RebuildHookChainLocked(physical);
            return SPINDLE_OK;
        }
    }
    return SPINDLE_ERR_NOT_FOUND;
}

int32_t CommitDeferredHooks(std::string& error) {
    std::lock_guard<std::mutex> lock(g_hook_mutex);
    g_defer_hook_enable = false;
    size_t pending_count = 0;
    for (const auto& pair : g_physical_hooks) {
        if (pair.second.pending_enable) ++pending_count;
    }
    if (pending_count == 0) return SPINDLE_OK;
    const MH_STATUS status = MH_ApplyQueued();
    if (status != MH_OK) {
        error = util::FormatString("MH_ApplyQueued failed for %zu hook(s): %s",
                                   pending_count, MH_StatusToString(status));
        RuntimeLog(SPINDLE_LOG_ERROR, "%s", error.c_str());
        return SPINDLE_ERR_HOOK;
    }
    for (auto& pair : g_physical_hooks) {
        pair.second.pending_enable = false;
    }
    RuntimeLog(SPINDLE_LOG_INFO, "batch enabled %zu physical hook(s) via MH_ApplyQueued", pending_count);
    return SPINDLE_OK;
}

void ShutdownAllHooks() {
    std::lock_guard<std::mutex> lock(g_hook_mutex);
    g_defer_hook_enable = false;
    if (!g_physical_hooks.empty() && g_minhook_initialized.load(std::memory_order_acquire)) {
        const MH_STATUS batch_disable = MH_DisableHook(MH_ALL_HOOKS);
        if (batch_disable != MH_OK && batch_disable != MH_ERROR_DISABLED &&
            batch_disable != MH_ERROR_NOT_CREATED) {
            RuntimeLog(SPINDLE_LOG_WARN, "shutdown: batch MH_DisableHook(MH_ALL_HOOKS) returned %s",
                       MH_StatusToString(batch_disable));
        }
    }
    bool all_removed = true;
    for (auto& pair : g_physical_hooks) {
        PhysicalHook& physical = pair.second;
        const MH_STATUS remove_status = MH_RemoveHook(reinterpret_cast<LPVOID>(physical.target));
        if (remove_status != MH_OK && remove_status != MH_ERROR_NOT_CREATED) {
            RuntimeLog(SPINDLE_LOG_ERROR, "shutdown: MH_RemoveHook failed for '%s' at 0x%llX: %s",
                       physical.label.c_str(), static_cast<unsigned long long>(physical.target),
                       MH_StatusToString(remove_status));
            all_removed = false;
            continue;
        }
        if (physical.head_stub != nullptr) VirtualFree(physical.head_stub, 0, MEM_RELEASE);
        physical.head_stub = nullptr;
        for (auto& node : physical.nodes) {
            if (node.original_stub != nullptr) VirtualFree(node.original_stub, 0, MEM_RELEASE);
            if (node.context_thunk != nullptr) VirtualFree(node.context_thunk, 0, MEM_RELEASE);
        }
        physical.nodes.clear();
    }
    if (!all_removed) {
        RuntimeLog(SPINDLE_LOG_ERROR,
                   "shutdown: one or more physical hooks could not be removed; retaining hook stubs and MinHook state");
        return;
    }
    g_physical_hooks.clear();
    for (void* stub : g_retired_stubs) {
        if (stub != nullptr) VirtualFree(stub, 0, MEM_RELEASE);
    }
    g_retired_stubs.clear();
    if (g_minhook_initialized.load(std::memory_order_acquire)) {
        const MH_STATUS status = MH_Uninitialize();
        if (status == MH_OK) {
            g_minhook_initialized.store(false, std::memory_order_release);
        } else {
            RuntimeLog(SPINDLE_LOG_ERROR, "shutdown: MH_Uninitialize failed: %s", MH_StatusToString(status));
        }
    }
}

int32_t EventEmit(const char* event_id, const void* payload, size_t payload_size) {
    if (event_id == nullptr) return SPINDLE_ERR_INVALID_ARGUMENT;
    if (std::strcmp(event_id, SPINDLE_EVENT_TOAST) == 0) {
        if (payload == nullptr || payload_size < sizeof(SpindleToastEvent)) {
            RuntimeLog(SPINDLE_LOG_WARN, "toast event rejected: payload too small (%zu bytes)", payload_size);
            return SPINDLE_ERR_INVALID_ARGUMENT;
        }
        const auto* toast = static_cast<const SpindleToastEvent*>(payload);
        if (toast->struct_size < sizeof(SpindleToastEvent) || toast->abi_version != SPINDLE_EVENT_ABI_VERSION) {
            RuntimeLog(SPINDLE_LOG_WARN, "toast event rejected: struct_size=%u abi_version=%u",
                       toast->struct_size, toast->abi_version);
            return SPINDLE_ERR_ABI;
        }
        overlay::ShowToast(toast->title, toast->message, toast->keycap, toast->severity, toast->duration_ms);
        return SPINDLE_OK;
    }
    if (std::strcmp(event_id, "genshin:frame_end") == 0) {
        // Main-thread frame tick: lets loader-owned game hooks (UID hiding)
        // apply pending UI toggles safely before this frame's UI rebuild.
        overlay::OnGameFrame();
    }
    if (std::strcmp(event_id, "genshin:game_ready") == 0) {
        overlay::OnGameReady();
    }
    std::vector<Subscription> snapshot;
    {
        std::lock_guard<std::mutex> lock(g_event_mutex);
        for (const auto& sub : g_subscriptions) {
            if (sub.event_id == event_id) snapshot.push_back(sub);
        }
    }
    std::sort(snapshot.begin(), snapshot.end(), [](const Subscription& a, const Subscription& b) {
        if (a.priority != b.priority) return a.priority > b.priority;
        return a.order < b.order;
    });
    for (const auto& sub : snapshot) {
        bool active = false;
        {
            std::lock_guard<std::mutex> lock(g_event_mutex);
            for (const auto& current : g_subscriptions) {
                if (current.id == sub.id) { active = true; break; }
            }
        }
        if (active && sub.callback != nullptr) {
            sub.callback(sub.context, event_id, payload, payload_size, sub.user);
        }
    }
    return SPINDLE_OK;
}

int32_t EventSubscribe(const SpindleModContext* context, const char* event_id,
                       SpindleEventCallback callback, void* user, int32_t priority,
                       SpindleSubscription* out_subscription) {
    if (context == nullptr || event_id == nullptr || event_id[0] == '\0' || callback == nullptr ||
        out_subscription == nullptr) {
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }
    std::lock_guard<std::mutex> lock(g_event_mutex);
    Subscription sub;
    sub.id = g_next_subscription++;
    sub.event_id = event_id;
    sub.callback = callback;
    sub.user = user;
    sub.priority = priority;
    sub.order = g_next_subscription_order++;
    sub.context = context;
    g_subscriptions.push_back(sub);
    *out_subscription = sub.id;
    RuntimeLog(SPINDLE_LOG_DEBUG, "event subscribed: '%s' subscription=%llu priority=%d",
               event_id, static_cast<unsigned long long>(sub.id), priority);
    return SPINDLE_OK;
}

int32_t EventUnsubscribe(SpindleSubscription subscription) {
    std::lock_guard<std::mutex> lock(g_event_mutex);
    for (auto it = g_subscriptions.begin(); it != g_subscriptions.end(); ++it) {
        if (it->id == subscription) {
            g_subscriptions.erase(it);
            return SPINDLE_OK;
        }
    }
    return SPINDLE_ERR_NOT_FOUND;
}

bool OverlayEnsureMinHookReady() {
    return EnsureMinHookInitialized();
}

bool OverlayResolveSymbol(const char* symbol, uintptr_t* out_address) {
    if (symbol == nullptr || out_address == nullptr) return false;
    return ResolveSymbol(symbol, out_address, nullptr) == SPINDLE_OK;
}

int32_t OverlayEmitEvent(const char* event_id, const void* payload, size_t payload_size) {
    return EventEmit(event_id, payload, payload_size);
}

void OverlayCollectMods(std::vector<overlay::ModSource>& out) {
    out.clear();
    out.reserve(g_state.mods.size());
    for (const auto& mod : g_state.mods) {
        overlay::ModSource source;
        source.id = mod->id;
        source.mod_dir = mod->mod_dir;
        source.config_dir = mod->config_dir;
        out.push_back(std::move(source));
    }
}

bool OverlayGetGameTargetFps(int32_t* out_value) {
    if (out_value == nullptr || g_state.adapter_id != "genshin" || g_state.adapter_mod_api == nullptr) return false;
    const auto* api = static_cast<const SpindleGenshinApi*>(g_state.adapter_mod_api);
    if (api->struct_size < sizeof(SpindleGenshinApi) ||
        api->abi_version != SPINDLE_GENSHIN_API_VERSION ||
        api->get_target_frame_rate == nullptr) {
        return false;
    }
    return api->get_target_frame_rate(out_value) == SPINDLE_OK;
}

void OverlayLog(int32_t level, const char* message) {
    if (message != nullptr) RuntimeLog(level, "%s", message);
}

void EnsureOverlayInitialized() {
    overlay::Host host;
    host.config_dir = g_state.config_dir;
    host.runtime_version = kRuntimeVersion;
    host.ensure_minhook = &OverlayEnsureMinHookReady;
    host.resolve_symbol = &OverlayResolveSymbol;
    host.event_emit = &OverlayEmitEvent;
    host.collect_mods = &OverlayCollectMods;
    host.get_game_target_fps = &OverlayGetGameTargetFps;
    host.log = &OverlayLog;
    if (!overlay::Initialize(host)) {
        RuntimeLog(SPINDLE_LOG_WARN, "loader overlay unavailable for this game/renderer; continuing without UI");
    }
}

void DispatchClient() {
    if (g_client_dispatched.exchange(true)) return;
    RuntimeLog(SPINDLE_LOG_INFO, "dispatching spindle_client to %zu loaded mod(s)", g_state.mods.size());
    for (auto& mod : g_state.mods) {
        if (mod->client_fn == nullptr) continue;
        RuntimeLog(SPINDLE_LOG_INFO, "spindle_client -> %s", mod->id.c_str());
        mod->client_fn(&mod->context);
    }
    EnsureOverlayInitialized();
}

ModRecord* FindModByContext(const SpindleModContext* context) {
    if (context == nullptr || context->id == nullptr ||
        context->struct_size < sizeof(SpindleModContext) ||
        context->abi_version != SPINDLE_MOD_ABI_VERSION ||
        context->api != &g_mod_api) {
        return nullptr;
    }
    auto it = g_state.mod_by_id.find(context->id);
    if (it == g_state.mod_by_id.end() || it->second == nullptr) return nullptr;
    // Pointer identity: only the context stored inside the loaded ModRecord
    // is trusted; a forged stack context with a copied id must be rejected.
    return context == &it->second->context ? it->second : nullptr;
}

void SPINDLE_CALL ApiLog(const SpindleModContext* context, int32_t level, const char* message) {
    const char* id = (context != nullptr && context->id != nullptr) ? context->id : "unknown";
    LogMessage(level, util::FormatString("[mod %s] %s", id, message != nullptr ? message : ""));
}

int32_t SPINDLE_CALL ApiResolveSymbol(const SpindleModContext* context, const char* symbol_id,
                                      uintptr_t* out_address, const char** out_signature) {
    (void)context;
    return ResolveSymbol(symbol_id, out_address, out_signature);
}

int32_t ValidateModHookContext(const SpindleModContext* context, const char* kind, const char* target) {
    ModRecord* mod = FindModByContext(context);
    const char* label = target != nullptr ? target : "(null)";
    if (mod == nullptr) {
        RuntimeLog(SPINDLE_LOG_WARN, "mod %s hook rejected: unknown mod context (target='%s')", kind, label);
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }
    if (mod->version_mismatch) {
        mod->blocked_hook_attempts.fetch_add(1, std::memory_order_relaxed);
        RuntimeLog(SPINDLE_LOG_ERROR,
                   "hook rejected: mod '%s' has an unsatisfied version constraint and may not hook game code (target='%s')",
                   mod->id.c_str(), label);
        return SPINDLE_ERR_DEPENDENCY;
    }
    return SPINDLE_OK;
}

int32_t SPINDLE_CALL ApiHookAttach(const SpindleModContext* context, const char* target_id, void* detour,
                                   void** out_original, const SpindleHookOptions* options,
                                   SpindleHookHandle* out_handle) {
    const int32_t auth = ValidateModHookContext(context, "function", target_id);
    if (auth != SPINDLE_OK) return auth;
    return HookAttachInternal(target_id, detour, out_original, options, out_handle, false);
}

int32_t SPINDLE_CALL ApiHookAttachInstruction(const SpindleModContext* context, const char* target_id,
                                              SpindleInstructionHookCallback callback,
                                              const SpindleHookOptions* options,
                                              SpindleHookHandle* out_handle) {
    const int32_t auth = ValidateModHookContext(context, "instruction", target_id);
    if (auth != SPINDLE_OK) return auth;
    return HookAttachInstructionInternal(target_id, callback, options, out_handle, false);
}

int32_t SPINDLE_CALL ApiHookAttachApi(const SpindleModContext* context, const char* module_name,
                                      const char* function_name, void* detour, void** out_original,
                                      const SpindleHookOptions* options, SpindleHookHandle* out_handle) {
    const char* label = function_name != nullptr ? function_name : "(null)";
    const int32_t auth = ValidateModHookContext(context, "api", label);
    if (auth != SPINDLE_OK) return auth;
    return HookAttachApiInternal(module_name, function_name, detour, out_original, options, out_handle, false);
}

int32_t SPINDLE_CALL ApiHookEnable(SpindleHookHandle handle) { return HookEnable(handle); }
int32_t SPINDLE_CALL ApiHookDisable(SpindleHookHandle handle) { return HookDisable(handle); }
int32_t SPINDLE_CALL ApiHookRemove(SpindleHookHandle handle) { return HookRemove(handle); }

int32_t SPINDLE_CALL ApiEventSubscribe(const SpindleModContext* context, const char* event_id,
                                       SpindleEventCallback callback, void* user, int32_t priority,
                                       SpindleSubscription* out_subscription) {
    return EventSubscribe(context, event_id, callback, user, priority, out_subscription);
}

int32_t SPINDLE_CALL ApiEventUnsubscribe(SpindleSubscription subscription) {
    return EventUnsubscribe(subscription);
}

int32_t SPINDLE_CALL ApiEventEmit(const SpindleModContext* context, const char* event_id,
                                  const void* payload, size_t payload_size) {
    (void)context;
    return EventEmit(event_id, payload, payload_size);
}

void* SPINDLE_CALL ApiModSymbol(const SpindleModContext* context, const char* mod_id, const char* export_name) {
    (void)context;
    if (mod_id == nullptr || export_name == nullptr) return nullptr;
    auto it = g_state.mod_by_id.find(mod_id);
    if (it == g_state.mod_by_id.end() || it->second == nullptr || it->second->module == nullptr) return nullptr;
    return reinterpret_cast<void*>(GetProcAddress(it->second->module, export_name));
}

void InitializeApiTables() {
    g_mod_api.struct_size = sizeof(SpindleApi);
    g_mod_api.abi_version = SPINDLE_MOD_ABI_VERSION;
    g_mod_api.log = &ApiLog;
    g_mod_api.resolve_symbol = &ApiResolveSymbol;
    g_mod_api.hook_attach = &ApiHookAttach;
    g_mod_api.hook_enable = &ApiHookEnable;
    g_mod_api.hook_disable = &ApiHookDisable;
    g_mod_api.hook_remove = &ApiHookRemove;
    g_mod_api.event_subscribe = &ApiEventSubscribe;
    g_mod_api.event_unsubscribe = &ApiEventUnsubscribe;
    g_mod_api.event_emit = &ApiEventEmit;
    g_mod_api.mod_symbol = &ApiModSymbol;
    g_mod_api.hook_attach_instruction = &ApiHookAttachInstruction;
    g_mod_api.hook_attach_api = &ApiHookAttachApi;

    g_services.struct_size = sizeof(SpindleRuntimeServices);
    g_services.abi_version = SPINDLE_RUNTIME_SERVICES_ABI_VERSION;
    g_services.log = [](int32_t level, const char* message) { LogMessage(level, message != nullptr ? message : ""); };
    g_services.resolve_symbol = &ResolveSymbol;
    g_services.validate_target = &ValidateTarget;
    g_services.hook_attach = [](const char* target_id, void* detour, void** out_original,
                                const SpindleHookOptions* options, SpindleHookHandle* out_handle) -> int32_t {
        return HookAttachInternal(target_id, detour, out_original, options, out_handle, true);
    };
    g_services.hook_enable = &HookEnable;
    g_services.hook_disable = &HookDisable;
    g_services.hook_remove = &HookRemove;
    g_services.event_emit = &EventEmit;
    g_services.dispatch_client = &DispatchClient;
    g_services.steady_time_nanos = []() -> uint64_t { return util::SteadyNanos(); };
    g_services_ready = true;
}

bool ParseVersion(const std::string& text, int out[3]) {
    out[0] = out[1] = out[2] = 0;
    if (text.empty()) return false;
    int count = 0;
    size_t pos = 0;
    while (pos < text.size() && count < 3) {
        if (text[pos] < '0' || text[pos] > '9') return false;
        int value = 0;
        while (pos < text.size() && text[pos] >= '0' && text[pos] <= '9') {
            value = value * 10 + (text[pos] - '0');
            if (value > 1000000) return false;
            ++pos;
        }
        out[count++] = value;
        if (pos < text.size()) {
            if (text[pos] != '.') return false;
            ++pos;
            if (pos == text.size()) return false;
        }
    }
    return count == 3 && pos == text.size();
}

std::string TrimAscii(const std::string& text) {
    size_t begin = 0;
    while (begin < text.size() && (text[begin] == ' ' || text[begin] == '\t')) ++begin;
    size_t end = text.size();
    while (end > begin && (text[end - 1] == ' ' || text[end - 1] == '\t')) --end;
    return text.substr(begin, end - begin);
}

int CompareVersion(const int a[3], const int b[3]) {
    for (int i = 0; i < 3; ++i) {
        if (a[i] < b[i]) return -1;
        if (a[i] > b[i]) return 1;
    }
    return 0;
}

bool MatchWildcard(const int actual[3], const std::string& pattern) {
    size_t pos = 0;
    for (int i = 0; i < 3; ++i) {
        if (pos >= pattern.size()) return true;
        size_t dot = pattern.find('.', pos);
        std::string part = pattern.substr(pos, dot == std::string::npos ? std::string::npos : dot - pos);
        if (part != "*") {
            int expected = 0;
            if (part.empty()) return false;
            for (char c : part) {
                if (c < '0' || c > '9') return false;
                expected = expected * 10 + (c - '0');
            }
            if (actual[i] != expected) return false;
        }
        if (dot == std::string::npos) return true;
        pos = dot + 1;
    }
    return pos >= pattern.size();
}

bool MatchSingleConstraint(const std::string& raw_version, const std::string& constraint) {
    std::string c = TrimAscii(constraint);
    if (c.empty() || c == "*") return true;
    auto op = [&](const char* prefix) -> bool {
        size_t n = std::strlen(prefix);
        return c.size() >= n && c.compare(0, n, prefix) == 0;
    };

    int actual[3];
    bool actual_valid = ParseVersion(raw_version, actual);
    if (!actual_valid) {
        if (c == "*") return true;
        if (!c.empty() && (c[0] == '=' || c[0] == '>')) return false;
        return c == raw_version;
    }

    if (c.find('*') != std::string::npos && c.find_first_of("<>=^~") == std::string::npos) {
        return MatchWildcard(actual, c);
    }

    if (op(">=") || op("<=") || op("==") || op(">") || op("<") || op("=")) {
        size_t prefix_len = 2;
        if (c[0] == '>' && c.size() >= 2 && c[1] == '=') prefix_len = 2;
        else if (c[0] == '<' && c.size() >= 2 && c[1] == '=') prefix_len = 2;
        else if (c.size() >= 2 && c[0] == '=' && c[1] == '=') prefix_len = 2;
        else prefix_len = 1;
        int required[3];
        if (!ParseVersion(TrimAscii(c.substr(prefix_len)), required)) return false;
        int cmp = CompareVersion(actual, required);
        if (c.rfind(">=", 0) == 0) return cmp >= 0;
        if (c.rfind("<=", 0) == 0) return cmp <= 0;
        if (c.rfind("==", 0) == 0) return cmp == 0;
        if (c[0] == '>') return cmp > 0;
        if (c[0] == '<') return cmp < 0;
        return cmp == 0;
    }
    if (c[0] == '^') {
        int base[3];
        if (!ParseVersion(c.substr(1), base)) return false;
        int upper[3] = {base[0] + 1, 0, 0};
        return CompareVersion(actual, base) >= 0 && CompareVersion(actual, upper) < 0;
    }
    if (c[0] == '~') {
        int base[3];
        if (!ParseVersion(c.substr(1), base)) return false;
        int upper[3] = {base[0], base[1] + 1, 0};
        return CompareVersion(actual, base) >= 0 && CompareVersion(actual, upper) < 0;
    }
    int required[3];
    if (!ParseVersion(c, required)) {
        return c == raw_version;
    }
    return CompareVersion(actual, required) == 0;
}

bool MatchConstraint(const std::string& raw_version, const std::string& constraint) {
    std::string current;
    for (char c : constraint) {
        if (c == ',') {
            if (!MatchSingleConstraint(raw_version, current)) return false;
            current.clear();
        } else {
            current.push_back(c);
        }
    }
    return MatchSingleConstraint(raw_version, current);
}

bool ReadManifestFile(const std::wstring& mod_dir, Manifest& out, std::string& error) {
    std::wstring manifest_path = util::JoinPath(mod_dir, L"spindle.mod.json");
    std::string text;
    if (!util::ReadTextFile(manifest_path, text, 1024 * 1024)) {
        error = util::FormatString("failed to read manifest %ls", manifest_path.c_str());
        return false;
    }
    json::Value root;
    std::string parse_error;
    if (!json::Parse(text, root, parse_error)) {
        error = util::FormatString("manifest parse error in %ls: %s", manifest_path.c_str(), parse_error.c_str());
        return false;
    }
    if (!root.IsObject()) {
        error = util::FormatString("manifest %ls is not an object", manifest_path.c_str());
        return false;
    }
    if (root.GetInt("schemaVersion", -1) != 1) {
        error = util::FormatString("manifest %ls has unsupported schemaVersion", manifest_path.c_str());
        return false;
    }
    out = Manifest{};
    out.dir = util::FullPath(mod_dir);
    out.manifest_path = util::WideToUtf8(manifest_path);
    out.id = root.GetString("id");
    out.version = root.GetString("version");
    out.entry = root.GetString("entry");
    if (out.id.empty() || out.version.empty() || out.entry.empty()) {
        error = util::FormatString("manifest %ls requires id, version and entry", manifest_path.c_str());
        return false;
    }
    if (out.id == "spindle" || out.id == g_state.game_id) {
        error = util::FormatString("manifest id '%s' is reserved", out.id.c_str());
        return false;
    }
    int entry_parts[3];
    if (!ParseVersion(out.version, entry_parts)) {
        error = util::FormatString("manifest '%s' has invalid semver '%s'", out.id.c_str(), out.version.c_str());
        return false;
    }

    std::wstring entry_wide = util::Utf8ToWide(out.entry);
    if (entry_wide.empty() || !util::IsPathInside(out.dir, util::JoinPath(out.dir, entry_wide))) {
        error = util::FormatString("manifest '%s' entry escapes its mod directory", out.id.c_str());
        return false;
    }
    out.dll_path = util::FullPath(util::JoinPath(out.dir, entry_wide));
    if (!util::IsPathInside(out.dir, out.dll_path) || !FileExists(out.dll_path)) {
        error = util::FormatString("manifest '%s' entry DLL not found: %ls", out.id.c_str(), out.dll_path.c_str());
        return false;
    }

    const json::Value* deps = root.Find("dependencies");
    if (deps != nullptr) {
        if (!deps->IsObject()) {
            error = util::FormatString("manifest '%s' dependencies must be an object", out.id.c_str());
            return false;
        }
        for (const auto& dep : deps->AsObject()) {
            if (!dep.second.IsString()) {
                error = util::FormatString("manifest '%s' dependency '%s' must be a string constraint",
                                           out.id.c_str(), dep.first.c_str());
                return false;
            }
            out.dependencies.emplace_back(dep.first, dep.second.AsString());
        }
    }
    return true;
}

int32_t LoadMods(std::string& error) {
    if (!DirectoryExists(g_state.mods_dir)) {
        RuntimeLog(SPINDLE_LOG_INFO, "mods directory does not exist, loading zero mods: %ls", g_state.mods_dir.c_str());
        return SPINDLE_OK;
    }

    std::vector<std::unique_ptr<Manifest>> manifests;
    std::error_code ec;
    std::filesystem::directory_iterator it(std::filesystem::path(g_state.mods_dir), ec);
    if (ec) {
        error = util::FormatString("cannot scan mods directory %ls: %s", g_state.mods_dir.c_str(), ec.message().c_str());
        return SPINDLE_ERR_IO;
    }
    std::vector<std::filesystem::path> dirs;
    for (const auto& entry : it) {
        if (entry.is_directory(ec)) dirs.push_back(entry.path());
    }
    std::sort(dirs.begin(), dirs.end(), [](const auto& a, const auto& b) { return a.filename().wstring() < b.filename().wstring(); });
    for (const auto& dir : dirs) {
        std::wstring manifest_path = util::JoinPath(dir.wstring(), L"spindle.mod.json");
        if (!FileExists(manifest_path)) continue;
        auto manifest = std::make_unique<Manifest>();
        std::string manifest_error;
        if (!ReadManifestFile(dir.wstring(), *manifest, manifest_error)) {
            error = manifest_error;
            return SPINDLE_ERR_MANIFEST;
        }
        manifests.push_back(std::move(manifest));
    }
    RuntimeLog(SPINDLE_LOG_INFO, "found %zu mod manifest(s) in %ls", manifests.size(), g_state.mods_dir.c_str());
    if (manifests.empty()) return SPINDLE_OK;

    std::map<std::string, size_t> by_id;
    for (size_t i = 0; i < manifests.size(); ++i) {
        auto inserted = by_id.emplace(manifests[i]->id, i);
        if (!inserted.second) {
            error = util::FormatString("duplicate mod id '%s'", manifests[i]->id.c_str());
            return SPINDLE_ERR_MANIFEST;
        }
    }

    for (size_t i = 0; i < manifests.size(); ++i) {
        for (const auto& dep : manifests[i]->dependencies) {
            const std::string& name = dep.first;
            const std::string& constraint = dep.second;
            if (name == "spindle") {
                if (!MatchConstraint(kRuntimeVersion, constraint)) {
                    manifests[i]->version_mismatch = true;
                    RuntimeLog(SPINDLE_LOG_WARN,
                               "mod version mismatch: mod '%s' requires spindle %s, runtime is %s; loading anyway (hook_attach disabled)",
                               manifests[i]->id.c_str(), constraint.c_str(), kRuntimeVersion);
                }
            } else if (name == g_state.game_id || name == g_state.adapter_id) {
                const std::string& game_ver = !g_state.adapter_game_version.empty() ? g_state.adapter_game_version : g_state.game_version;
                if (!MatchConstraint(game_ver, constraint)) {
                    manifests[i]->version_mismatch = true;
                    RuntimeLog(SPINDLE_LOG_WARN,
                               "mod version mismatch: mod '%s' requires %s %s, adapter is %s; loading anyway (hook_attach disabled)",
                               manifests[i]->id.c_str(), name.c_str(), constraint.c_str(), game_ver.c_str());
                }
            } else {
                auto found = by_id.find(name);
                if (found == by_id.end()) {
                    error = util::FormatString("mod '%s' depends on missing mod '%s'",
                                               manifests[i]->id.c_str(), name.c_str());
                    return SPINDLE_ERR_DEPENDENCY;
                }
                const std::string& dep_version = manifests[found->second]->version;
                if (!MatchConstraint(dep_version, constraint)) {
                    manifests[i]->version_mismatch = true;
                    RuntimeLog(SPINDLE_LOG_WARN,
                               "mod version mismatch: mod '%s' requires %s %s, found %s; loading anyway (hook_attach disabled)",
                               manifests[i]->id.c_str(), name.c_str(), constraint.c_str(), dep_version.c_str());
                }
                manifests[i]->mod_dependencies.push_back(name);
            }
        }
    }

    std::vector<size_t> sorted_indices(manifests.size());
    for (size_t i = 0; i < manifests.size(); ++i) sorted_indices[i] = i;
    std::sort(sorted_indices.begin(), sorted_indices.end(), [&](size_t a, size_t b) {
        return manifests[a]->id < manifests[b]->id;
    });
    std::vector<int> state(manifests.size(), 0);
    std::vector<size_t> order;
    std::function<bool(size_t)> visit = [&](size_t idx) -> bool {
        if (state[idx] == 2) return true;
        if (state[idx] == 1) {
            error = util::FormatString("dependency cycle involving mod '%s'", manifests[idx]->id.c_str());
            return false;
        }
        state[idx] = 1;
        for (const auto& dep_id : manifests[idx]->mod_dependencies) {
            if (!visit(by_id.at(dep_id))) return false;
        }
        state[idx] = 2;
        order.push_back(idx);
        return true;
    };
    for (size_t idx : sorted_indices) {
        if (!visit(idx)) return SPINDLE_ERR_DEPENDENCY;
    }

    for (size_t idx : order) {
        Manifest& manifest = *manifests[idx];
        auto record = std::make_unique<ModRecord>();
        record->id = manifest.id;
        record->version = manifest.version;
        record->mod_dir = manifest.dir;
        record->config_dir = util::JoinPath(util::JoinPath(g_state.config_dir, L"mods"), util::Utf8ToWide(manifest.id));
        record->dll_path = manifest.dll_path;
        record->version_mismatch = manifest.version_mismatch;
        util::EnsureDirectory(record->config_dir);

        HMODULE module = LoadLibraryExW(record->dll_path.c_str(), nullptr, LOAD_WITH_ALTERED_SEARCH_PATH);
        if (module == nullptr) {
            error = util::FormatString("LoadLibraryExW failed for mod '%s' (%ls): %s",
                                       record->id.c_str(), record->dll_path.c_str(),
                                       util::Win32ErrorMessage(GetLastError()).c_str());
            return SPINDLE_ERR_IO;
        }
        record->module = module;
        record->main_fn = reinterpret_cast<SpindleModEntrypointFn>(GetProcAddress(module, "spindle_main"));
        record->client_fn = reinterpret_cast<SpindleModEntrypointFn>(GetProcAddress(module, "spindle_client"));
        if (record->main_fn == nullptr) {
            FreeLibrary(module);
            error = util::FormatString("mod '%s' does not export spindle_main", record->id.c_str());
            return SPINDLE_ERR_NOT_FOUND;
        }

        record->context.struct_size = sizeof(SpindleModContext);
        record->context.abi_version = SPINDLE_MOD_ABI_VERSION;
        record->context.id = record->id.c_str();
        record->context.version = record->version.c_str();
        record->context.mod_dir = record->mod_dir.c_str();
        record->context.config_dir = record->config_dir.c_str();
        record->context.api = &g_mod_api;
        record->context.adapter_api = g_state.adapter_mod_api;

        ModRecord* raw_record = record.get();
        g_state.mod_by_id.emplace(raw_record->id, raw_record);
        g_state.mods.push_back(std::move(record));
        RuntimeLog(SPINDLE_LOG_INFO, "mod loaded: id=%s version=%s order=%zu dll=%ls%s",
                   raw_record->id.c_str(), raw_record->version.c_str(), g_state.mods.size(),
                   raw_record->dll_path.c_str(),
                   raw_record->version_mismatch ? " (version mismatch; hook_attach disabled)" : "");
        raw_record->main_called = true;
        raw_record->main_fn(&raw_record->context);
        RuntimeLog(SPINDLE_LOG_DEBUG, "spindle_main returned: %s", raw_record->id.c_str());
        const uint32_t blocked_attempts = raw_record->blocked_hook_attempts.load(std::memory_order_relaxed);
        if (blocked_attempts != 0) {
            error = util::FormatString(
                "mod '%s' has an unsatisfied version constraint and attempted hook_attach %u time(s); refusing to continue",
                raw_record->id.c_str(), static_cast<unsigned>(blocked_attempts));
            RuntimeLog(SPINDLE_LOG_ERROR, "%s", error.c_str());
            return SPINDLE_ERR_DEPENDENCY;
        }
    }
    return SPINDLE_OK;
}

void UnloadAllMods() {
    for (auto it = g_state.mods.rbegin(); it != g_state.mods.rend(); ++it) {
        ModRecord* mod = it->get();
        if (mod == nullptr) continue;
        if (mod->module != nullptr) {
            RuntimeLog(SPINDLE_LOG_INFO, "unloading mod: %s", mod->id.c_str());
            FreeLibrary(mod->module);
            mod->module = nullptr;
        }
    }
    g_state.mods.clear();
    g_state.mod_by_id.clear();
    g_client_dispatched.store(false);
}

int32_t LoadAdapter(std::string& error) {
    std::wstring path = FindAdapterPath();
    RuntimeLog(SPINDLE_LOG_INFO, "loading adapter: %ls", path.c_str());
    HMODULE module = LoadLibraryExW(path.c_str(), nullptr, LOAD_WITH_ALTERED_SEARCH_PATH);
    if (module == nullptr) {
        error = util::FormatString("failed to load adapter %ls: %s", path.c_str(),
                                   util::Win32ErrorMessage(GetLastError()).c_str());
        return SPINDLE_ERR_IO;
    }
    auto get_info = reinterpret_cast<AdapterGetInfoFn>(GetProcAddress(module, SPINDLE_ADAPTER_INFO_EXPORT));
    auto initialize = reinterpret_cast<AdapterInitializeFn>(GetProcAddress(module, SPINDLE_ADAPTER_INIT_EXPORT));
    auto shutdown = reinterpret_cast<AdapterShutdownFn>(GetProcAddress(module, SPINDLE_ADAPTER_SHUTDOWN_EXPORT));
    auto get_mod_api = reinterpret_cast<AdapterGetModApiFn>(GetProcAddress(module, SPINDLE_ADAPTER_MOD_API_EXPORT));
    if (get_info == nullptr || initialize == nullptr) {
        FreeLibrary(module);
        error = util::FormatString("adapter %ls is missing required exports", path.c_str());
        return SPINDLE_ERR_ABI;
    }

    SpindleAdapterInfo info{};
    info.struct_size = sizeof(SpindleAdapterInfo);
    info.abi_version = SPINDLE_ADAPTER_ABI_VERSION;
    int32_t status = get_info(&info);
    if (status != SPINDLE_OK) {
        FreeLibrary(module);
        error = util::FormatString("SpindleAdapterGetInfo failed: %d", status);
        return status != 0 ? status : SPINDLE_ERR_ABI;
    }
    if (info.abi_version != SPINDLE_ADAPTER_ABI_VERSION || info.id == nullptr || info.game_version == nullptr) {
        FreeLibrary(module);
        error = util::FormatString("adapter ABI/info mismatch: abi=%u id=%s version=%s game=%s",
                                   info.abi_version, info.id != nullptr ? info.id : "(null)",
                                   info.version != nullptr ? info.version : "(null)",
                                   info.game_version != nullptr ? info.game_version : "(null)");
        return SPINDLE_ERR_ABI;
    }
    if (g_state.game_id != info.id || g_state.game_version != info.game_version) {
        error = util::FormatString("adapter targets %s/%s but request expects %s/%s",
                                   info.id, info.game_version, g_state.game_id.c_str(), g_state.game_version.c_str());
        FreeLibrary(module);
        return SPINDLE_ERR_GAME_VERSION;
    }

    g_state.adapter_module_handle = module;
    g_state.adapter_get_info = get_info;
    g_state.adapter_initialize = initialize;
    g_state.adapter_shutdown = shutdown;
    g_state.adapter_get_mod_api = get_mod_api;
    g_state.adapter_id = info.id;
    g_state.adapter_version = info.version != nullptr ? info.version : "";
    g_state.adapter_game_version = info.game_version;
    g_state.adapter_info_valid = true;

    SpindleAdapterHost host{};
    host.struct_size = sizeof(SpindleAdapterHost);
    host.abi_version = SPINDLE_ADAPTER_ABI_VERSION;
    host.runtime_services = &g_services;
    status = initialize(&host);
    if (status != SPINDLE_OK) {
        error = util::FormatString("adapter '%s' initialize failed with code %d", g_state.adapter_id.c_str(), status);
        return status != 0 ? status : SPINDLE_ERR_ABI;
    }
    g_state.adapter_initialized = true;
    g_state.adapter_mod_api = get_mod_api != nullptr ? get_mod_api() : nullptr;
    RuntimeLog(SPINDLE_LOG_INFO, "adapter initialized: id=%s version=%s game=%s",
               g_state.adapter_id.c_str(), g_state.adapter_version.c_str(), g_state.adapter_game_version.c_str());
    return SPINDLE_OK;
}

void CleanupPartial() {
    overlay::Shutdown();
    if (g_state.adapter_initialized && g_state.adapter_shutdown != nullptr) {
        RuntimeLog(SPINDLE_LOG_INFO, "shutting down adapter during cleanup");
        g_state.adapter_shutdown();
    }
    g_state.adapter_initialized = false;
    g_state.adapter_mod_api = nullptr;
    ShutdownAllHooks();
    UnloadAllMods();
    {
        std::lock_guard<std::mutex> lock(g_event_mutex);
        g_subscriptions.clear();
    }
    if (g_state.adapter_module_handle != nullptr) {
        FreeLibrary(g_state.adapter_module_handle);
        g_state.adapter_module_handle = nullptr;
    }
    g_state.adapter_shutdown = nullptr;
    g_state.adapter_initialize = nullptr;
    g_state.adapter_get_info = nullptr;
    g_state.adapter_get_mod_api = nullptr;
    g_state.mapping = Mapping{};
    g_state.symbol_map.reset();
}

json::Value BuildAdapterJson() {
    if (!g_state.adapter_info_valid) return json::Value(nullptr);
    return json::Value::MakeObject({
        {"id", g_state.adapter_id},
        {"version", g_state.adapter_version},
        {"gameVersion", g_state.adapter_game_version}
    });
}

void WriteResultFile(const char* status_text, bool ok, const char* stage, const char* message, int32_t code) {
    if (g_state.result_path.empty()) return;
    json::Value root = json::Value::MakeObject({});
    root.Set("schemaVersion", static_cast<int64_t>(kResultSchemaVersion));
    root.Set("ok", ok);
    root.Set("status", status_text != nullptr ? status_text : "");
    root.Set("stage", stage != nullptr ? stage : "");
    root.Set("statusCode", static_cast<int64_t>(code));
    root.Set("message", message != nullptr ? message : "");
    root.Set("pid", static_cast<int64_t>(GetCurrentProcessId()));
    root.Set("runtimeVersion", kRuntimeVersion);
    root.Set("gameId", g_state.game_id);
    root.Set("gameVersion", g_state.game_version);
    root.Set("timestampMs", static_cast<int64_t>(util::UnixTimeMs()));
    root.Set("adapter", BuildAdapterJson());

    json::Value mods = json::Value::MakeArray();
    size_t order = 0;
    for (const auto& mod : g_state.mods) {
        ++order;
        mods.Push(json::Value::MakeObject({
            {"id", mod->id},
            {"version", mod->version},
            {"order", static_cast<int64_t>(order)},
            {"dll", util::WideToUtf8(mod->dll_path)},
            {"hasClient", mod->client_fn != nullptr}
        }));
    }
    root.Set("mods", std::move(mods));
    root.Set("loadedMods", static_cast<int64_t>(g_state.mods.size()));

    std::string text = json::Dump(root, 2) + "\n";
    if (!util::WriteTextFileAtomic(g_state.result_path, text)) {
        RuntimeLog(SPINDLE_LOG_ERROR, "failed to write result file %ls: %s",
                   g_state.result_path.c_str(), util::Win32ErrorMessage(GetLastError()).c_str());
    }
}

void EnsureDefaultLoaderConfig() {
    DWORD error = 0;
    const auto result = spindle::defaults::EnsureConfigFileFromResource(
        reinterpret_cast<const void*>(&EnsureDefaultLoaderConfig), g_state.config_dir.c_str(),
        L"loader_ui.txt", spindle::defaults::kDefaultConfigResourceId, &error);
    if (result == spindle::defaults::DefaultConfigResult::Created) {
        RuntimeLog(SPINDLE_LOG_INFO,
                   "created default config loader_ui.txt (embedded in SpindleRuntime.dll)");
    } else if (result == spindle::defaults::DefaultConfigResult::Failed) {
        RuntimeLog(SPINDLE_LOG_WARN,
                   "failed to initialize default config loader_ui.txt (win32=%lu: %s)",
                   static_cast<unsigned long>(error), util::Win32ErrorMessage(error).c_str());
    }
}

int32_t InitializeInternal() {
    WriteResultFile("initializing", false, "runtime_init", "runtime initialization started", SPINDLE_OK);
    RuntimeLog(SPINDLE_LOG_INFO, "Spindle Runtime %s initializing (pid=%lu, game=%s/%s)",
               kRuntimeVersion, static_cast<unsigned long>(GetCurrentProcessId()),
               g_state.game_id.c_str(), g_state.game_version.c_str());
    RuntimeLog(SPINDLE_LOG_INFO, "runtime_dir=%ls", g_state.runtime_dir.c_str());
    RuntimeLog(SPINDLE_LOG_INFO, "adapter_dir=%ls mods_dir=%ls mapping_dir=%ls",
               g_state.adapter_dir.c_str(), g_state.mods_dir.c_str(), g_state.mapping_dir.c_str());
    EnsureDefaultLoaderConfig();

    g_state.main_module = GetModuleHandleW(nullptr);
    g_state.main_base = reinterpret_cast<uintptr_t>(g_state.main_module);
    if (g_state.main_base == 0) {
        return Fail("runtime_init", SPINDLE_ERR_INVALID_STATE, "GetModuleHandleW(nullptr) returned null");
    }

    const std::wstring requested_version_wide = util::Utf8ToWide(g_state.game_version);
    // Genshin CN/Bilibili and OS builds share game id/version but have different
    // module identities and target tables. Keep their mappings in separate
    // namespaces and select the namespace from the live main module name.
    std::string mapping_namespace = g_state.game_id;
    const std::wstring main_module_name = util::FileName(util::ModulePath(nullptr));
    if (g_state.game_id == "genshin" && util::EqualsNoCase(main_module_name, L"GenshinImpact.exe")) {
        mapping_namespace = "genshin-os";
    }
    const std::wstring game_mapping_dir = util::JoinPath(g_state.mapping_dir, util::Utf8ToWide(mapping_namespace));
    const std::wstring requested_mapping_dir = util::JoinPath(game_mapping_dir, requested_version_wide);
    RuntimeLog(SPINDLE_LOG_INFO, "mapping namespace=%s module=%ls",
               mapping_namespace.c_str(), main_module_name.c_str());
    const std::wstring exact_core_path = util::JoinPath(requested_mapping_dir, L"core.json");
    const std::wstring exact_symbol_map_path = util::JoinPath(requested_mapping_dir, L"spindle.map");
    const bool exact_symbol_map_exists = FileExists(exact_symbol_map_path);
    g_state.mapping_path = exact_core_path;

    // Overlap exact spindle.map validation/checksum with core.json signature scanning.
    std::unique_ptr<SymbolMap> prefetched_map;
    int32_t prefetched_map_status = SPINDLE_ERR_NOT_FOUND;
    std::string prefetched_map_error;
    std::thread map_prefetch_thread;
    struct ThreadJoinGuard {
        std::thread& t;
        ~ThreadJoinGuard() {
            if (t.joinable()) t.join();
        }
    } map_join_guard{map_prefetch_thread};
    if (FileExists(exact_core_path) && exact_symbol_map_exists) {
        const std::wstring map_path_copy = exact_symbol_map_path;
        const std::string game_id_copy = g_state.game_id;
        const std::string version_copy = g_state.game_version;
        const std::string module_name_copy = util::WideToUtf8(util::FileName(util::ModulePath(nullptr)));
        const uintptr_t main_base_copy = g_state.main_base;
        map_prefetch_thread = std::thread([&, map_path_copy, game_id_copy, version_copy, module_name_copy, main_base_copy]() {
            auto candidate = std::make_unique<SymbolMap>();
            std::string err;
            const int32_t status = candidate->Load(
                map_path_copy, game_id_copy, version_copy, module_name_copy, main_base_copy, err);
            prefetched_map_status = status;
            prefetched_map_error = std::move(err);
            if (status == SPINDLE_OK) prefetched_map = std::move(candidate);
        });
    }

    std::vector<std::wstring> core_versions;
    if (FileExists(exact_core_path)) core_versions.push_back(requested_version_wide);
    for (const auto& version : ListMappingVersionDirs(game_mapping_dir, L"core.json")) {
        if (util::EqualsNoCase(version, requested_version_wide)) continue;
        core_versions.push_back(version);
    }

    std::string loaded_mapping_version;
    if (core_versions.empty()) {
        RuntimeLog(SPINDLE_LOG_WARN, "mapping file not found: %ls (adapter may reject symbol resolution)",
                   exact_core_path.c_str());
    } else {
        int32_t first_core_status = SPINDLE_OK;
        std::string first_core_error;
        std::string fallback_reason;
        bool loaded = false;
        for (size_t i = 0; i < core_versions.size(); ++i) {
            const std::wstring& version_wide = core_versions[i];
            const std::string version = util::WideToUtf8(version_wide);
            const std::wstring core_path = util::JoinPath(util::JoinPath(game_mapping_dir, version_wide), L"core.json");
            std::string mapping_error;
            const int32_t mapping_status = LoadMapping(core_path, version, mapping_error);
            if (mapping_status == SPINDLE_OK) {
                g_state.mapping_path = core_path;
                loaded_mapping_version = version;
                if (!util::EqualsNoCase(version_wide, requested_version_wide)) {
                    RuntimeLog(SPINDLE_LOG_WARN,
                               "mapping fallback: requested %s/%s core.json is unavailable or rejected (%s); "
                               "using %s/%s (%ls)",
                               g_state.game_id.c_str(), g_state.game_version.c_str(),
                               fallback_reason.empty() ? "not found" : fallback_reason.c_str(),
                               g_state.game_id.c_str(), version.c_str(), core_path.c_str());
                }
                loaded = true;
                break;
            }
            if (i == 0) {
                first_core_status = mapping_status;
                first_core_error = mapping_error;
                fallback_reason = FileExists(exact_core_path) ? mapping_error : "not found";
            }
            if (i + 1 < core_versions.size() || i > 0) {
                RuntimeLog(SPINDLE_LOG_WARN, "mapping candidate rejected: %ls (%s)",
                           core_path.c_str(), mapping_error.c_str());
            }
        }
        if (!loaded) {
            if (map_prefetch_thread.joinable()) map_prefetch_thread.join();
            return Fail("mapping", first_core_status, first_core_error);
        }
    }

    if (map_prefetch_thread.joinable()) map_prefetch_thread.join();

    // Full symbol index is optional next to core.json. Prefer the mapping
    // version that was actually loaded, then the requested version, then the
    // newest available version; every non-exact choice emits a WARN.
    bool map_loaded = false;
    if (prefetched_map && prefetched_map_status == SPINDLE_OK &&
        (loaded_mapping_version.empty() ||
         util::EqualsNoCase(util::Utf8ToWide(loaded_mapping_version), requested_version_wide))) {
        RuntimeLog(SPINDLE_LOG_INFO, "%s", prefetched_map->Stats().c_str());
        g_state.symbol_map = std::move(prefetched_map);
        map_loaded = true;
    }

    if (!map_loaded) {
        std::vector<std::wstring> map_versions;
        auto add_map_version = [&](const std::wstring& version_wide) {
            const std::wstring candidate_path = util::JoinPath(util::JoinPath(game_mapping_dir, version_wide), L"spindle.map");
            if (!FileExists(candidate_path)) return;
            for (const auto& existing : map_versions) {
                if (util::EqualsNoCase(existing, version_wide)) return;
            }
            map_versions.push_back(version_wide);
        };
        if (!loaded_mapping_version.empty()) add_map_version(util::Utf8ToWide(loaded_mapping_version));
        if (exact_symbol_map_exists) add_map_version(requested_version_wide);
        for (const auto& version : ListMappingVersionDirs(game_mapping_dir, L"spindle.map")) {
            add_map_version(version);
        }

        if (map_versions.empty()) {
            RuntimeLog(SPINDLE_LOG_INFO, "spindle.map not found (optional): %ls", exact_symbol_map_path.c_str());
        } else {
            int32_t first_map_status = SPINDLE_OK;
            std::string first_map_error;
            std::string fallback_reason = exact_symbol_map_exists ? "" : "not found";
            if (!loaded_mapping_version.empty() &&
                !util::EqualsNoCase(util::Utf8ToWide(loaded_mapping_version), requested_version_wide)) {
                fallback_reason = "requested core mapping fell back to " + loaded_mapping_version;
            }
            for (size_t i = 0; i < map_versions.size(); ++i) {
                const std::wstring& version_wide = map_versions[i];
                const std::string version = util::WideToUtf8(version_wide);
                const std::wstring symbol_map_path = util::JoinPath(util::JoinPath(game_mapping_dir, version_wide), L"spindle.map");
                auto symbol_map = std::make_unique<SymbolMap>();
                std::string symbol_map_error;
                const std::string module_name = util::WideToUtf8(util::FileName(util::ModulePath(nullptr)));
                const int32_t symbol_map_status = symbol_map->Load(
                    symbol_map_path, g_state.game_id, version, module_name, g_state.main_base, symbol_map_error);
                if (symbol_map_status == SPINDLE_OK) {
                    RuntimeLog(SPINDLE_LOG_INFO, "%s", symbol_map->Stats().c_str());
                    g_state.symbol_map = std::move(symbol_map);
                    map_loaded = true;
                    if (!util::EqualsNoCase(version_wide, requested_version_wide)) {
                        RuntimeLog(SPINDLE_LOG_WARN,
                                   "spindle.map fallback: requested %s/%s map is unavailable or rejected (%s); "
                                   "using %s/%s (%ls)",
                                   g_state.game_id.c_str(), g_state.game_version.c_str(),
                                   fallback_reason.empty() ? "not found" : fallback_reason.c_str(),
                                   g_state.game_id.c_str(), version.c_str(), symbol_map_path.c_str());
                    }
                    break;
                }
                if (i == 0) {
                    first_map_status = symbol_map_status;
                    first_map_error = symbol_map_error;
                    if (fallback_reason.empty()) fallback_reason = symbol_map_error;
                }
                if (i + 1 < map_versions.size() || i > 0) {
                    RuntimeLog(SPINDLE_LOG_WARN, "spindle.map candidate rejected: %ls (%s)",
                               symbol_map_path.c_str(), symbol_map_error.c_str());
                }
            }
            if (!map_loaded) {
                if (exact_symbol_map_exists) {
                    return Fail("mapping", first_map_status, first_map_error);
                }
                RuntimeLog(SPINDLE_LOG_WARN,
                           "spindle.map fallback unavailable: %s/%s map is unavailable or rejected (%s); "
                           "continuing without full symbol index",
                           g_state.game_id.c_str(), g_state.game_version.c_str(),
                           first_map_error.empty() ? "not found" : first_map_error.c_str());
            }
        }
    }

    {
        std::lock_guard<std::mutex> lock(g_hook_mutex);
        g_defer_hook_enable = true;
    }

    std::string adapter_error;
    int32_t adapter_status = LoadAdapter(adapter_error);
    if (adapter_status != SPINDLE_OK) {
        return Fail("adapter", adapter_status, adapter_error);
    }

    std::string mods_error;
    int32_t mods_status = LoadMods(mods_error);
    if (mods_status != SPINDLE_OK) {
        return Fail("mods", mods_status, mods_error);
    }

    std::string hook_commit_error;
    int32_t hook_commit_status = CommitDeferredHooks(hook_commit_error);
    if (hook_commit_status != SPINDLE_OK) {
        return Fail("hooks", hook_commit_status, hook_commit_error);
    }

    RuntimeLog(SPINDLE_LOG_INFO, "Spindle Runtime ready: adapter=%s mods=%zu",
               g_state.adapter_id.c_str(), g_state.mods.size());
    WriteResultFile("ready", true, "ready", "runtime initialized", SPINDLE_OK);
    return SPINDLE_OK;
}

SpindleRuntimeInitParams CopyParams(const SpindleRuntimeInitParams* params) {
    SpindleRuntimeInitParams copy{};
    copy.struct_size = sizeof(SpindleRuntimeInitParams);
    copy.abi_version = params->abi_version;
    copy.request_path = params->request_path;
    copy.runtime_dir = params->runtime_dir;
    copy.adapter_dir = params->adapter_dir;
    copy.mods_dir = params->mods_dir;
    copy.config_dir = params->config_dir;
    copy.log_dir = params->log_dir;
    copy.game_id = params->game_id;
    copy.game_version = params->game_version;
    copy.mapping_dir = nullptr;
    copy.result_path = nullptr;
    copy.adapter_module = nullptr;
    const size_t base_size = offsetof(SpindleRuntimeInitParams, mapping_dir);
    if (params->struct_size >= offsetof(SpindleRuntimeInitParams, mapping_dir) + sizeof(const wchar_t*)) {
        copy.mapping_dir = params->mapping_dir;
    }
    if (params->struct_size >= offsetof(SpindleRuntimeInitParams, result_path) + sizeof(const wchar_t*)) {
        copy.result_path = params->result_path;
    }
    if (params->struct_size >= offsetof(SpindleRuntimeInitParams, adapter_module) + sizeof(const wchar_t*)) {
        copy.adapter_module = params->adapter_module;
    }
    (void)base_size;
    return copy;
}

}  // namespace

extern "C" {

SPINDLE_RUNTIME_API int32_t SPINDLE_CALL SpindleRuntimeInitialize(
    const SpindleRuntimeInitParams* params) {
    if (params == nullptr ||
        params->struct_size < offsetof(SpindleRuntimeInitParams, mapping_dir) ||
        params->abi_version != SPINDLE_RUNTIME_ABI_VERSION) {
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }
    if (g_state.initialized) {
        return SPINDLE_ERR_INVALID_STATE;
    }

    try {
        g_state = RuntimeState{};
        g_client_dispatched.store(false);
        g_state.request_path = params->request_path != nullptr ? util::FullPath(params->request_path) : L"";
        g_state.runtime_dir = params->runtime_dir != nullptr ? util::FullPath(params->runtime_dir) : util::ModuleDir(nullptr);
        g_state.game_id = params->game_id != nullptr ? params->game_id : "";
        g_state.game_version = params->game_version != nullptr ? params->game_version : "";

        SpindleRuntimeInitParams copy = CopyParams(params);
        if (g_state.game_id.empty() || g_state.game_version.empty()) {
            return SPINDLE_ERR_INVALID_ARGUMENT;
        }
        g_state.adapter_dir = copy.adapter_dir != nullptr ? util::FullPath(copy.adapter_dir) : std::wstring();
        g_state.adapter_module = copy.adapter_module != nullptr ? std::wstring(copy.adapter_module) : std::wstring();
        g_state.mods_dir = copy.mods_dir != nullptr ? util::FullPath(copy.mods_dir)
                                                    : util::JoinPath(g_state.runtime_dir, L"mods");
        g_state.config_dir = copy.config_dir != nullptr ? util::FullPath(copy.config_dir)
                                                         : util::JoinPath(g_state.runtime_dir, L"config");
        g_state.log_dir = copy.log_dir != nullptr ? util::FullPath(copy.log_dir)
                                                   : util::JoinPath(g_state.runtime_dir, L"logs");
        g_state.mapping_dir = copy.mapping_dir != nullptr ? util::FullPath(copy.mapping_dir)
                                                           : util::JoinPath(g_state.runtime_dir, L"mappings");
        g_state.result_path = copy.result_path != nullptr ? util::FullPath(copy.result_path) : L"";

        util::EnsureDirectory(g_state.log_dir);
        g_state.log_path = util::JoinPath(g_state.log_dir, L"spindle-loader.log");
        ScopedLogBatch log_batch;
        InitializeApiTables();

        int32_t status = InitializeInternal();
        if (status != SPINDLE_OK) {
            RuntimeLog(SPINDLE_LOG_ERROR, "initialization failed at stage '%s' with code %d: %s",
                       g_state.fail_stage.c_str(), status, g_state.fail_message.c_str());
            CleanupPartial();
            g_state.initialized = false;
            WriteResultFile("failed", false, g_state.fail_stage.c_str(), g_state.fail_message.c_str(), status);
            return status;
        }

        g_state.initialized = true;
        return SPINDLE_OK;
    } catch (const std::exception& e) {
        RuntimeLog(SPINDLE_LOG_ERROR, "unhandled exception during initialization: %s", e.what());
        CleanupPartial();
        g_state.initialized = false;
        WriteResultFile("failed", false, "runtime_init", e.what(), SPINDLE_ERR_INVALID_STATE);
        return SPINDLE_ERR_INVALID_STATE;
    } catch (...) {
        RuntimeLog(SPINDLE_LOG_ERROR, "unhandled non-standard exception during initialization");
        CleanupPartial();
        g_state.initialized = false;
        WriteResultFile("failed", false, "runtime_init", "unhandled non-standard exception", SPINDLE_ERR_INVALID_STATE);
        return SPINDLE_ERR_INVALID_STATE;
    }
}

SPINDLE_RUNTIME_API void SPINDLE_CALL SpindleRuntimeShutdown(void) {
    if (!g_state.initialized && !g_state.adapter_initialized && g_state.mods.empty() &&
        g_state.adapter_module_handle == nullptr && g_physical_hooks.empty()) {
        return;
    }
    RuntimeLog(SPINDLE_LOG_INFO, "Spindle Runtime shutdown requested");
    CleanupPartial();
    g_state.initialized = false;
    RuntimeLog(SPINDLE_LOG_INFO, "Spindle Runtime shutdown complete");
    g_state = RuntimeState{};
    g_services_ready = false;
}

SPINDLE_RUNTIME_API uint32_t SPINDLE_CALL SpindleRuntimeGetAbiVersion(void) {
    return SPINDLE_RUNTIME_ABI_VERSION;
}

}  // extern "C"
