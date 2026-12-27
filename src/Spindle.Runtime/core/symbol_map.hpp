#ifndef SPINDLE_SYMBOL_MAP_HPP
#define SPINDLE_SYMBOL_MAP_HPP

#include <cstddef>
#include <cstdint>
#include <string>
#include <string_view>

namespace spindle {

// Read-only view over a pregenerated `spindle.map` (full v5 method index).
// The file is memory-mapped and validated at load time; lookups are lock-free.
class SymbolMap {
public:
    SymbolMap() = default;
    ~SymbolMap();

    SymbolMap(const SymbolMap&) = delete;
    SymbolMap& operator=(const SymbolMap&) = delete;

    // Returns SPINDLE_OK on success. Failure codes:
    //   SPINDLE_ERR_IO            file open/mapping failed
    //   SPINDLE_ERR_MAPPING       invalid format/layout/checksum
    //   SPINDLE_ERR_GAME_VERSION  game id/version/module/PE identity mismatch
    int32_t Load(const std::wstring& path,
                 const std::string& expected_game_id,
                 const std::string& expected_game_version,
                 const std::string& actual_module_name,
                 uintptr_t main_base,
                 std::string& error);
    void Unload();

    bool loaded() const { return data_ != nullptr; }
    const std::wstring& path() const { return path_; }

    // Resolves:
    //   Type$$Method
    //   Type::Method
    //   Type::Method(ParamType,OtherType)   (dump C++ parameter spellings)
    //   Type$$Method@0xRVA / Type::Method(...)@0xRVA
    // Optional @0xRVA disambiguates duplicate names. A successful lookup with
    // multiple distinct RVAs returns SPINDLE_ERR_CONFLICT.
    int32_t Resolve(const char* symbol,
                    uintptr_t* out_address,
                    const char** out_signature,
                    std::string* out_detail = nullptr) const;

    std::string Stats() const;

    uint32_t record_count() const { return record_count_; }
    uint32_t prefix_count() const { return prefix_.count; }
    uint32_t method_count() const { return method_.count; }
    uint32_t param_count() const { return param_.count; }
    uint32_t type_signature_count() const { return type_signature_.count; }
    uint32_t script_method_count() const { return script_method_count_; }
    uint32_t generic_row_count() const { return generic_row_count_; }
    uint32_t generic_joined_count() const { return generic_joined_count_; }
    uint32_t generic_no_body_count() const { return generic_no_body_count_; }
    uint32_t core_target_count() const { return core_target_count_; }
    uint32_t image_size() const { return image_size_; }
    bool has_module_identity() const { return (flags_ & 0x1u) != 0; }
    uint64_t body_checksum() const {
        return (static_cast<uint64_t>(body_hash_a_) << 32) | body_hash_b_;
    }

private:
    struct StringTable {
        const uint8_t* data = nullptr;
        const uint8_t* offsets = nullptr;
        uint32_t count = 0;
        uint32_t data_size = 0;

        std::string_view At(uint32_t index) const;
        const char* CStr(uint32_t index) const;
    };
    struct Record {
        uint32_t type_id;
        uint32_t method_id;
        uint32_t param_id;
        uint32_t rva;
        uint32_t type_sig_id;
        uint32_t flags;
        uint32_t spec_index;
        uint32_t gmp_index;
        uint32_t token;
        uint32_t reserved;
        uint32_t signature_hash_a;
        uint32_t signature_hash_b;
    };

    bool ValidateTable(const StringTable& table, const char* name, std::string& error) const;
    bool FindString(const StringTable& table, std::string_view key, uint32_t* out_index) const;
    size_t RecordBound(uint32_t type_id, uint32_t method_id, bool upper) const;

    void* file_handle_ = nullptr;
    void* mapping_handle_ = nullptr;
    const uint8_t* data_ = nullptr;
    size_t size_ = 0;
    std::wstring path_;

    uint32_t flags_ = 0;
    uint32_t record_size_ = 0;
    uint32_t record_count_ = 0;
    uint32_t script_method_count_ = 0;
    uint32_t generic_row_count_ = 0;
    uint32_t generic_joined_count_ = 0;
    uint32_t generic_no_body_count_ = 0;
    uint32_t core_target_count_ = 0;
    uint32_t image_size_ = 0;
    uint32_t module_timestamp_ = 0;
    uint32_t module_file_size_ = 0;
    uint32_t body_hash_a_ = 0;
    uint32_t body_hash_b_ = 0;

    StringTable prefix_;
    StringTable method_;
    StringTable param_;
    StringTable type_signature_;
    const Record* records_ = nullptr;

    uintptr_t main_base_ = 0;
    uint32_t actual_image_size_ = 0;
    bool module_identity_ = false;
};

}  // namespace spindle

#endif
