#pragma once

// Embedded default-config helper shared by SpindleRuntime and the bundled mods.
// Defaults are compiled into each DLL as RCDATA resource 200 and materialized
// only when the target config file does not exist. Existing files (including
// empty or user-edited files) are never touched.

#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>

#include <filesystem>
#include <string>
#include <system_error>

namespace spindle::defaults {

constexpr int kDefaultConfigResourceId = 200;

enum class DefaultConfigResult {
    Existing,
    Created,
    Failed,
};

inline void SetDefaultConfigError(DWORD* out_error, DWORD error) {
    if (out_error != nullptr) *out_error = error;
}

inline DefaultConfigResult EnsureConfigFileFromResource(
    const void* module_anchor,
    const wchar_t* config_dir,
    const wchar_t* file_name,
    int resource_id,
    DWORD* out_error) {
    SetDefaultConfigError(out_error, 0);
    if (module_anchor == nullptr || config_dir == nullptr || *config_dir == L'\0' ||
        file_name == nullptr || *file_name == L'\0') {
        SetDefaultConfigError(out_error, ERROR_INVALID_PARAMETER);
        return DefaultConfigResult::Failed;
    }

    std::wstring dir(config_dir);
    while (dir.size() > 1 && (dir.back() == L'\\' || dir.back() == L'/')) dir.pop_back();
    std::wstring path = dir;
    path += L'\\';
    path += file_name;

    const DWORD attrs = GetFileAttributesW(path.c_str());
    if (attrs != INVALID_FILE_ATTRIBUTES) {
        if ((attrs & FILE_ATTRIBUTE_DIRECTORY) != 0) {
            SetDefaultConfigError(out_error, ERROR_DIRECTORY);
            return DefaultConfigResult::Failed;
        }
        return DefaultConfigResult::Existing;
    }
    const DWORD attr_error = GetLastError();
    if (attr_error != ERROR_FILE_NOT_FOUND && attr_error != ERROR_PATH_NOT_FOUND) {
        SetDefaultConfigError(out_error, attr_error);
        return DefaultConfigResult::Failed;
    }

    std::error_code dir_ec;
    std::filesystem::create_directories(std::filesystem::path(dir), dir_ec);
    if (dir_ec) {
        std::error_code check_ec;
        if (!std::filesystem::is_directory(std::filesystem::path(dir), check_ec)) {
            SetDefaultConfigError(out_error,
                dir_ec.value() != 0 ? static_cast<DWORD>(dir_ec.value()) : ERROR_PATH_NOT_FOUND);
            return DefaultConfigResult::Failed;
        }
    }

    HMODULE module = nullptr;
    if (!GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            reinterpret_cast<LPCWSTR>(module_anchor), &module) ||
        module == nullptr) {
        const DWORD error = GetLastError();
        SetDefaultConfigError(out_error, error != 0 ? error : ERROR_MOD_NOT_FOUND);
        return DefaultConfigResult::Failed;
    }

    const HRSRC resource = FindResourceW(
        module, MAKEINTRESOURCEW(resource_id), MAKEINTRESOURCEW(10));
    if (resource == nullptr) {
        const DWORD error = GetLastError();
        SetDefaultConfigError(out_error, error != 0 ? error : ERROR_RESOURCE_DATA_NOT_FOUND);
        return DefaultConfigResult::Failed;
    }
    const DWORD size = SizeofResource(module, resource);
    const HGLOBAL loaded = LoadResource(module, resource);
    const void* data = loaded != nullptr ? LockResource(loaded) : nullptr;
    if (size == 0 || data == nullptr) {
        const DWORD error = GetLastError();
        SetDefaultConfigError(out_error, error != 0 ? error : ERROR_RESOURCE_DATA_NOT_FOUND);
        return DefaultConfigResult::Failed;
    }

    HANDLE file = CreateFileW(path.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_NEW,
                              FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) {
        const DWORD error = GetLastError();
        if (error == ERROR_FILE_EXISTS) {
            SetDefaultConfigError(out_error, 0);
            return DefaultConfigResult::Existing;
        }
        SetDefaultConfigError(out_error, error);
        return DefaultConfigResult::Failed;
    }

    DWORD written = 0;
    const BOOL write_ok = WriteFile(file, data, size, &written, nullptr);
    DWORD write_error = write_ok && written == size ? 0 : GetLastError();
    if (write_ok && written != size && write_error == 0) write_error = ERROR_WRITE_FAULT;
    if (write_error == 0) FlushFileBuffers(file);
    CloseHandle(file);
    if (write_error != 0) {
        DeleteFileW(path.c_str());
        SetDefaultConfigError(out_error, write_error);
        return DefaultConfigResult::Failed;
    }
    return DefaultConfigResult::Created;
}

}  // namespace spindle::defaults
