#include "symbol_map.hpp"

#include "spindle_util.hpp"
#include <spindle/spindle.h>

#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>

#include <cctype>
#include <cstring>
#include <limits>
#include <utility>

namespace spindle {

namespace {

constexpr uint32_t kMapVersion = 1;
constexpr uint32_t kHeaderSize = 512;
constexpr uint32_t kRecordSize = 48;
constexpr uint32_t kFlagModuleIdentity = 0x1u;
constexpr size_t kMaxTableCount = 20000000u;

// Twin-lane FNV-1a checksum shared with tools/generate-spindle-map.mjs.
constexpr uint32_t kHashAOffset = 0x811c9dc5u;
constexpr uint32_t kHashAPrime = 0x01000193u;
constexpr uint32_t kHashBOffset = 0x9e3779b9u;
constexpr uint32_t kHashBPrime = 0x85ebca6bu;

uint32_t ReadU32(const uint8_t* base, size_t offset) {
    return static_cast<uint32_t>(base[offset]) |
           (static_cast<uint32_t>(base[offset + 1]) << 8) |
           (static_cast<uint32_t>(base[offset + 2]) << 16) |
           (static_cast<uint32_t>(base[offset + 3]) << 24);
}

std::pair<uint32_t, uint32_t> ComputeBodyChecksum(const uint8_t* bytes, size_t size) {
    uint32_t a = kHashAOffset;
    uint32_t b = kHashBOffset;
    for (size_t i = 0; i < size; ++i) {
        const uint32_t c = bytes[i];
        a = (a ^ c) * kHashAPrime;
        b = (b ^ c) * kHashBPrime;
    }
    return {a, b};
}

bool AsciiEqualsNoCase(std::string_view a, std::string_view b) {
    if (a.size() != b.size()) return false;
    for (size_t i = 0; i < a.size(); ++i) {
        const unsigned char ca = static_cast<unsigned char>(a[i]);
        const unsigned char cb = static_cast<unsigned char>(b[i]);
        if (std::tolower(ca) != std::tolower(cb)) return false;
    }
    return true;
}

bool ReadFixedString(const uint8_t* header, size_t offset, size_t capacity, std::string& out) {
    const uint8_t* text = header + offset;
    const void* nul = std::memchr(text, 0, capacity);
    if (nul == nullptr) return false;
    const size_t length = static_cast<const uint8_t*>(nul) - text;
    out.assign(reinterpret_cast<const char*>(text), length);
    return true;
}

bool IsHexDigit(char c) {
    return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}

uint32_t HexValue(char c) {
    if (c >= '0' && c <= '9') return static_cast<uint32_t>(c - '0');
    if (c >= 'a' && c <= 'f') return static_cast<uint32_t>(c - 'a' + 10);
    return static_cast<uint32_t>(c - 'A' + 10);
}

void TrimAsciiWhitespace(std::string& text) {
    size_t begin = 0;
    while (begin < text.size() && std::isspace(static_cast<unsigned char>(text[begin]))) ++begin;
    size_t end = text.size();
    while (end > begin && std::isspace(static_cast<unsigned char>(text[end - 1]))) --end;
    if (begin != 0 || end != text.size()) text = text.substr(begin, end - begin);
}

std::string NormalizeParamQuery(std::string_view text) {
    std::string out;
    out.reserve(text.size());
    for (char c : text) {
        if (c == ' ' || c == '\t' || c == '\r' || c == '\n') continue;
        out.push_back(c);
    }
    return out;
}

}  // namespace

SymbolMap::~SymbolMap() {
    Unload();
}

void SymbolMap::Unload() {
    if (data_ != nullptr) {
        UnmapViewOfFile(data_);
        data_ = nullptr;
    }
    if (mapping_handle_ != nullptr) {
        CloseHandle(static_cast<HANDLE>(mapping_handle_));
        mapping_handle_ = nullptr;
    }
    if (file_handle_ != nullptr) {
        CloseHandle(static_cast<HANDLE>(file_handle_));
        file_handle_ = nullptr;
    }
    size_ = 0;
    path_.clear();
    flags_ = 0;
    record_size_ = 0;
    record_count_ = 0;
    script_method_count_ = 0;
    generic_row_count_ = 0;
    generic_joined_count_ = 0;
    generic_no_body_count_ = 0;
    core_target_count_ = 0;
    image_size_ = 0;
    module_timestamp_ = 0;
    module_file_size_ = 0;
    body_hash_a_ = 0;
    body_hash_b_ = 0;
    prefix_ = StringTable{};
    method_ = StringTable{};
    param_ = StringTable{};
    type_signature_ = StringTable{};
    records_ = nullptr;
    main_base_ = 0;
    actual_image_size_ = 0;
    module_identity_ = false;
}

std::string_view SymbolMap::StringTable::At(uint32_t index) const {
    const uint32_t start = ReadU32(offsets, static_cast<size_t>(index) * 4);
    const uint32_t end = ReadU32(offsets, static_cast<size_t>(index + 1) * 4);
    return std::string_view(reinterpret_cast<const char*>(data + start), static_cast<size_t>(end - start - 1));
}

const char* SymbolMap::StringTable::CStr(uint32_t index) const {
    const uint32_t start = ReadU32(offsets, static_cast<size_t>(index) * 4);
    return reinterpret_cast<const char*>(data + start);
}

bool SymbolMap::ValidateTable(const StringTable& table, const char* name, std::string& error) const {
    if (table.count == 0 || table.count > kMaxTableCount) {
        error = util::FormatString("spindle.map %s table has invalid count %u", name, table.count);
        return false;
    }
    const uint64_t offsets_bytes = (static_cast<uint64_t>(table.count) + 1) * 4;
    if (reinterpret_cast<const uint8_t*>(table.offsets) < data_ ||
        offsets_bytes > static_cast<uint64_t>(size_) ||
        static_cast<uint64_t>(reinterpret_cast<const uint8_t*>(table.offsets) - data_) + offsets_bytes > size_) {
        error = util::FormatString("spindle.map %s offset table is outside the file", name);
        return false;
    }
    if (reinterpret_cast<const uint8_t*>(table.data) < data_ ||
        table.data_size == 0 ||
        static_cast<uint64_t>(reinterpret_cast<const uint8_t*>(table.data) - data_) + table.data_size > size_) {
        error = util::FormatString("spindle.map %s string data is outside the file", name);
        return false;
    }
    uint32_t previous = ReadU32(table.offsets, 0);
    if (previous != 0) {
        error = util::FormatString("spindle.map %s table does not start at offset 0", name);
        return false;
    }
    for (uint32_t i = 0; i < table.count; ++i) {
        const uint32_t next = ReadU32(table.offsets, static_cast<size_t>(i + 1) * 4);
        if (next <= previous || next > table.data_size) {
            error = util::FormatString("spindle.map %s table offset %u is invalid", name, i + 1);
            return false;
        }
        if (table.data[next - 1] != 0) {
            error = util::FormatString("spindle.map %s string %u is not NUL-terminated", name, i);
            return false;
        }
        previous = next;
    }
    if (table.data_size != previous) {
        error = util::FormatString("spindle.map %s string data size does not match offsets", name);
        return false;
    }
    return true;
}

bool SymbolMap::FindString(const StringTable& table, std::string_view key, uint32_t* out_index) const {
    uint32_t lo = 0;
    uint32_t hi = table.count;
    while (lo < hi) {
        const uint32_t mid = lo + (hi - lo) / 2;
        const std::string_view value = table.At(mid);
        const int cmp = value.compare(key);
        if (cmp < 0) {
            lo = mid + 1;
        } else if (cmp > 0) {
            hi = mid;
        } else {
            *out_index = mid;
            return true;
        }
    }
    return false;
}

size_t SymbolMap::RecordBound(uint32_t type_id, uint32_t method_id, bool upper) const {
    size_t lo = 0;
    size_t hi = record_count_;
    while (lo < hi) {
        const size_t mid = lo + (hi - lo) / 2;
        const Record& r = records_[mid];
        if (!upper) {
            const bool less = r.type_id < type_id || (r.type_id == type_id && r.method_id < method_id);
            if (less) lo = mid + 1; else hi = mid;
        } else {
            const bool after = r.type_id > type_id || (r.type_id == type_id && r.method_id > method_id);
            if (after) hi = mid; else lo = mid + 1;
        }
    }
    return lo;
}

int32_t SymbolMap::Load(const std::wstring& path,
                        const std::string& expected_game_id,
                        const std::string& expected_game_version,
                        const std::string& actual_module_name,
                        uintptr_t main_base,
                        std::string& error) {
    Unload();
    path_ = path;
    HANDLE file = CreateFileW(path.c_str(), GENERIC_READ,
                              FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                              nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) {
        error = util::FormatString("failed to open spindle.map %ls: %s", path.c_str(),
                                   util::Win32ErrorMessage(GetLastError()).c_str());
        return SPINDLE_ERR_IO;
    }
    file_handle_ = file;
    LARGE_INTEGER file_size{};
    if (!GetFileSizeEx(file, &file_size) || file_size.QuadPart <= 0 ||
        static_cast<uint64_t>(file_size.QuadPart) > 0xffffffffull) {
        error = util::FormatString("invalid spindle.map size for %ls", path.c_str());
        Unload();
        return SPINDLE_ERR_IO;
    }
    HANDLE mapping = CreateFileMappingW(file, nullptr, PAGE_READONLY, 0, 0, nullptr);
    if (mapping == nullptr) {
        error = util::FormatString("failed to map spindle.map %ls: %s", path.c_str(),
                                   util::Win32ErrorMessage(GetLastError()).c_str());
        Unload();
        return SPINDLE_ERR_IO;
    }
    mapping_handle_ = mapping;
    void* view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
    if (view == nullptr) {
        error = util::FormatString("failed to map view of spindle.map %ls: %s", path.c_str(),
                                   util::Win32ErrorMessage(GetLastError()).c_str());
        Unload();
        return SPINDLE_ERR_IO;
    }
    data_ = static_cast<const uint8_t*>(view);
    size_ = static_cast<size_t>(file_size.QuadPart);

    auto fail = [&](int32_t status, const std::string& message) -> int32_t {
        error = message;
        Unload();
        return status;
    };

    if (size_ < kHeaderSize) return fail(SPINDLE_ERR_MAPPING, "spindle.map is smaller than its header");
    static const uint8_t kMagic[8] = {'S', 'P', 'N', 'D', 'M', 'A', 'P', 0};
    if (std::memcmp(data_, kMagic, sizeof(kMagic)) != 0) {
        return fail(SPINDLE_ERR_MAPPING, "spindle.map magic does not match (expected SPNDMAP)");
    }
    const uint32_t version = ReadU32(data_, 0x08);
    if (version != kMapVersion) {
        return fail(SPINDLE_ERR_MAPPING,
                    util::FormatString("unsupported spindle.map version %u (expected %u)", version, kMapVersion));
    }
    const uint32_t header_size = ReadU32(data_, 0x0c);
    const uint32_t total_size = ReadU32(data_, 0x10);
    flags_ = ReadU32(data_, 0x14);
    record_count_ = ReadU32(data_, 0x18);
    record_size_ = ReadU32(data_, 0x1c);
    if (header_size != kHeaderSize || total_size != size_ || record_size_ != kRecordSize) {
        return fail(SPINDLE_ERR_MAPPING, "spindle.map header size / total size / record size mismatch");
    }
    if (record_count_ == 0 || record_count_ > kMaxTableCount) {
        return fail(SPINDLE_ERR_MAPPING, "spindle.map has an invalid record count");
    }
    if ((flags_ & 0x4u) == 0 || (flags_ & 0x8u) == 0) {
        return fail(SPINDLE_ERR_MAPPING, "spindle.map records are not in composite-key order");
    }

    auto read_table = [&](size_t base, StringTable& table, const char* name, std::string& table_error) -> bool {
        table.count = ReadU32(data_, base);
        const uint32_t offsets_offset = ReadU32(data_, base + 4);
        const uint32_t data_offset = ReadU32(data_, base + 8);
        table.data_size = ReadU32(data_, base + 12);
        if (table.count == 0 || table.count > kMaxTableCount || table.data_size == 0) {
            table_error = util::FormatString("spindle.map %s table header is invalid", name);
            return false;
        }
        const uint64_t offsets_bytes = (static_cast<uint64_t>(table.count) + 1) * 4;
        if (offsets_offset < kHeaderSize || data_offset < kHeaderSize ||
            static_cast<uint64_t>(offsets_offset) + offsets_bytes > size_ ||
            static_cast<uint64_t>(data_offset) + table.data_size > size_) {
            table_error = util::FormatString("spindle.map %s table lies outside the file", name);
            return false;
        }
        table.offsets = data_ + offsets_offset;
        table.data = data_ + data_offset;
        return true;
    };
    std::string table_error;
    if (!read_table(0x20, prefix_, "prefix", table_error) ||
        !read_table(0x30, method_, "method", table_error) ||
        !read_table(0x40, param_, "param", table_error) ||
        !read_table(0x50, type_signature_, "typeSignature", table_error)) {
        return fail(SPINDLE_ERR_MAPPING, table_error);
    }
    if (!ValidateTable(prefix_, "prefix", table_error) ||
        !ValidateTable(method_, "method", table_error) ||
        !ValidateTable(param_, "param", table_error) ||
        !ValidateTable(type_signature_, "typeSignature", table_error)) {
        return fail(SPINDLE_ERR_MAPPING, table_error);
    }

    const uint32_t records_offset = ReadU32(data_, 0x60);
    const uint32_t records_size = ReadU32(data_, 0x64);
    if (records_size != record_count_ * kRecordSize ||
        records_offset < kHeaderSize ||
        static_cast<uint64_t>(records_offset) + records_size > size_ ||
        (records_offset % 8) != 0) {
        return fail(SPINDLE_ERR_MAPPING, "spindle.map record section is invalid");
    }
    records_ = reinterpret_cast<const Record*>(data_ + records_offset);

    script_method_count_ = ReadU32(data_, 0x68);
    generic_row_count_ = ReadU32(data_, 0x6c);
    generic_joined_count_ = ReadU32(data_, 0x70);
    generic_no_body_count_ = ReadU32(data_, 0x74);
    core_target_count_ = ReadU32(data_, 0x78);
    image_size_ = ReadU32(data_, 0x7c);
    module_timestamp_ = ReadU32(data_, 0x80);
    module_file_size_ = ReadU32(data_, 0x84);
    module_identity_ = (flags_ & kFlagModuleIdentity) != 0;
    if (ReadU32(data_, 0x88) != (module_identity_ ? 1u : 0u)) {
        return fail(SPINDLE_ERR_MAPPING, "spindle.map module identity flag is inconsistent");
    }
    body_hash_a_ = ReadU32(data_, 0x90);
    body_hash_b_ = ReadU32(data_, 0x94);
    const auto computed = ComputeBodyChecksum(data_ + kHeaderSize, size_ - kHeaderSize);
    if (computed.first != body_hash_a_ || computed.second != body_hash_b_) {
        return fail(SPINDLE_ERR_MAPPING,
                    util::FormatString("spindle.map body checksum mismatch (header %08X%08X, computed %08X%08X)",
                                       body_hash_a_, body_hash_b_, computed.first, computed.second));
    }

    std::string game_id;
    std::string game_version;
    std::string module_name;
    if (!ReadFixedString(data_, 0x118, 32, game_id) ||
        !ReadFixedString(data_, 0x138, 32, game_version) ||
        !ReadFixedString(data_, 0x158, 64, module_name)) {
        return fail(SPINDLE_ERR_MAPPING, "spindle.map metadata strings are not NUL-terminated");
    }
    if (game_id != expected_game_id || game_version != expected_game_version) {
        return fail(SPINDLE_ERR_GAME_VERSION,
                    util::FormatString("spindle.map targets %s/%s but runtime requested %s/%s",
                                       game_id.c_str(), game_version.c_str(),
                                       expected_game_id.c_str(), expected_game_version.c_str()));
    }
    if (!AsciiEqualsNoCase(module_name, actual_module_name)) {
        return fail(SPINDLE_ERR_GAME_VERSION,
                    util::FormatString("spindle.map module '%s' does not match main module '%s'",
                                       module_name.c_str(), actual_module_name.c_str()));
    }

    main_base_ = main_base;
    actual_image_size_ = 0;
    uint32_t actual_timestamp = 0;
    if (main_base != 0) {
        const auto* dos = reinterpret_cast<const IMAGE_DOS_HEADER*>(main_base);
        if (dos->e_magic == IMAGE_DOS_SIGNATURE && dos->e_lfanew > 0) {
            const auto* nt = reinterpret_cast<const IMAGE_NT_HEADERS64*>(main_base + static_cast<uintptr_t>(dos->e_lfanew));
            if (nt->Signature == IMAGE_NT_SIGNATURE && nt->OptionalHeader.Magic == IMAGE_NT_OPTIONAL_HDR64_MAGIC) {
                actual_image_size_ = nt->OptionalHeader.SizeOfImage;
                actual_timestamp = nt->FileHeader.TimeDateStamp;
            }
        }
    }
    if (actual_image_size_ == 0) {
        return fail(SPINDLE_ERR_MAPPING, "cannot read actual main module PE headers");
    }
    if (module_identity_) {
        if (image_size_ == 0 || image_size_ != actual_image_size_ ||
            module_timestamp_ != actual_timestamp) {
            return fail(SPINDLE_ERR_GAME_VERSION,
                        util::FormatString("spindle.map module identity mismatch (map image=0x%X timestamp=0x%X, actual image=0x%X timestamp=0x%X)",
                                           image_size_, module_timestamp_, actual_image_size_, actual_timestamp));
        }
    }
    return SPINDLE_OK;
}

int32_t SymbolMap::Resolve(const char* symbol,
                           uintptr_t* out_address,
                           const char** out_signature,
                           std::string* out_detail) const {
    if (symbol == nullptr || out_address == nullptr) return SPINDLE_ERR_INVALID_ARGUMENT;
    if (data_ == nullptr) return SPINDLE_ERR_NOT_FOUND;

    std::string query(symbol);
    TrimAsciiWhitespace(query);
    if (query.empty()) {
        if (out_detail) *out_detail = "empty symbol";
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }
    bool has_wanted_rva = false;
    uint32_t wanted_rva = 0;
    const size_t at = query.rfind('@');
    if (at != std::string::npos) {
        const std::string_view suffix(query.data() + at + 1, query.size() - at - 1);
        if (suffix.size() < 3 || suffix[0] != '0' || (suffix[1] != 'x' && suffix[1] != 'X')) {
            if (out_detail) *out_detail = "invalid @0xRVA suffix";
            return SPINDLE_ERR_NOT_FOUND;
        }
        uint64_t value = 0;
        for (size_t i = 2; i < suffix.size(); ++i) {
            if (!IsHexDigit(suffix[i]) || value > 0x0fffffffu) {
                if (out_detail) *out_detail = "invalid @0xRVA suffix";
                return SPINDLE_ERR_NOT_FOUND;
            }
            value = (value << 4) | HexValue(suffix[i]);
        }
        if (value == 0 || value > 0xffffffffull) {
            if (out_detail) *out_detail = "invalid @0xRVA suffix";
            return SPINDLE_ERR_NOT_FOUND;
        }
        wanted_rva = static_cast<uint32_t>(value);
        has_wanted_rva = true;
        query.resize(at);
        TrimAsciiWhitespace(query);
        if (query.empty()) {
            if (out_detail) *out_detail = "symbol name is empty before @0xRVA";
            return SPINDLE_ERR_NOT_FOUND;
        }
    }

    std::string normalized = query;
    if (normalized.find("$$") == std::string::npos) {
        const size_t sep = normalized.find("::");
        if (sep == std::string::npos) {
            if (out_detail) *out_detail = "symbol must use Type::Method or Type$$Method form";
            return SPINDLE_ERR_NOT_FOUND;
        }
        normalized = normalized.substr(0, sep) + "$$" + normalized.substr(sep + 2);
    }
    const size_t dollar = normalized.find("$$");
    if (dollar == std::string::npos) {
        if (out_detail) *out_detail = "symbol is missing $$ or :: separator";
        return SPINDLE_ERR_NOT_FOUND;
    }
    std::string_view type_part(normalized.data(), dollar);
    std::string_view method_part(normalized.data() + dollar + 2, normalized.size() - dollar - 2);
    std::string_view method_name = method_part;
    bool has_param_filter = false;
    std::string param_query;
    const size_t open = method_part.find('(');
    if (open != std::string_view::npos) {
        if (method_part.empty() || method_part.back() != ')' ||
            method_part.find('(', open + 1) != std::string_view::npos ||
            method_part.find(')', open) != method_part.size() - 1) {
            if (out_detail) *out_detail = "malformed parameter list";
            return SPINDLE_ERR_NOT_FOUND;
        }
        has_param_filter = true;
        param_query = NormalizeParamQuery(method_part.substr(open + 1, method_part.size() - open - 2));
        method_name = method_part.substr(0, open);
    }

    uint32_t type_id = 0;
    uint32_t method_id = 0;
    if (!FindString(prefix_, type_part, &type_id) || !FindString(method_, method_name, &method_id)) {
        if (out_detail) *out_detail = "symbol not found in string tables";
        return SPINDLE_ERR_NOT_FOUND;
    }
    uint32_t param_id = 0;
    if (has_param_filter && !FindString(param_, param_query, &param_id)) {
        if (out_detail) *out_detail = "parameter signature not found";
        return SPINDLE_ERR_NOT_FOUND;
    }

    const size_t lo = RecordBound(type_id, method_id, false);
    const size_t hi = RecordBound(type_id, method_id, true);
    bool found = false;
    uint32_t first_rva = 0;
    uint32_t best_param = 0;
    for (size_t i = lo; i < hi; ++i) {
        const Record& r = records_[i];
        if (has_param_filter && r.param_id != param_id) continue;
        if (has_wanted_rva && r.rva != wanted_rva) continue;
        if (!found) {
            found = true;
            first_rva = r.rva;
            best_param = r.param_id;
        } else if (r.rva != first_rva) {
            if (out_detail) {
                *out_detail = util::FormatString("ambiguous symbol: multiple RVAs (0x%X and 0x%X); append @0xRVA or parameter list",
                                                 first_rva, r.rva);
            }
            return SPINDLE_ERR_CONFLICT;
        }
    }
    if (!found) {
        if (out_detail) *out_detail = "symbol matched no records";
        return SPINDLE_ERR_NOT_FOUND;
    }
    if (first_rva == 0 || first_rva >= actual_image_size_) {
        if (out_detail) *out_detail = util::FormatString("resolved RVA 0x%X is outside the main module image", first_rva);
        return SPINDLE_ERR_MAPPING;
    }
    const uintptr_t address = main_base_ + first_rva;
    if (address < main_base_) {
        if (out_detail) *out_detail = "resolved address overflowed";
        return SPINDLE_ERR_MAPPING;
    }
    *out_address = address;
    if (out_signature != nullptr) {
        *out_signature = param_.CStr(best_param);
    }
    return SPINDLE_OK;
}

std::string SymbolMap::Stats() const {
    return util::FormatString(
        "spindle.map loaded: %zu records, %u type prefixes, %u method suffixes, %u parameter lists, "
        "generic %u/%u (%u bodyless), %u core targets, checksum %08X%08X",
        static_cast<size_t>(record_count_), prefix_.count, method_.count, param_.count,
        generic_joined_count_, generic_row_count_, generic_no_body_count_, core_target_count_,
        body_hash_a_, body_hash_b_);
}

}  // namespace spindle
