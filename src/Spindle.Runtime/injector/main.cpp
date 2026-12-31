#include "spindle_runtime.h"
#include "spindle_json.hpp"
#include "spindle_util.hpp"

#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <shellapi.h>
#include <windows.h>

#include <algorithm>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cwchar>
#include <string>
#include <string_view>
#include <vector>

using namespace spindle;

namespace {

constexpr char kInjectorVersion[] = "0.1.0";
constexpr uint32_t kRequestSchemaVersion = 1;
constexpr int kProgressTotalStages = 8;

struct ProgressReporter {
    std::wstring path;
    std::string stage = "prepare";
    int index = 0;
    int percent = 0;

    void Configure(const std::wstring& progress_path) { path = progress_path; }

    void Write(const char* state, std::string_view message) const {
        if (path.empty()) return;
        json::Value root = json::Value::MakeObject();
        root.Set("state", state != nullptr ? state : "running");
        root.Set("stage", stage);
        root.Set("index", static_cast<int64_t>(index));
        root.Set("total", static_cast<int64_t>(kProgressTotalStages));
        root.Set("percent", static_cast<int64_t>(percent));
        root.Set("message", std::string(message));
        root.Set("timestampMs", static_cast<int64_t>(util::UnixTimeMs()));
        util::WriteTextFileAtomic(path, json::Dump(root, 2) + "\n");
    }

    void Emit(const char* stage_id, int stage_index, int stage_percent, std::string_view message,
              const char* state = "running") {
        stage = stage_id != nullptr ? stage_id : "";
        index = stage_index;
        percent = stage_percent;
        Write(state, message);
    }

    void Fail(std::string_view message) { Write("failed", message); }
};

ProgressReporter g_progress;

struct LaunchRequest {
    std::string schema_error;
    std::wstring request_path;
    std::wstring request_dir;
    std::wstring target_exe;
    std::wstring working_directory;
    std::vector<std::wstring> arguments;
    std::wstring runtime_dir;
    std::wstring adapter_dir;
    std::wstring adapter_module;
    std::wstring mods_dir;
    std::wstring config_dir;
    std::wstring log_dir;
    std::wstring mapping_dir;
    std::wstring result_path;
    std::string game_id;
    std::string game_version;
    uint32_t timeout_ms = 30000;
};

struct InjectionError {
    int32_t code = SPINDLE_OK;
    std::string stage;
    std::string message;
};

void PrintUsage() {
    std::fwprintf(stderr,
                  L"SpindleInjector %hs\n"
                  L"Usage: SpindleInjector.exe --request <launch.request.json> [--progress <progress.json>]\n"
                  L"       SpindleInjector.exe --version\n",
                  kInjectorVersion);
}

bool EndsWith(const std::wstring& s, const std::wstring& suffix) {
    if (s.size() < suffix.size()) return false;
    return util::EqualsNoCase(std::wstring_view(s).substr(s.size() - suffix.size()), suffix);
}

std::wstring DefaultResultPath(const std::wstring& request_path) {
    std::wstring dir = util::DirName(request_path);
    std::wstring name = util::FileName(request_path);
    const std::wstring suffix = L".request.json";
    if (EndsWith(name, suffix)) {
        name.resize(name.size() - suffix.size());
        name += L".result.json";
    } else {
        name += L".result.json";
    }
    return util::JoinPath(dir, name);
}

std::wstring ResolveRequestPath(const std::wstring& value, const std::wstring& base_dir) {
    if (value.empty()) return std::wstring();
    std::wstring full = util::FullPath(util::IsSeparator(value[0]) || (value.size() > 2 && value[1] == L':')
                                          ? value
                                          : util::JoinPath(base_dir, value));
    return full;
}

std::wstring QuoteArgument(const std::wstring& arg) {
    std::wstring out;
    out.reserve(arg.size() + 8);
    out.push_back(L'"');
    size_t backslashes = 0;
    for (wchar_t c : arg) {
        if (c == L'\\') {
            ++backslashes;
        } else if (c == L'"') {
            out.append(backslashes * 2 + 1, L'\\');
            out.push_back(L'"');
            backslashes = 0;
        } else {
            out.append(backslashes, L'\\');
            backslashes = 0;
            out.push_back(c);
        }
    }
    out.append(backslashes * 2, L'\\');
    out.push_back(L'"');
    return out;
}

std::wstring BuildCommandLine(const std::wstring& exe, const std::vector<std::wstring>& args) {
    std::wstring command = QuoteArgument(exe);
    for (const auto& arg : args) {
        command.push_back(L' ');
        command += QuoteArgument(arg);
    }
    return command;
}

bool WriteResultJson(const LaunchRequest& request, bool preserve_existing, bool ok, const char* status,
                     const char* stage, int32_t code, const std::string& message, DWORD pid,
                     const std::string& injection_path, bool resumed, bool target_terminated,
                     int32_t runtime_status_code, const std::wstring& runtime_dll,
                     const std::wstring& target_exe, const std::wstring& adapter_module) {
    if (request.result_path.empty()) return false;

    json::Value root = json::Value::MakeObject({});
    json::Value existing;
    std::string existing_text;
    std::string parse_error;
    bool used_existing = false;
    if (preserve_existing && util::ReadTextFile(request.result_path, existing_text)) {
        if (json::Parse(existing_text, existing, parse_error) && existing.IsObject()) {
            root = std::move(existing);
            used_existing = true;
        }
    }
    if (!used_existing) {
        root = json::Value::MakeObject({});
        root.Set("runtimeVersion", kInjectorVersion);
        root.Set("gameId", request.game_id);
        root.Set("gameVersion", request.game_version);
        root.Set("adapter", json::Value(nullptr));
        root.Set("mods", json::Value::MakeArray());
        root.Set("loadedMods", static_cast<int64_t>(0));
    }

    root.Set("schemaVersion", static_cast<int64_t>(kRequestSchemaVersion));
    root.Set("ok", ok);
    root.Set("status", status != nullptr ? status : (ok ? "ready" : "failed"));
    root.Set("stage", stage != nullptr ? stage : "");
    root.Set("statusCode", static_cast<int64_t>(code));
    if (!message.empty() || !root.Find("message")) root.Set("message", message);
    root.Set("pid", static_cast<int64_t>(pid));
    root.Set("targetExe", util::WideToUtf8(target_exe));
    root.Set("requestPath", util::WideToUtf8(request.request_path));
    root.Set("runtimeDll", util::WideToUtf8(runtime_dll));
    root.Set("adapterModule", util::WideToUtf8(adapter_module));
    root.Set("injectionPath", injection_path);
    root.Set("resumed", resumed);
    root.Set("targetTerminated", target_terminated);
    root.Set("injectorVersion", kInjectorVersion);
    root.Set("resultTimestampMs", static_cast<int64_t>(util::UnixTimeMs()));
    if (runtime_status_code != 0) root.Set("runtimeStatusCode", static_cast<int64_t>(runtime_status_code));

    std::string text = json::Dump(root, 2) + "\n";
    return util::WriteTextFileAtomic(request.result_path, text);
}

bool ParseRequest(const std::wstring& request_path, LaunchRequest& out, InjectionError& error) {
    out = LaunchRequest{};
    out.request_path = util::FullPath(request_path);
    out.request_dir = util::DirName(out.request_path);
    out.result_path = DefaultResultPath(out.request_path);

    std::string text;
    if (!util::ReadTextFile(out.request_path, text)) {
        error = {SPINDLE_ERR_IO, "read_request",
                 util::FormatString("failed to read request file %ls: %s", out.request_path.c_str(),
                                    util::Win32ErrorMessage(GetLastError()).c_str())};
        return false;
    }
    json::Value root;
    std::string parse_error;
    if (!json::Parse(text, root, parse_error)) {
        error = {SPINDLE_ERR_PARSE, "parse_request", "request JSON parse failed: " + parse_error};
        return false;
    }
    if (!root.IsObject()) {
        error = {SPINDLE_ERR_PARSE, "parse_request", "request root must be an object"};
        return false;
    }
    if (root.GetInt("schemaVersion", -1) != 1) {
        error = {SPINDLE_ERR_PARSE, "parse_request", "unsupported launch request schemaVersion"};
        return false;
    }

    auto get_path = [&](const char* key, bool required, bool& ok) -> std::wstring {
        const json::Value* value = root.Find(key);
        if (value == nullptr || value->IsNull()) {
            if (required) {
                error = {SPINDLE_ERR_INVALID_ARGUMENT, "parse_request",
                         util::FormatString("request field '%s' is required", key)};
                ok = false;
            }
            return std::wstring();
        }
        if (!value->IsString() || value->AsString().empty()) {
            error = {SPINDLE_ERR_INVALID_ARGUMENT, "parse_request",
                     util::FormatString("request field '%s' must be a non-empty string", key)};
            ok = false;
            return std::wstring();
        }
        return ResolveRequestPath(util::Utf8ToWide(value->AsString()), out.request_dir);
    };

    bool ok = true;
    out.target_exe = get_path("targetExe", true, ok);
    if (!ok) return false;
    out.working_directory = get_path("workingDirectory", false, ok);
    if (!ok) return false;
    out.runtime_dir = get_path("runtimeDir", false, ok);
    if (!ok) return false;
    if (out.runtime_dir.empty()) out.runtime_dir = util::ModuleDir(nullptr);
    out.adapter_dir = get_path("adapterDir", false, ok);
    if (!ok) return false;
    out.mods_dir = get_path("modsDir", false, ok);
    if (!ok) return false;
    out.config_dir = get_path("configDir", false, ok);
    if (!ok) return false;
    out.log_dir = get_path("logDir", false, ok);
    if (!ok) return false;
    out.mapping_dir = get_path("mappingDir", false, ok);
    if (!ok) return false;
    out.result_path = get_path("resultPath", false, ok);
    if (!ok) return false;
    if (out.result_path.empty()) out.result_path = DefaultResultPath(out.request_path);

    if (const json::Value* value = root.Find("adapterModule"); value != nullptr && !value->IsNull()) {
        if (!value->IsString()) {
            error = {SPINDLE_ERR_INVALID_ARGUMENT, "parse_request", "request field 'adapterModule' must be a string"};
            return false;
        }
        out.adapter_module = util::Utf8ToWide(value->AsString());
    }
    out.game_id = root.GetString("gameId");
    out.game_version = root.GetString("gameVersion");
    if (out.game_id.empty() || out.game_version.empty()) {
        error = {SPINDLE_ERR_INVALID_ARGUMENT, "parse_request", "request fields 'gameId' and 'gameVersion' are required"};
        return false;
    }
    int64_t timeout = root.GetInt("timeoutMs", 30000);
    if (timeout < 1000) timeout = 1000;
    if (timeout > 300000) timeout = 300000;
    out.timeout_ms = static_cast<uint32_t>(timeout);

    if (const json::Value* args = root.Find("arguments"); args != nullptr && !args->IsNull()) {
        if (!args->IsArray()) {
            error = {SPINDLE_ERR_INVALID_ARGUMENT, "parse_request", "request field 'arguments' must be an array"};
            return false;
        }
        for (const auto& item : args->AsArray()) {
            if (!item.IsString()) {
                error = {SPINDLE_ERR_INVALID_ARGUMENT, "parse_request", "request arguments must be strings"};
                return false;
            }
            out.arguments.push_back(util::Utf8ToWide(item.AsString()));
        }
    }
    if (out.working_directory.empty()) out.working_directory = util::DirName(out.target_exe);
    return true;
}

bool WriteRemoteString(HANDLE process, const std::wstring& text, std::vector<LPVOID>& allocations,
                       LPCWSTR* out_remote) {
    *out_remote = nullptr;
    if (text.empty()) return true;
    size_t bytes = (text.size() + 1) * sizeof(wchar_t);
    LPVOID remote = VirtualAllocEx(process, nullptr, bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (remote == nullptr) return false;
    if (!WriteProcessMemory(process, remote, text.c_str(), bytes, nullptr)) {
        VirtualFreeEx(process, remote, 0, MEM_RELEASE);
        return false;
    }
    allocations.push_back(remote);
    *out_remote = static_cast<LPCWSTR>(remote);
    return true;
}

bool WriteRemoteUtf8(HANDLE process, const std::string& text, std::vector<LPVOID>& allocations,
                     LPCSTR* out_remote) {
    *out_remote = nullptr;
    if (text.empty()) return true;
    size_t bytes = text.size() + 1;
    LPVOID remote = VirtualAllocEx(process, nullptr, bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (remote == nullptr) return false;
    if (!WriteProcessMemory(process, remote, text.c_str(), bytes, nullptr)) {
        VirtualFreeEx(process, remote, 0, MEM_RELEASE);
        return false;
    }
    allocations.push_back(remote);
    *out_remote = static_cast<LPCSTR>(remote);
    return true;
}

DWORD RemainingMs(ULONGLONG deadline) {
    ULONGLONG now = GetTickCount64();
    if (now >= deadline) return 0;
    ULONGLONG remaining = deadline - now;
    return remaining > 0x7FFFFFFF ? 0x7FFFFFFF : static_cast<DWORD>(remaining);
}

bool WaitRemoteThread(HANDLE thread, HANDLE process, ULONGLONG deadline, InjectionError& error,
                      const char* stage) {
    DWORD remaining = RemainingMs(deadline);
    if (remaining == 0) {
        error = {SPINDLE_ERR_TIMEOUT, stage, "injection timed out before remote thread was waited on"};
        return false;
    }
    DWORD wait = WaitForSingleObject(thread, remaining);
    if (wait == WAIT_TIMEOUT) {
        error = {SPINDLE_ERR_TIMEOUT, stage, "remote thread timed out"};
        return false;
    }
    if (wait == WAIT_FAILED) {
        error = {SPINDLE_ERR_INJECTION, stage,
                 "WaitForSingleObject failed: " + util::Win32ErrorMessage(GetLastError())};
        return false;
    }
    if (WaitForSingleObject(process, 0) == WAIT_OBJECT_0) {
        DWORD exit_code = 0;
        GetExitCodeProcess(process, &exit_code);
        error = {SPINDLE_ERR_INJECTION, stage,
                 util::FormatString("target process exited during injection (exit code %lu)", exit_code)};
        return false;
    }
    return true;
}

int32_t InjectRuntime(const LaunchRequest& request, PROCESS_INFORMATION& pi, ULONGLONG deadline,
                      InjectionError& error, bool& resumed, bool& terminated, std::wstring& runtime_dll_out) {
    (void)terminated;
    g_progress.Emit("locate_runtime", 2, 18, "Locating runtime");
    runtime_dll_out = util::JoinPath(request.runtime_dir, L"SpindleRuntime.dll");
    if (!util::IsPathInside(request.runtime_dir, runtime_dll_out) || GetFileAttributesW(runtime_dll_out.c_str()) == INVALID_FILE_ATTRIBUTES) {
        error = {SPINDLE_ERR_NOT_FOUND, "locate_runtime",
                 util::FormatString("SpindleRuntime.dll not found in %ls", request.runtime_dir.c_str())};
        return error.code;
    }
    if (GetFileAttributesW(request.target_exe.c_str()) == INVALID_FILE_ATTRIBUTES) {
        error = {SPINDLE_ERR_NOT_FOUND, "create_process",
                 util::FormatString("target executable not found: %ls", request.target_exe.c_str())};
        return error.code;
    }

    std::wstring command_line = BuildCommandLine(request.target_exe, request.arguments);
    std::vector<wchar_t> mutable_command(command_line.begin(), command_line.end());
    mutable_command.push_back(L'\0');
    std::wstring working_dir = request.working_directory.empty() ? util::DirName(request.target_exe)
                                                                 : request.working_directory;

    g_progress.Emit("create_process", 3, 32, "Starting game process");
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    pi = PROCESS_INFORMATION{};
    if (!CreateProcessW(request.target_exe.c_str(), mutable_command.data(), nullptr, nullptr, FALSE,
                        CREATE_SUSPENDED, nullptr, working_dir.c_str(), &startup, &pi)) {
        DWORD last_error = GetLastError();
        if (last_error == ERROR_ELEVATION_REQUIRED) {
            error = {SPINDLE_ERR_INJECTION, "elevation_required",
                     "target requires an elevated injector process"};
            return error.code;
        }
        error = {SPINDLE_ERR_INJECTION, "create_process",
                 util::FormatString("CreateProcessW failed for %ls: %s", request.target_exe.c_str(),
                                    util::Win32ErrorMessage(last_error).c_str())};
        return error.code;
    }

    std::vector<LPVOID> remote_allocations;
    auto free_remote = [&]() {
        for (LPVOID ptr : remote_allocations) {
            if (ptr != nullptr) VirtualFreeEx(pi.hProcess, ptr, 0, MEM_RELEASE);
        }
        remote_allocations.clear();
    };

    g_progress.Emit("load_runtime", 4, 48, "Mapping modules");
    // Step 1: remote LoadLibraryW(SpindleRuntime.dll)
    std::wstring runtime_dll_full = util::FullPath(runtime_dll_out);
    LPCWSTR remote_dll_path = nullptr;
    if (!WriteRemoteString(pi.hProcess, runtime_dll_full, remote_allocations, &remote_dll_path)) {
        error = {SPINDLE_ERR_INJECTION, "remote_path",
                 "failed to write runtime path into target: " + util::Win32ErrorMessage(GetLastError())};
        free_remote();
        return error.code;
    }

    HMODULE local_kernel32 = GetModuleHandleW(L"kernel32.dll");
    FARPROC local_load_library = local_kernel32 != nullptr ? GetProcAddress(local_kernel32, "LoadLibraryW") : nullptr;
    if (local_load_library == nullptr) {
        error = {SPINDLE_ERR_INJECTION, "resolve_load_library",
                 "failed to resolve local kernel32!LoadLibraryW"};
        free_remote();
        return error.code;
    }

    // Remote stub:
    //   sub rsp, 0x28
    //   mov rax, <LoadLibraryW>
    //   mov rcx, <remote_dll_path>
    //   call rax
    //   mov rcx, <remote_module_slot>
    //   mov [rcx], rax
    //   add rsp, 0x28
    //   ret
    // The exit code of a remote thread on x64 is only a DWORD, so the full
    // HMODULE is written back into target memory explicitly.
    LPVOID remote_module_slot = VirtualAllocEx(pi.hProcess, nullptr, sizeof(uint64_t),
                                               MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (remote_module_slot == nullptr) {
        error = {SPINDLE_ERR_INJECTION, "remote_load_library",
                 "failed to allocate remote module result slot: " + util::Win32ErrorMessage(GetLastError())};
        free_remote();
        return error.code;
    }
    remote_allocations.push_back(remote_module_slot);
    uint64_t zero = 0;
    WriteProcessMemory(pi.hProcess, remote_module_slot, &zero, sizeof(zero), nullptr);

    std::vector<uint8_t> stub;
    auto emit = [&stub](std::initializer_list<uint8_t> bytes) { stub.insert(stub.end(), bytes.begin(), bytes.end()); };
    auto emit_u64 = [&stub](uint64_t value) {
        for (int i = 0; i < 8; ++i) stub.push_back(static_cast<uint8_t>((value >> (i * 8)) & 0xFF));
    };
    emit({0x48, 0x83, 0xEC, 0x28});
    emit({0x48, 0xB8});
    emit_u64(static_cast<uint64_t>(reinterpret_cast<uintptr_t>(local_load_library)));
    emit({0x48, 0xB9});
    emit_u64(static_cast<uint64_t>(reinterpret_cast<uintptr_t>(remote_dll_path)));
    emit({0xFF, 0xD0});
    emit({0x48, 0xB9});
    emit_u64(static_cast<uint64_t>(reinterpret_cast<uintptr_t>(remote_module_slot)));
    emit({0x48, 0x89, 0x01});
    emit({0x48, 0x83, 0xC4, 0x28});
    emit({0xC3});

    LPVOID remote_stub = VirtualAllocEx(pi.hProcess, nullptr, stub.size(),
                                         MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    if (remote_stub == nullptr || !WriteProcessMemory(pi.hProcess, remote_stub, stub.data(), stub.size(), nullptr)) {
        error = {SPINDLE_ERR_INJECTION, "remote_load_library",
                 "failed to write remote LoadLibrary stub: " + util::Win32ErrorMessage(GetLastError())};
        free_remote();
        return error.code;
    }
    remote_allocations.push_back(remote_stub);

    HANDLE load_thread = CreateRemoteThread(pi.hProcess, nullptr, 0,
                                            reinterpret_cast<LPTHREAD_START_ROUTINE>(remote_stub),
                                            nullptr, 0, nullptr);
    if (load_thread == nullptr) {
        error = {SPINDLE_ERR_INJECTION, "remote_load_library",
                 "CreateRemoteThread(LoadLibraryW stub) failed: " + util::Win32ErrorMessage(GetLastError())};
        free_remote();
        return error.code;
    }
    if (!WaitRemoteThread(load_thread, pi.hProcess, deadline, error, "remote_load_library")) {
        CloseHandle(load_thread);
        free_remote();
        return error.code;
    }
    DWORD load_exit = 0;
    GetExitCodeThread(load_thread, &load_exit);
    CloseHandle(load_thread);

    uint64_t remote_module_value = 0;
    if (!ReadProcessMemory(pi.hProcess, remote_module_slot, &remote_module_value, sizeof(remote_module_value), nullptr)) {
        error = {SPINDLE_ERR_INJECTION, "remote_load_library",
                 "failed to read remote module handle: " + util::Win32ErrorMessage(GetLastError())};
        free_remote();
        return error.code;
    }
    free_remote();
    uintptr_t remote_runtime_base = static_cast<uintptr_t>(remote_module_value);
    if (remote_runtime_base == 0) {
        error = {SPINDLE_ERR_INJECTION, "remote_load_library",
                 util::FormatString("LoadLibraryW(SpindleRuntime.dll) failed in target (thread exit %lu)",
                                    static_cast<unsigned long>(load_exit))};
        return error.code;
    }

    // Step 2: resolve SpindleRuntimeInitialize RVA using a non-executing image mapping.
    HMODULE local_runtime = LoadLibraryExW(runtime_dll_full.c_str(), nullptr, DONT_RESOLVE_DLL_REFERENCES);
    if (local_runtime == nullptr) {
        error = {SPINDLE_ERR_INJECTION, "resolve_runtime_export",
                 util::FormatString("failed to load runtime DLL locally for export lookup: %s",
                                    util::Win32ErrorMessage(GetLastError()).c_str())};
        return error.code;
    }
    FARPROC local_initialize = GetProcAddress(local_runtime, SPINDLE_RUNTIME_INIT_EXPORT);
    if (local_initialize == nullptr) {
        FreeLibrary(local_runtime);
        error = {SPINDLE_ERR_ABI, "resolve_runtime_export", "SpindleRuntimeInitialize export not found"};
        return error.code;
    }
    uintptr_t export_rva = reinterpret_cast<uintptr_t>(local_initialize) - reinterpret_cast<uintptr_t>(local_runtime);
    FreeLibrary(local_runtime);
    uintptr_t remote_initialize = remote_runtime_base + export_rva;

    g_progress.Emit("init_bridge", 5, 64, "Initializing bridge");
    // Step 3: build SpindleRuntimeInitParams in the target address space.
    SpindleRuntimeInitParams params{};
    params.struct_size = sizeof(SpindleRuntimeInitParams);
    params.abi_version = SPINDLE_RUNTIME_ABI_VERSION;
    params.request_path = nullptr;
    params.runtime_dir = nullptr;
    params.adapter_dir = nullptr;
    params.mods_dir = nullptr;
    params.config_dir = nullptr;
    params.log_dir = nullptr;
    params.game_id = nullptr;
    params.game_version = nullptr;
    params.mapping_dir = nullptr;
    params.result_path = nullptr;
    params.adapter_module = nullptr;

    if (!WriteRemoteString(pi.hProcess, request.request_path, remote_allocations, &params.request_path) ||
        !WriteRemoteString(pi.hProcess, request.runtime_dir, remote_allocations, &params.runtime_dir) ||
        !WriteRemoteString(pi.hProcess, request.adapter_dir, remote_allocations, &params.adapter_dir) ||
        !WriteRemoteString(pi.hProcess, request.mods_dir, remote_allocations, &params.mods_dir) ||
        !WriteRemoteString(pi.hProcess, request.config_dir, remote_allocations, &params.config_dir) ||
        !WriteRemoteString(pi.hProcess, request.log_dir, remote_allocations, &params.log_dir) ||
        !WriteRemoteString(pi.hProcess, request.mapping_dir, remote_allocations, &params.mapping_dir) ||
        !WriteRemoteString(pi.hProcess, request.result_path, remote_allocations, &params.result_path) ||
        !WriteRemoteString(pi.hProcess, request.adapter_module, remote_allocations, &params.adapter_module) ||
        !WriteRemoteUtf8(pi.hProcess, request.game_id, remote_allocations,
                         const_cast<LPCSTR*>(&params.game_id)) ||
        !WriteRemoteUtf8(pi.hProcess, request.game_version, remote_allocations,
                         const_cast<LPCSTR*>(&params.game_version))) {
        error = {SPINDLE_ERR_INJECTION, "remote_params",
                 "failed to write runtime init parameters into target: " + util::Win32ErrorMessage(GetLastError())};
        free_remote();
        return error.code;
    }

    LPVOID remote_params = VirtualAllocEx(pi.hProcess, nullptr, sizeof(params), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if (remote_params == nullptr || !WriteProcessMemory(pi.hProcess, remote_params, &params, sizeof(params), nullptr)) {
        error = {SPINDLE_ERR_INJECTION, "remote_params",
                 "failed to allocate/write runtime init parameter block: " + util::Win32ErrorMessage(GetLastError())};
        free_remote();
        return error.code;
    }
    remote_allocations.push_back(remote_params);

    g_progress.Emit("attach_hooks", 6, 82, "Attaching hooks");
    HANDLE init_thread = CreateRemoteThread(pi.hProcess, nullptr, 0,
                                            reinterpret_cast<LPTHREAD_START_ROUTINE>(remote_initialize),
                                            remote_params, 0, nullptr);
    if (init_thread == nullptr) {
        error = {SPINDLE_ERR_INJECTION, "remote_initialize",
                 "CreateRemoteThread(SpindleRuntimeInitialize) failed: " + util::Win32ErrorMessage(GetLastError())};
        free_remote();
        return error.code;
    }
    if (!WaitRemoteThread(init_thread, pi.hProcess, deadline, error, "remote_initialize")) {
        CloseHandle(init_thread);
        free_remote();
        return error.code;
    }
    DWORD init_exit = 0;
    GetExitCodeThread(init_thread, &init_exit);
    CloseHandle(init_thread);
    free_remote();
    int32_t runtime_status = static_cast<int32_t>(init_exit);
    if (runtime_status != SPINDLE_OK) {
        error = {runtime_status, "remote_initialize",
                 util::FormatString("SpindleRuntimeInitialize returned %d", runtime_status)};
        return error.code;
    }

    g_progress.Emit("resume_game", 7, 94, "Resuming game");
    if (ResumeThread(pi.hThread) == static_cast<DWORD>(-1)) {
        error = {SPINDLE_ERR_INJECTION, "resume_process",
                 "ResumeThread failed: " + util::Win32ErrorMessage(GetLastError())};
        return error.code;
    }
    g_progress.Emit("ready", 8, 100, "Ready", "ready");
    resumed = true;
    error = {SPINDLE_OK, "ready", "runtime initialized and target resumed"};
    return SPINDLE_OK;
}

int RelaunchElevated(const std::wstring& request_path, const std::wstring& progress_path,
                     std::string& error_message) {
    std::wstring exe = util::ModulePath(nullptr);
    if (exe.empty()) {
        error_message = "failed to resolve SpindleInjector.exe path for elevation";
        return -1;
    }
    std::wstring params = L"--request " + QuoteArgument(request_path);
    if (!progress_path.empty()) params += L" --progress " + QuoteArgument(progress_path);
    SHELLEXECUTEINFOW info{};
    info.cbSize = sizeof(info);
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = L"runas";
    info.lpFile = exe.c_str();
    info.lpParameters = params.c_str();
    info.nShow = SW_HIDE;
    if (!ShellExecuteExW(&info)) {
        DWORD last_error = GetLastError();
        error_message = util::FormatString("elevation request failed: %s",
                                           util::Win32ErrorMessage(last_error).c_str());
        return -1;
    }
    if (info.hProcess == nullptr) {
        error_message = "elevated injector did not return a process handle";
        return -1;
    }
    WaitForSingleObject(info.hProcess, INFINITE);
    DWORD exit_code = 1;
    GetExitCodeProcess(info.hProcess, &exit_code);
    CloseHandle(info.hProcess);
    return static_cast<int>(exit_code);
}

}  // namespace

int wmain(int argc, wchar_t** argv) {
    if (argc == 2 && std::wcscmp(argv[1], L"--version") == 0) {
        std::wprintf(L"SpindleInjector %hs\n", kInjectorVersion);
        return 0;
    }

    std::wstring request_path;
    std::wstring progress_path;
    for (int i = 1; i < argc; ++i) {
        const std::wstring arg = argv[i];
        if (arg == L"--request") {
            if (i + 1 >= argc || !request_path.empty()) {
                PrintUsage();
                return SPINDLE_ERR_INVALID_ARGUMENT;
            }
            request_path = argv[++i];
        } else if (arg == L"--progress") {
            if (i + 1 >= argc || !progress_path.empty()) {
                PrintUsage();
                return SPINDLE_ERR_INVALID_ARGUMENT;
            }
            progress_path = argv[++i];
        } else {
            PrintUsage();
            return SPINDLE_ERR_INVALID_ARGUMENT;
        }
    }
    if (request_path.empty()) {
        PrintUsage();
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }
    g_progress.Configure(progress_path);

    LaunchRequest request;
    InjectionError error;
    if (!ParseRequest(request_path, request, error)) {
        if (request.result_path.empty()) {
            request.request_path = util::FullPath(request_path);
            request.result_path = DefaultResultPath(request.request_path);
        }
        g_progress.Fail(error.message);
        WriteResultJson(request, false, false, "failed", error.stage.c_str(), error.code, error.message, 0,
                        "", false, false, 0, L"", request.target_exe, request.adapter_module);
        std::fwprintf(stderr, L"SpindleInjector: %hs: %hs\n", error.stage.c_str(), error.message.c_str());
        return error.code == SPINDLE_OK ? SPINDLE_ERR_PARSE : error.code;
    }

    DeleteFileW(request.result_path.c_str());
    g_progress.Emit("prepare", 1, 8, "Preparing launch");

    PROCESS_INFORMATION pi{};
    bool resumed = false;
    bool terminated = false;
    std::wstring runtime_dll;
    ULONGLONG deadline = GetTickCount64() + request.timeout_ms;
    int32_t status = InjectRuntime(request, pi, deadline, error, resumed, terminated, runtime_dll);

    if (status != SPINDLE_OK && error.stage == "elevation_required" && pi.hProcess == nullptr) {
        g_progress.Emit("elevation", 3, 32, "Waiting for elevation\u2026");
        std::string elevation_error;
        int elevated_exit = RelaunchElevated(request.request_path, progress_path, elevation_error);
        if (elevated_exit >= 0) {
            return elevated_exit;
        }
        error.stage = "elevation";
        error.message = elevation_error;
    }

    if (status != SPINDLE_OK && pi.hProcess != nullptr) {
        terminated = true;
        TerminateProcess(pi.hProcess, 1);
        WaitForSingleObject(pi.hProcess, 5000);
    }
    if (pi.hThread != nullptr) CloseHandle(pi.hThread);
    if (pi.hProcess != nullptr) CloseHandle(pi.hProcess);

    int32_t runtime_status_code = 0;
    if (!resumed) {
        // Preserve the runtime-written failure detail by reading it below; if the
        // runtime never wrote a result, the injector synthesizes one.
        std::string existing_text;
        json::Value existing;
        std::string parse_error;
        if (util::ReadTextFile(request.result_path, existing_text) &&
            json::Parse(existing_text, existing, parse_error) && existing.IsObject()) {
            runtime_status_code = static_cast<int32_t>(existing.GetInt("statusCode", status));
            if (existing.GetString("stage").empty() == false) {
                error.stage = existing.GetString("stage");
            }
            if (existing.GetString("message").empty() == false) {
                error.message = existing.GetString("message");
            }
            WriteResultJson(request, true, false, "failed", error.stage.c_str(), status, error.message,
                            pi.dwProcessId, "CreateRemoteThread(LoadLibraryW)+SpindleRuntimeInitialize",
                            resumed, terminated, runtime_status_code, runtime_dll, request.target_exe,
                            request.adapter_module);
        } else {
            WriteResultJson(request, true, false, "failed", error.stage.c_str(), status, error.message,
                            pi.dwProcessId, "CreateRemoteThread(LoadLibraryW)+SpindleRuntimeInitialize",
                            resumed, terminated, 0, runtime_dll, request.target_exe, request.adapter_module);
        }
    } else {
        WriteResultJson(request, true, true, "ready", "ready", SPINDLE_OK,
                        "runtime initialized and target resumed", pi.dwProcessId,
                        "CreateRemoteThread(LoadLibraryW)+SpindleRuntimeInitialize", true, false, 0,
                        runtime_dll, request.target_exe, request.adapter_module);
    }

    if (status != SPINDLE_OK) {
        g_progress.Fail(error.message);
        std::fwprintf(stderr, L"SpindleInjector: failed at %hs (code %d): %hs\n",
                      error.stage.c_str(), status, error.message.c_str());
        return status;
    }
    std::wprintf(L"SpindleInjector: injected pid=%lu\n", static_cast<unsigned long>(pi.dwProcessId));
    return 0;
}
