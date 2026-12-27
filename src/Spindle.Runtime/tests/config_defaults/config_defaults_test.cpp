#include <spindle/spindle.h>

#include "default_config.hpp"

#include <windows.h>

#include <cstdint>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <string>
#include <vector>

namespace {

std::vector<std::string> g_logs;
int g_failures = 0;

void RecordFailure(const std::string& message) {
    ++g_failures;
    std::cerr << "FAIL: " << message << "\n";
}

std::string Narrow(const wchar_t* text) {
    if (text == nullptr) return "(null)";
    const int length = WideCharToMultiByte(CP_UTF8, 0, text, -1, nullptr, 0, nullptr, nullptr);
    if (length <= 1) return std::string();
    std::string out(static_cast<size_t>(length - 1), '\0');
    WideCharToMultiByte(CP_UTF8, 0, text, -1, out.data(), length, nullptr, nullptr);
    return out;
}

bool ReadFileBytes(const std::wstring& path, std::vector<unsigned char>& out) {
    out.clear();
    std::ifstream file(std::filesystem::path(path), std::ios::binary);
    if (!file) return false;
    file.seekg(0, std::ios::end);
    const std::streamoff size = file.tellg();
    if (size < 0) return false;
    file.seekg(0, std::ios::beg);
    out.resize(static_cast<size_t>(size));
    if (!out.empty()) file.read(reinterpret_cast<char*>(out.data()), size);
    return file.good() || file.eof();
}

bool WriteFileBytes(const std::wstring& path, const std::string& data) {
    HANDLE file = CreateFileW(path.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS,
                              FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) return false;
    DWORD written = 0;
    const BOOL ok = data.empty() || WriteFile(file, data.data(), static_cast<DWORD>(data.size()), &written, nullptr);
    CloseHandle(file);
    return ok && written == data.size();
}

std::vector<unsigned char> ReadEmbeddedResource(const std::wstring& dll_path, UINT resource_id) {
    std::vector<unsigned char> bytes;
    HMODULE module = LoadLibraryExW(dll_path.c_str(), nullptr, LOAD_LIBRARY_AS_DATAFILE);
    if (module == nullptr) return bytes;
    const HRSRC resource = FindResourceW(module, MAKEINTRESOURCEW(resource_id), MAKEINTRESOURCEW(10));
    if (resource != nullptr) {
        const DWORD size = SizeofResource(module, resource);
        const HGLOBAL loaded = size > 0 ? LoadResource(module, resource) : nullptr;
        const void* data = loaded != nullptr ? LockResource(loaded) : nullptr;
        if (data != nullptr && size > 0) {
            const auto* first = static_cast<const unsigned char*>(data);
            bytes.assign(first, first + size);
        }
    }
    FreeLibrary(module);
    return bytes;
}

bool HasLogContaining(const char* needle) {
    for (const std::string& line : g_logs) {
        if (line.find(needle) != std::string::npos) return true;
    }
    return false;
}

void SPINDLE_CALL StubLog(const SpindleModContext*, int32_t, const char* message) {
    if (message != nullptr) g_logs.emplace_back(message);
}

int32_t SPINDLE_CALL StubResolve(const SpindleModContext*, const char*, uintptr_t* out_address,
                                 const char** out_signature) {
    if (out_address != nullptr) *out_address = 0;
    if (out_signature != nullptr) *out_signature = nullptr;
    return SPINDLE_ERR_NOT_FOUND;
}

int32_t SPINDLE_CALL StubHookAttach(const SpindleModContext*, const char*, void*, void** out_original,
                                    const SpindleHookOptions*, SpindleHookHandle* out_handle) {
    if (out_original != nullptr) *out_original = nullptr;
    if (out_handle != nullptr) *out_handle = 0;
    return SPINDLE_ERR_MAPPING;
}

int32_t SPINDLE_CALL StubHookAttachInstruction(const SpindleModContext*, const char*,
                                               SpindleInstructionHookCallback,
                                               const SpindleHookOptions*, SpindleHookHandle* out_handle) {
    if (out_handle != nullptr) *out_handle = 0;
    return SPINDLE_ERR_MAPPING;
}

int32_t SPINDLE_CALL StubHookAttachApi(const SpindleModContext*, const char*, const char*, void*,
                                       void** out_original, const SpindleHookOptions*,
                                       SpindleHookHandle* out_handle) {
    if (out_original != nullptr) *out_original = nullptr;
    if (out_handle != nullptr) *out_handle = 0;
    return SPINDLE_ERR_MAPPING;
}

int32_t SPINDLE_CALL StubEventSubscribe(const SpindleModContext*, const char*, SpindleEventCallback,
                                        void*, int32_t, SpindleSubscription* out_subscription) {
    if (out_subscription != nullptr) *out_subscription = 0;
    return SPINDLE_OK;
}

int32_t SPINDLE_CALL StubUnsupported(SpindleHookHandle) { return SPINDLE_ERR_UNSUPPORTED; }
int32_t SPINDLE_CALL StubEventEmit(const SpindleModContext*, const char*, const void*, size_t) {
    return SPINDLE_OK;
}

struct ModCase {
    const wchar_t* label;
    const wchar_t* dll;
    const wchar_t* template_path;
    const wchar_t* mod_id;
    const wchar_t* config_file;
};

bool BytesEqual(const std::vector<unsigned char>& a, const std::vector<unsigned char>& b) {
    return a.size() == b.size() && (a.empty() || std::memcmp(a.data(), b.data(), a.size()) == 0);
}

bool VerifyResource(const wchar_t* label, const std::wstring& dll, const std::wstring& template_path) {
    std::vector<unsigned char> expected;
    if (!ReadFileBytes(template_path, expected)) {
        RecordFailure(std::string("cannot read template for ") + Narrow(label));
        return false;
    }
    const std::vector<unsigned char> actual =
        ReadEmbeddedResource(dll, static_cast<UINT>(spindle::defaults::kDefaultConfigResourceId));
    if (!BytesEqual(expected, actual)) {
        RecordFailure(std::string("embedded default resource mismatch for ") + Narrow(label) +
                      " (expected " + std::to_string(expected.size()) + " bytes, got " +
                      std::to_string(actual.size()) + ")");
        return false;
    }
    return true;
}

void ExerciseMod(const ModCase& mod, const std::filesystem::path& test_root) {
    const std::wstring dll = mod.dll;
    HMODULE module = LoadLibraryW(dll.c_str());
    if (module == nullptr) {
        RecordFailure("LoadLibraryW failed for " + Narrow(mod.label) +
                      " (win32=" + std::to_string(GetLastError()) + ")");
        return;
    }
    using MainFn = void (SPINDLE_CALL*)(const SpindleModContext*);
    const auto main_fn = reinterpret_cast<MainFn>(GetProcAddress(module, "spindle_main"));
    if (main_fn == nullptr) {
        RecordFailure("missing spindle_main export in " + Narrow(mod.label));
        FreeLibrary(module);
        return;
    }

    SpindleApi api{};
    api.struct_size = sizeof(api);
    api.abi_version = SPINDLE_MOD_ABI_VERSION;
    api.log = &StubLog;
    api.resolve_symbol = &StubResolve;
    api.hook_attach = &StubHookAttach;
    api.hook_enable = &StubUnsupported;
    api.hook_disable = &StubUnsupported;
    api.hook_remove = &StubUnsupported;
    api.event_subscribe = &StubEventSubscribe;
    api.event_unsubscribe = &StubUnsupported;
    api.event_emit = &StubEventEmit;
    api.mod_symbol = nullptr;
    api.hook_attach_instruction = &StubHookAttachInstruction;
    api.hook_attach_api = &StubHookAttachApi;

    std::vector<unsigned char> expected;
    if (!ReadFileBytes(mod.template_path, expected)) {
        RecordFailure("cannot read template for " + Narrow(mod.label));
        FreeLibrary(module);
        return;
    }

    const std::wstring label_wide = mod.label;
    const std::wstring id_wide = mod.mod_id;
    const std::string id_narrow = Narrow(mod.mod_id);
    const std::wstring mod_dir = (test_root / L"mods" / id_wide).wstring();

    // Case 1: config dir and file are absent -> plugin creates dir + default file.
    const std::wstring missing_dir =
        (test_root / L"missing" / label_wide / L"config" / L"mods" / id_wide).wstring();
    const std::wstring missing_file = missing_dir + L"\\" + mod.config_file;

    SpindleModContext missing_context{};
    missing_context.struct_size = sizeof(missing_context);
    missing_context.abi_version = SPINDLE_MOD_ABI_VERSION;
    missing_context.id = id_narrow.c_str();
    missing_context.version = "0.1.0";
    missing_context.mod_dir = mod_dir.c_str();
    missing_context.config_dir = missing_dir.c_str();
    missing_context.api = &api;
    missing_context.adapter_api = nullptr;

    // unlock's spindle_main redirects std::cout/std::cerr to its own log bridge;
    // restore the original streambufs before unloading or printing.
    auto* old_cout = std::cout.rdbuf();
    auto* old_cerr = std::cerr.rdbuf();

    g_logs.clear();
    main_fn(&missing_context);

    bool missing_ok = true;
    std::vector<unsigned char> generated;
    if (!std::filesystem::is_regular_file(std::filesystem::path(missing_file))) {
        missing_ok = false;
        RecordFailure(Narrow(mod.label) + ": default config was not created");
    } else if (!ReadFileBytes(missing_file, generated) || !BytesEqual(generated, expected)) {
        missing_ok = false;
        RecordFailure(Narrow(mod.label) + ": generated config does not match template");
    }
    if (missing_ok && !HasLogContaining("created default config")) {
        RecordFailure(Narrow(mod.label) + ": missing 'created default config' log");
    }

    // Case 2: existing config file must be preserved byte-for-byte.
    const std::wstring existing_dir =
        (test_root / L"existing" / label_wide / L"config" / L"mods" / id_wide).wstring();
    const std::wstring existing_file = existing_dir + L"\\" + mod.config_file;
    std::error_code ec;
    std::filesystem::create_directories(std::filesystem::path(existing_dir), ec);
    const std::string sentinel = "# user-edited config sentinel\nkey=value\n";
    if (ec || !WriteFileBytes(existing_file, sentinel)) {
        RecordFailure(Narrow(mod.label) + ": failed to prepare existing config fixture");
    } else {
        SpindleModContext existing_context = missing_context;
        existing_context.config_dir = existing_dir.c_str();
        g_logs.clear();
        main_fn(&existing_context);
        std::vector<unsigned char> after;
        if (!ReadFileBytes(existing_file, after) ||
            after.size() != sentinel.size() ||
            std::memcmp(after.data(), sentinel.data(), sentinel.size()) != 0) {
            RecordFailure(Narrow(mod.label) + ": existing config was overwritten");
        }
        if (HasLogContaining("created default config")) {
            RecordFailure(Narrow(mod.label) + ": logged creation for an existing config");
        }
    }

    std::cout.rdbuf(old_cout);
    std::cerr.rdbuf(old_cerr);
    FreeLibrary(module);
}

}  // namespace

int wmain(int argc, wchar_t** argv) {
    if (argc != 9) {
        std::cerr << "usage: SpindleTestConfigDefaults.exe <runtime.dll> <loader_ui.txt> "
                     "<fps.dll> <fps_unlock.txt> <freecam.dll> <freecam.txt> "
                     "<unlock.dll> <unlock.txt>\n";
        return 2;
    }

    wchar_t temp_dir[MAX_PATH]{};
    const DWORD temp_len = GetTempPathW(MAX_PATH, temp_dir);
    if (temp_len == 0 || temp_len >= MAX_PATH) {
        std::cerr << "GetTempPathW failed\n";
        return 2;
    }
    const std::wstring root_name = L"spindle_config_defaults_test_" +
        std::to_wstring(GetCurrentProcessId()) + L"_" + std::to_wstring(GetTickCount64());
    const std::filesystem::path test_root = std::filesystem::path(temp_dir) / root_name;
    std::error_code ec;
    std::filesystem::remove_all(test_root, ec);
    std::filesystem::create_directories(test_root, ec);
    if (ec) {
        std::cerr << "failed to create temp test root\n";
        return 2;
    }

    const std::wstring runtime_dll = argv[1];
    const std::wstring runtime_template = argv[2];
    const ModCase mods[] = {
        {L"fps_unlock", argv[3], argv[4], L"spindle.sample.fps_unlock", L"fps_unlock.txt"},
        {L"freecam", argv[5], argv[6], L"spindle.sample.freecam", L"freecam.txt"},
        {L"unlock", argv[7], argv[8], L"spindle.unlock", L"unlock.txt"},
    };

    VerifyResource(L"SpindleRuntime.dll", runtime_dll, runtime_template);
    for (const ModCase& mod : mods) {
        VerifyResource(mod.label, mod.dll, mod.template_path);
        ExerciseMod(mod, test_root);
    }

    std::filesystem::remove_all(test_root, ec);
    if (g_failures != 0) {
        std::cerr << "CONFIG DEFAULTS TEST FAILED: " << g_failures << " failure(s)\n";
        return 1;
    }
    std::cout << "CONFIG DEFAULTS TEST PASS: 4 embedded resources match templates; "
                 "3 mods create missing configs and preserve existing files\n";
    return 0;
}
