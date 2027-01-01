#include "launcher_ui.hpp"
#include "spindle_json.hpp"
#include "spindle_util.hpp"

#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <commdlg.h>
#include <objbase.h>
#include <shellapi.h>
#include <shobjidl.h>
#include <tlhelp32.h>
#include <windows.h>

#include <algorithm>
#include <atomic>
#include <cerrno>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <cwchar>
#include <filesystem>
#include <cwctype>
#include <iterator>
#include <memory>
#include <string>
#include <string_view>
#include <thread>
#include <vector>

using namespace spindle;
using namespace spindle::launcher;

namespace {

constexpr double kMinCheckingSeconds = 0.60;
constexpr double kCompletingHoldSeconds = 0.48;
constexpr double kPreviewEndSeconds = 2.55;

const wchar_t* const kRequiredFiles[] = {
    L"bin\\SpindleInjector.exe",
    L"bin\\SpindleRuntime.dll",
    L"adapters\\genshin\\SpindleAdapter.Genshin.dll",
    // Release packages ship zero bundled mods; users install mods separately.
    // Config files are seeded at runtime from embedded defaults; do not require
    // them in preflight so a deleted config directory can be regenerated.
};

const wchar_t* const kRelativeGameDirs[] = {
    L"Program Files\\miHoYo Launcher\\games\\Genshin Impact Game",
    L"Program Files (x86)\\miHoYo Launcher\\games\\Genshin Impact Game",
    L"Program Files\\HoYoPlay\\games\\Genshin Impact Game",
    L"Program Files (x86)\\HoYoPlay\\games\\Genshin Impact Game",
    L"Program Files\\Genshin Impact Game",
    L"Program Files (x86)\\Genshin Impact Game",
    L"miHoYo Launcher\\games\\Genshin Impact Game",
    L"HoYoPlay\\games\\Genshin Impact Game",
    L"Games\\miHoYo Launcher\\games\\Genshin Impact Game",
    L"Games\\HoYoPlay\\games\\Genshin Impact Game",
    L"Games\\Genshin Impact Game",
    L"Genshin Impact Game",
};

struct Options {
    std::wstring explicit_game;
    int fps_override = 0;
    std::wstring package_root;
    std::wstring preview_state;
    std::wstring snapshot_state;
    std::wstring snapshot_path;
    int snapshot_scale = 200;
};

double NowSeconds() {
    return static_cast<double>(util::SteadyNanos()) / 1000000000.0;
}

void EnableDpiAwareness() {
    using SetDpiAwarenessFn = BOOL(WINAPI*)(DPI_AWARENESS_CONTEXT);
    HMODULE user32 = GetModuleHandleW(L"user32.dll");
    auto fn = reinterpret_cast<SetDpiAwarenessFn>(
        reinterpret_cast<void*>(GetProcAddress(user32, "SetProcessDpiAwarenessContext")));
    if (fn != nullptr && fn(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)) return;
    SetProcessDPIAware();
}

bool FileExists(const std::wstring& path) {
    if (path.empty()) return false;
    const DWORD attributes = GetFileAttributesW(path.c_str());
    return attributes != INVALID_FILE_ATTRIBUTES && (attributes & FILE_ATTRIBUTE_DIRECTORY) == 0;
}

bool DirExists(const std::wstring& path) {
    if (path.empty()) return false;
    const DWORD attributes = GetFileAttributesW(path.c_str());
    return attributes != INVALID_FILE_ATTRIBUTES && (attributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
}

std::wstring TrimWide(std::wstring_view value) {
    size_t begin = 0;
    while (begin < value.size() && std::iswspace(value[begin])) ++begin;
    size_t end = value.size();
    while (end > begin && std::iswspace(value[end - 1])) --end;
    return std::wstring(value.substr(begin, end - begin));
}

bool ContainsNoCase(std::wstring_view haystack, std::wstring_view needle) {
    if (needle.empty()) return true;
    if (haystack.size() < needle.size()) return false;
    for (size_t i = 0; i + needle.size() <= haystack.size(); ++i) {
        if (util::EqualsNoCase(haystack.substr(i, needle.size()), needle)) return true;
    }
    return false;
}

std::wstring ExpandEnvironment(const std::wstring& value) {
    const DWORD needed = ExpandEnvironmentStringsW(value.c_str(), nullptr, 0);
    if (needed == 0) return value;
    std::vector<wchar_t> buffer(needed + 1, L'\0');
    const DWORD written = ExpandEnvironmentStringsW(value.c_str(), buffer.data(), static_cast<DWORD>(buffer.size()));
    if (written == 0 || written > buffer.size()) return value;
    return std::wstring(buffer.data());
}

std::wstring NormalizeGameInput(const std::wstring& input) {
    std::wstring text = TrimWide(input);
    if (text.size() >= 2 && text.front() == L'"' && text.back() == L'"') {
        text = TrimWide(std::wstring_view(text).substr(1, text.size() - 2));
    }
    if (text.empty()) return std::wstring();
    text = ExpandEnvironment(text);
    if (FileExists(text)) {
        const std::wstring name = util::FileName(text);
        if (util::EqualsNoCase(name, L"YuanShen.exe") ||
            util::EqualsNoCase(name, L"GenshinImpact.exe")) return util::FullPath(text);
        return std::wstring();
    }
    if (DirExists(text)) {
        for (const wchar_t* name : {L"YuanShen.exe", L"GenshinImpact.exe"}) {
            const std::wstring candidate = util::JoinPath(text, name);
            if (FileExists(candidate)) return util::FullPath(candidate);
        }
    }
    return std::wstring();
}

std::wstring RegistryString(HKEY key, const wchar_t* name) {
    DWORD type = 0;
    DWORD size = 0;
    if (RegQueryValueExW(key, name, nullptr, &type, nullptr, &size) != ERROR_SUCCESS) return std::wstring();
    if ((type != REG_SZ && type != REG_EXPAND_SZ) || size == 0) return std::wstring();
    std::wstring value(size / sizeof(wchar_t), L'\0');
    if (RegQueryValueExW(key, name, nullptr, &type, reinterpret_cast<LPBYTE>(value.data()), &size) != ERROR_SUCCESS) {
        return std::wstring();
    }
    while (!value.empty() && value.back() == L'\0') value.pop_back();
    return value;
}

std::wstring CleanRegistryPath(std::wstring text) {
    text = TrimWide(text);
    if (text.empty()) return text;
    if (text.front() == L'"') {
        const size_t end = text.find(L'"', 1);
        if (end != std::wstring::npos) text = text.substr(1, end - 1);
        else text.erase(text.begin());
    } else {
        const size_t comma = text.find(L',');
        if (comma != std::wstring::npos) text = text.substr(0, comma);
    }
    return TrimWide(ExpandEnvironment(text));
}

std::wstring FindGameFromRegistry() {
    struct RootSpec {
        HKEY root;
        const wchar_t* subkey;
    };
    const RootSpec roots[] = {
        {HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall"},
        {HKEY_LOCAL_MACHINE, L"SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall"},
        {HKEY_CURRENT_USER, L"SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall"},
    };
    const wchar_t* tokens[] = {L"Genshin", L"YuanShen", L"miHoYo", L"HoYoverse", L"HoYoPlay"};
    for (const RootSpec& spec : roots) {
        HKEY root_key = nullptr;
        if (RegOpenKeyExW(spec.root, spec.subkey, 0, KEY_READ, &root_key) != ERROR_SUCCESS) continue;
        for (DWORD index = 0;; ++index) {
            wchar_t name[512]{};
            DWORD name_len = static_cast<DWORD>(std::size(name) - 1);
            const LONG enum_result = RegEnumKeyExW(root_key, index, name, &name_len, nullptr, nullptr, nullptr, nullptr);
            if (enum_result == ERROR_NO_MORE_ITEMS) break;
            if (enum_result != ERROR_SUCCESS) continue;
            HKEY child = nullptr;
            if (RegOpenKeyExW(root_key, name, 0, KEY_READ, &child) != ERROR_SUCCESS) continue;
            const std::wstring display_name = RegistryString(child, L"DisplayName");
            bool matches = false;
            for (const wchar_t* token : tokens) {
                if (ContainsNoCase(display_name, token)) {
                    matches = true;
                    break;
                }
            }
            if (matches) {
                const wchar_t* properties[] = {L"InstallLocation", L"DisplayIcon", L"UninstallString"};
                for (const wchar_t* property : properties) {
                    const std::wstring raw = RegistryString(child, property);
                    if (raw.empty()) continue;
                    const std::wstring clean = CleanRegistryPath(raw);
                    if (clean.empty()) continue;
                    std::wstring found = NormalizeGameInput(clean);
                    if (!found.empty()) {
                        RegCloseKey(child);
                        RegCloseKey(root_key);
                        return found;
                    }
                    if (FileExists(clean) || DirExists(clean)) {
                        std::wstring dir = DirExists(clean) ? clean : util::DirName(clean);
                        for (int depth = 0; depth < 4 && !dir.empty(); ++depth) {
                            found = NormalizeGameInput(dir);
                            if (!found.empty()) {
                                RegCloseKey(child);
                                RegCloseKey(root_key);
                                return found;
                            }
                            const std::wstring parent = util::DirName(dir);
                            if (parent == dir) break;
                            dir = parent;
                        }
                    }
                }
            }
            RegCloseKey(child);
        }
        RegCloseKey(root_key);
    }
    return std::wstring();
}

std::wstring FindGameExe(const std::wstring& explicit_input) {
    if (!TrimWide(explicit_input).empty()) return NormalizeGameInput(explicit_input);

    wchar_t env_buffer[32768]{};
    const DWORD env_len = GetEnvironmentVariableW(L"SPINDLE_GAME_DIR", env_buffer, static_cast<DWORD>(std::size(env_buffer)));
    if (env_len > 0 && env_len < std::size(env_buffer)) {
        const std::wstring found = NormalizeGameInput(env_buffer);
        if (!found.empty()) return found;
    }

    const DWORD mask = GetLogicalDrives();
    for (wchar_t letter = L'A'; letter <= L'Z'; ++letter) {
        if ((mask & (1u << (letter - L'A'))) == 0) continue;
        std::wstring drive;
        drive.push_back(letter);
        drive += L":\\";
        if (GetDriveTypeW(drive.c_str()) != DRIVE_FIXED) continue;
        for (const wchar_t* relative : kRelativeGameDirs) {
            const std::wstring candidate = drive + relative;
            const std::wstring found = NormalizeGameInput(candidate);
            if (!found.empty()) return found;
        }
    }
    return FindGameFromRegistry();
}

std::wstring PickGameExeLegacy(HWND owner) {
    std::vector<wchar_t> buffer(32768, L'\0');
    OPENFILENAMEW dialog{};
    dialog.lStructSize = sizeof(dialog);
    dialog.hwndOwner = owner;
    dialog.lpstrFilter = L"YuanShen.exe / GenshinImpact.exe\0YuanShen.exe;GenshinImpact.exe\0All files (*.*)\0*.*\0";
    dialog.lpstrFile = buffer.data();
    dialog.nMaxFile = static_cast<DWORD>(buffer.size());
    dialog.lpstrTitle = L"Select YuanShen.exe / GenshinImpact.exe";
    dialog.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
    if (!GetOpenFileNameW(&dialog)) return std::wstring();
    return std::wstring(buffer.data());
}

struct DialogSearch {
    HWND match = nullptr;
};

BOOL CALLBACK FindDialogWindowProc(HWND hwnd, LPARAM lparam) {
    auto* search = reinterpret_cast<DialogSearch*>(lparam);
    DWORD window_pid = 0;
    GetWindowThreadProcessId(hwnd, &window_pid);
    if (window_pid != GetCurrentProcessId()) return TRUE;
    if (!IsWindowVisible(hwnd)) return TRUE;
    wchar_t class_name[64]{};
    if (GetClassNameW(hwnd, class_name, static_cast<int>(std::size(class_name))) == 0) return TRUE;
    if (std::wcscmp(class_name, L"#32770") != 0) return TRUE;
    RECT rect{};
    if (!GetWindowRect(hwnd, &rect)) return TRUE;
    if (rect.right - rect.left < 300 || rect.bottom - rect.top < 200) return TRUE;
    search->match = hwnd;
    return FALSE;
}

void CenterDialogOnScreen(HWND dialog) {
    RECT rect{};
    if (!GetWindowRect(dialog, &rect)) return;
    const int width = rect.right - rect.left;
    const int height = rect.bottom - rect.top;
    HMONITOR monitor = MonitorFromWindow(dialog, MONITOR_DEFAULTTOPRIMARY);
    MONITORINFO info{};
    info.cbSize = sizeof(info);
    if (!GetMonitorInfoW(monitor, &info)) return;
    const RECT work = info.rcWork;
    const int work_width = work.right - work.left;
    const int work_height = work.bottom - work.top;
    const int new_width = std::min(width, work_width - 40);
    const int new_height = std::min(height, work_height - 40);
    const int x = work.left + std::max(0, (work_width - new_width) / 2);
    const int y = work.top + std::max(0, (work_height - new_height) / 2);
    SetWindowPos(dialog, nullptr, x, y, new_width, new_height, SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    SetForegroundWindow(dialog);
}

class DialogCenterThread {
public:
    DialogCenterThread() : thread_([this]() { Run(); }) {}
    ~DialogCenterThread() { Stop(); }
    void Stop() {
        if (!thread_.joinable()) return;
        stop_.store(true);
        thread_.join();
    }

private:
    void Run() {
        for (int attempt = 0; attempt < 160 && !stop_.load(); ++attempt) {
            DialogSearch search;
            EnumWindows(FindDialogWindowProc, reinterpret_cast<LPARAM>(&search));
            if (search.match != nullptr) {
                CenterDialogOnScreen(search.match);
                return;
            }
            std::this_thread::sleep_for(std::chrono::milliseconds(25));
        }
    }
    std::atomic<bool> stop_{false};
    std::thread thread_;
};

void RestoreLauncherAfterPicker(HWND owner, bool was_visible) {
    if (!was_visible || owner == nullptr) return;
    ShowWindow(owner, SW_SHOWNOACTIVATE);
    SetWindowPos(owner, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    SetForegroundWindow(owner);
    SetFocus(owner);
}

std::wstring PickGameExe(HWND owner) {
    const bool was_visible = owner != nullptr && IsWindowVisible(owner) != FALSE;
    if (was_visible) ShowWindow(owner, SW_HIDE);

    const HRESULT init = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    const bool need_uninit = SUCCEEDED(init);
    std::wstring result;
    IFileOpenDialog* dialog = nullptr;
    const HRESULT create = CoCreateInstance(CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&dialog));
    if (SUCCEEDED(create) && dialog != nullptr) {
        DWORD options = 0;
        if (SUCCEEDED(dialog->GetOptions(&options))) {
            dialog->SetOptions(options | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR);
        }
        const COMDLG_FILTERSPEC filter[] = {
            {L"YuanShen.exe / GenshinImpact.exe", L"YuanShen.exe;GenshinImpact.exe"},
            {L"All files (*.*)", L"*.*"},
        };
        dialog->SetFileTypes(static_cast<UINT>(std::size(filter)), filter);
        dialog->SetFileTypeIndex(1);
        dialog->SetTitle(L"Select YuanShen.exe / GenshinImpact.exe");
        // Passing a tiny borderless topmost window as owner makes the common dialog
        // inherit its top-left corner and overflow small displays; center it on the
        // desktop instead while the launcher card is temporarily hidden.
        DialogCenterThread center;
        const HRESULT show_result = dialog->Show(nullptr);
        center.Stop();
        if (SUCCEEDED(show_result)) {
            IShellItem* item = nullptr;
            if (SUCCEEDED(dialog->GetResult(&item)) && item != nullptr) {
                PWSTR path = nullptr;
                if (SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &path)) && path != nullptr) {
                    result = path;
                    CoTaskMemFree(path);
                }
                item->Release();
            }
        }
        dialog->Release();
    } else {
        result = PickGameExeLegacy(nullptr);
    }
    if (need_uninit) CoUninitialize();
    RestoreLauncherAfterPicker(owner, was_visible);
    return result;
}

std::wstring FindRunningYuanShen() {
    HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snapshot == INVALID_HANDLE_VALUE) return std::wstring();
    std::wstring pids;
    PROCESSENTRY32W entry{};
    entry.dwSize = sizeof(entry);
    if (Process32FirstW(snapshot, &entry)) {
        do {
            if (util::EqualsNoCase(entry.szExeFile, L"YuanShen.exe") ||
                util::EqualsNoCase(entry.szExeFile, L"YuanShen") ||
                util::EqualsNoCase(entry.szExeFile, L"GenshinImpact.exe") ||
                util::EqualsNoCase(entry.szExeFile, L"GenshinImpact")) {
                if (!pids.empty()) pids += L", ";
                pids += std::to_wstring(entry.th32ProcessID);
            }
        } while (Process32NextW(snapshot, &entry));
    }
    CloseHandle(snapshot);
    return pids;
}

std::wstring LocalTimestamp(bool compact) {
    SYSTEMTIME st{};
    GetLocalTime(&st);
    wchar_t buffer[64]{};
    const unsigned year = st.wYear;
    const unsigned month = st.wMonth;
    const unsigned day = st.wDay;
    const unsigned hour = st.wHour;
    const unsigned minute = st.wMinute;
    const unsigned second = st.wSecond;
    const unsigned millisecond = st.wMilliseconds;
    if (compact) {
        swprintf_s(buffer, L"%04u%02u%02u-%02u%02u%02u-%03u", year, month, day, hour, minute, second, millisecond);
    } else {
        swprintf_s(buffer, L"%04u-%02u-%02u %02u:%02u:%02u.%03u", year, month, day, hour, minute, second, millisecond);
    }
    return buffer;
}

void AppendLauncherLog(const std::wstring& root, const std::wstring& message) {
    const std::wstring log_dir = util::JoinPath(root, L"logs");
    util::EnsureDirectory(log_dir);
    const std::wstring path = util::JoinPath(log_dir, L"launcher.log");
    HANDLE file = CreateFileW(path.c_str(), FILE_APPEND_DATA, FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_ALWAYS,
                              FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) return;
    const std::string line = "[" + util::WideToUtf8(LocalTimestamp(false)) + "] " + util::WideToUtf8(message) + "\r\n";
    DWORD written = 0;
    WriteFile(file, line.data(), static_cast<DWORD>(line.size()), &written, nullptr);
    CloseHandle(file);
}

std::wstring FormatStage(int index, int total, const std::wstring& message) {
    wchar_t buffer[64]{};
    swprintf_s(buffer, L"Stage %02d/%02d", index, total);
    std::wstring text = buffer;
    if (!message.empty()) {
        text += L" \u00B7 ";
        text += message;
    }
    return text;
}

std::wstring ResolvePackageRoot(const std::wstring& override_dir) {
    if (!override_dir.empty()) return util::FullPath(override_dir);
    const std::wstring exe = util::ModulePath(nullptr);
    const std::wstring dir = util::DirName(exe);
    if (FileExists(util::JoinPath(dir, L"bin\\SpindleInjector.exe"))) return dir;
    const std::wstring parent = util::DirName(dir);
    if (!parent.empty() && parent != dir && FileExists(util::JoinPath(parent, L"bin\\SpindleInjector.exe"))) {
        return parent;
    }
    return dir;
}

bool IsPreviewState(const std::wstring& state) {
    return state == L"checking" || state == L"injecting" || state == L"completing" || state == L"error" ||
           state == L"demo";
}

UiModel PreviewModel(const std::wstring& state) {
    UiModel model;
    model.closable = true;
    if (state == L"injecting") {
        model.phase = UiPhase::Injecting;
        model.indeterminate = false;
        model.status = L"Stage 04/08 \u00B7 Mapping modules";
        model.target_progress = 48.0;
    } else if (state == L"completing") {
        model.phase = UiPhase::Completing;
        model.indeterminate = false;
        model.status = L"Stage 08/08 \u00B7 Ready";
        model.target_progress = 100.0;
    } else if (state == L"error") {
        model.phase = UiPhase::Error;
        model.indeterminate = false;
        model.status = L"Target game process not found";
        model.target_progress = 62.0;
        model.retry_visible = true;
    } else {
        model.phase = UiPhase::Checking;
        model.indeterminate = true;
        model.status = L"Locating target process\u2026";
        model.target_progress = 0.0;
    }
    return model;
}

bool ParseArgs(int argc, wchar_t** argv, Options& options, std::wstring& error) {
    for (int i = 1; i < argc; ++i) {
        const std::wstring arg = argv[i];
        auto require_value = [&](const wchar_t* name) -> const wchar_t* {
            if (i + 1 >= argc) {
                error = std::wstring(L"Missing value for ") + name;
                return nullptr;
            }
            return argv[++i];
        };
        if (arg == L"--game-dir" || arg == L"-GameDir") {
            const wchar_t* value = require_value(arg.c_str());
            if (value == nullptr) return false;
            options.explicit_game = value;
        } else if (arg == L"--fps" || arg == L"-Fps") {
            const wchar_t* value = require_value(arg.c_str());
            if (value == nullptr) return false;
            wchar_t* end = nullptr;
            errno = 0;
            const long parsed = std::wcstol(value, &end, 10);
            if (end == value || *end != L'\0' || errno != 0) {
                error = L"FPS must be between 30 and 1000";
                return false;
            }
            options.fps_override = static_cast<int>(parsed);
        } else if (arg == L"--package-root") {
            const wchar_t* value = require_value(arg.c_str());
            if (value == nullptr) return false;
            options.package_root = value;
        } else if (arg == L"--ui-preview") {
            if (i + 1 < argc && IsPreviewState(argv[i + 1])) options.preview_state = argv[++i];
            else options.preview_state = L"demo";
        } else if (arg == L"--ui-snapshot") {
            const wchar_t* state = require_value(arg.c_str());
            if (state == nullptr) return false;
            const wchar_t* path = require_value(L"--ui-snapshot <path>");
            if (path == nullptr) return false;
            options.snapshot_state = state;
            options.snapshot_path = path;
        } else if (arg == L"--ui-scale") {
            const wchar_t* value = require_value(arg.c_str());
            if (value == nullptr) return false;
            wchar_t* end = nullptr;
            errno = 0;
            const long parsed = std::wcstol(value, &end, 10);
            if (end == value || *end != L'\0' || errno != 0 || parsed < 50 || parsed > 400) {
                error = L"UI scale must be between 50 and 400";
                return false;
            }
            options.snapshot_scale = static_cast<int>(parsed);
        } else if (!arg.empty() && arg.front() != L'-') {
            if (options.explicit_game.empty()) options.explicit_game = arg;
            else {
                error = L"Unexpected argument: " + arg;
                return false;
            }
        } else {
            error = L"Unknown option: " + arg;
            return false;
        }
    }
    return true;
}

struct ProgressEntry {
    bool valid = false;
    std::string state;
    int index = 0;
    int total = 8;
    int percent = 0;
    std::wstring message;
};

ProgressEntry ReadProgressFile(const std::wstring& path) {
    ProgressEntry entry;
    std::string text;
    if (!util::ReadTextFile(path, text, 256 * 1024)) return entry;
    json::Value root;
    std::string parse_error;
    if (!json::Parse(text, root, parse_error) || !root.IsObject()) return entry;
    entry.valid = true;
    entry.state = root.GetString("state");
    entry.index = static_cast<int>(root.GetInt("index", 0));
    entry.total = static_cast<int>(root.GetInt("total", 8));
    entry.percent = static_cast<int>(root.GetInt("percent", 0));
    entry.message = util::Utf8ToWide(root.GetString("message"));
    return entry;
}

struct ResultInfo {
    bool parsed = false;
    bool ok = false;
    int status = 0;
    int runtime_code = 0;
    std::wstring stage;
    std::wstring message;
};

ResultInfo ReadResultFile(const std::wstring& path) {
    ResultInfo info;
    std::string text;
    if (!util::ReadTextFile(path, text, 1024 * 1024)) return info;
    json::Value root;
    std::string parse_error;
    if (!json::Parse(text, root, parse_error) || !root.IsObject()) return info;
    info.parsed = true;
    info.ok = root.GetBool("ok", false);
    info.status = static_cast<int>(root.GetInt("statusCode", 0));
    info.runtime_code = static_cast<int>(root.GetInt("runtimeStatusCode", 0));
    info.stage = util::Utf8ToWide(root.GetString("stage"));
    info.message = util::Utf8ToWide(root.GetString("message"));
    return info;
}

std::wstring MakeConciseError(const ResultInfo& result, DWORD exit_code) {
    if (!result.parsed) return L"SpindleInjector exited with code " + std::to_wstring(exit_code);
    if (result.ok) return L"Injection failed";
    const std::wstring& stage = result.stage;
    const std::wstring& message = result.message;
    if (stage == L"elevation" || ContainsNoCase(message, L"elevation request failed")) {
        if (ContainsNoCase(message, L"1223") || ContainsNoCase(message, L"cancelled") ||
            ContainsNoCase(message, L"canceled")) {
            return L"Elevation was cancelled \u00B7 click Retry";
        }
        return L"Elevation failed \u00B7 click Retry";
    }
    if (stage == L"locate_runtime") return L"SpindleRuntime.dll is missing";
    if (stage == L"remote_load_library") return L"Failed to load SpindleRuntime";
    if (stage == L"resolve_runtime_export" || stage == L"remote_params") return L"Failed to prepare runtime";
    if (stage == L"remote_initialize") {
        const int code = result.runtime_code != 0 ? result.runtime_code : result.status;
        if (code == 10) return L"Game version mismatch";
        if (code == 11) return L"Mapping validation failed";
        if (code == 15) return L"Runtime initialization timed out";
        if (code != 0) return L"Runtime init failed (code " + std::to_wstring(code) + L")";
        return L"Runtime initialization failed";
    }
    if (stage == L"create_process" || stage == L"elevation_required") {
        if (ContainsNoCase(message, L"not found")) return L"Target game exe not found";
        return L"Failed to start game process";
    }
    if (stage == L"resume_process") return L"Failed to resume game process";
    if (result.status == 15) return L"Injection timed out \u00B7 click Retry";
    if (!message.empty()) {
        std::wstring compact = message;
        if (compact.size() > 56) compact = compact.substr(0, 55) + L"\u2026";
        return compact;
    }
    return L"Injection failed \u00B7 click Retry";
}

void WriteExitCodeFile(const std::wstring& path, DWORD code) {
    if (path.empty()) return;
    util::WriteTextFileAtomic(path, std::to_string(code) + "\r\n");
}

bool WriteFpsOverrideConfig(const std::wstring& path, int fps) {
    std::string existing;
    util::ReadTextFile(path, existing, 64 * 1024);
    std::string output;
    bool replaced = false;
    size_t pos = 0;
    while (pos < existing.size()) {
        size_t end = existing.find('\n', pos);
        if (end == std::string::npos) end = existing.size();
        std::string line = existing.substr(pos, end - pos);
        if (!line.empty() && line.back() == '\r') line.pop_back();
        bool keep = true;
        size_t first = 0;
        while (first < line.size() && (line[first] == ' ' || line[first] == '\t')) ++first;
        if (first < line.size() && line[first] != '#' && line[first] != ';') {
            const size_t eq = line.find('=', first);
            if (eq != std::string::npos) {
                size_t key_end = eq;
                while (key_end > first && (line[key_end - 1] == ' ' || line[key_end - 1] == '\t')) --key_end;
                std::string key = line.substr(first, key_end - first);
                for (char& c : key) {
                    if (c >= 'A' && c <= 'Z') c = static_cast<char>(c - 'A' + 'a');
                }
                if (key == "target") {
                    output += "target=" + std::to_string(fps) + "\n";
                    replaced = true;
                    keep = false;
                }
            }
        }
        if (keep) output += line + "\n";
        pos = end < existing.size() ? end + 1 : existing.size();
    }
    if (!replaced) output += "target=" + std::to_string(fps) + "\n";
    return util::WriteTextFileAtomic(path, output);
}

void SpawnReportGenerator(const std::wstring& root) {
    const std::wstring script = util::JoinPath(root, L"Start-Spindle.ps1");
    if (!FileExists(script)) return;
    wchar_t windows_dir[MAX_PATH]{};
    if (GetWindowsDirectoryW(windows_dir, MAX_PATH) == 0) return;
    const std::wstring powershell = std::wstring(windows_dir) + L"\\System32\\WindowsPowerShell\\v1.0\\powershell.exe";
    if (!FileExists(powershell)) return;
    std::wstring command = L"\"" + powershell + L"\" -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"" +
                           script + L"\" -ReportOnly";
    std::vector<wchar_t> mutable_command(command.begin(), command.end());
    mutable_command.push_back(L'\0');
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    PROCESS_INFORMATION process{};
    if (CreateProcessW(powershell.c_str(), mutable_command.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr,
                       root.c_str(), &startup, &process)) {
        if (process.hThread != nullptr) CloseHandle(process.hThread);
        if (process.hProcess != nullptr) CloseHandle(process.hProcess);
    }
}

class LauncherApp {
public:
    LauncherApp(LauncherWindow& window, Options options, std::wstring root)
        : window_(window), options_(std::move(options)), root_(std::move(root)) {}

    void Start();
    void Tick();
    void HandleRetry();
    void HandleCloseRequest();
    int exit_code() const { return exit_code_; }
    bool done() const { return mode_ == Mode::Done; }

private:
    enum class Mode { Idle, Run, PreviewHold, PreviewDemo, Dismissing, Done };
    enum class Step { None, Preflight, Waiting, Completing, Error };

    struct DemoStage {
        double at;
        UiPhase phase;
        bool indeterminate;
        double progress;
        const wchar_t* status;
    };

    void BeginAttempt();
    void RunPreflight();
    void PollWaiting();
    void ApplyProgress(const ProgressEntry& entry);
    void FinishInjector();
    void FailAttempt(const std::wstring& compact_message);
    void StartDismiss(int exit_code);
    void CleanupChild();
    void StartPreviewDemo();
    void TickPreviewDemo();
    bool PrepareOutputFiles();
    bool WriteRequestFile();
    bool StartInjectorProcess();

    LauncherWindow& window_;
    Options options_;
    std::wstring root_;
    Mode mode_ = Mode::Idle;
    Step step_ = Step::None;
    int exit_code_ = 1;
    bool in_tick_ = false;

    UiModel model_;
    double attempt_start_ = 0.0;
    double completing_start_ = 0.0;
    double preview_start_ = 0.0;
    int preview_stage_index_ = -1;

    std::wstring game_exe_;
    std::wstring request_path_;
    std::wstring result_path_;
    std::wstring progress_path_;
    std::wstring exit_code_path_;
    HANDLE child_process_ = nullptr;
    HANDLE child_thread_ = nullptr;
    DWORD child_pid_ = 0;

    int displayed_index_ = 0;
    int total_stages_ = 8;
    std::wstring displayed_message_;
};

void LauncherApp::Start() {
    if (!options_.preview_state.empty()) {
        if (options_.preview_state == L"demo") {
            StartPreviewDemo();
        } else {
            mode_ = Mode::PreviewHold;
            model_ = PreviewModel(options_.preview_state);
            window_.UpdateModel(model_);
        }
        return;
    }
    BeginAttempt();
}

void LauncherApp::StartPreviewDemo() {
    mode_ = Mode::PreviewDemo;
    preview_start_ = NowSeconds();
    preview_stage_index_ = -1;
    exit_code_ = 0;
    model_ = PreviewModel(L"checking");
    window_.UpdateModel(model_);
}

void LauncherApp::TickPreviewDemo() {
    static const DemoStage stages[] = {
        {0.00, UiPhase::Checking, true, 0.0, L"Locating target process\u2026"},
        {0.70, UiPhase::Injecting, false, 18.0, L"Stage 04/08 \u00B7 Mapping modules"},
        {1.10, UiPhase::Injecting, false, 44.0, L"Stage 05/08 \u00B7 Initializing bridge"},
        {1.55, UiPhase::Injecting, false, 76.0, L"Stage 06/08 \u00B7 Attaching hooks"},
        {2.05, UiPhase::Completing, false, 100.0, L"Stage 08/08 \u00B7 Ready"},
    };
    const double elapsed = NowSeconds() - preview_start_;
    int index = 0;
    for (int i = 0; i < static_cast<int>(std::size(stages)); ++i) {
        if (elapsed >= stages[i].at) index = i;
    }
    if (index != preview_stage_index_) {
        preview_stage_index_ = index;
        UiModel next;
        next.phase = stages[index].phase;
        next.status = stages[index].status;
        next.indeterminate = stages[index].indeterminate;
        next.target_progress = stages[index].progress;
        next.retry_visible = false;
        next.closable = true;
        model_ = next;
        window_.UpdateModel(model_);
    }
    if (elapsed >= kPreviewEndSeconds) StartDismiss(0);
}

void LauncherApp::CleanupChild() {
    if (child_thread_ != nullptr) {
        CloseHandle(child_thread_);
        child_thread_ = nullptr;
    }
    if (child_process_ != nullptr) {
        CloseHandle(child_process_);
        child_process_ = nullptr;
    }
    child_pid_ = 0;
}

void LauncherApp::BeginAttempt() {
    CleanupChild();
    mode_ = Mode::Run;
    step_ = Step::Preflight;
    exit_code_ = 1;
    attempt_start_ = NowSeconds();
    completing_start_ = 0.0;
    displayed_index_ = 0;
    total_stages_ = 8;
    displayed_message_.clear();
    game_exe_.clear();
    request_path_.clear();
    result_path_.clear();
    progress_path_.clear();
    exit_code_path_.clear();
    model_ = UiModel{};
    model_.phase = UiPhase::Checking;
    model_.status = L"Locating target process\u2026";
    model_.indeterminate = true;
    model_.target_progress = 0.0;
    model_.retry_visible = false;
    model_.closable = false;
    window_.UpdateModel(model_);
}

void LauncherApp::Tick() {
    if (in_tick_ || mode_ == Mode::Dismissing || mode_ == Mode::Done) return;
    in_tick_ = true;
    struct Guard {
        bool& flag;
        ~Guard() { flag = false; }
    } guard{in_tick_};

    if (mode_ == Mode::PreviewDemo) {
        TickPreviewDemo();
        return;
    }
    if (mode_ != Mode::Run) return;
    if (step_ == Step::Preflight) {
        RunPreflight();
    } else if (step_ == Step::Waiting) {
        PollWaiting();
    } else if (step_ == Step::Completing) {
        if (NowSeconds() - completing_start_ >= kCompletingHoldSeconds) StartDismiss(0);
    }
}

void LauncherApp::FailAttempt(const std::wstring& compact_message) {
    model_.phase = UiPhase::Error;
    model_.indeterminate = false;
    model_.target_progress = std::max(model_.target_progress, 62.0);
    model_.status = compact_message;
    model_.retry_visible = true;
    model_.closable = true;
    window_.UpdateModel(model_);
    step_ = Step::Error;
    AppendLauncherLog(root_, L"attempt failed: " + compact_message);
}

bool LauncherApp::PrepareOutputFiles() {
    const std::wstring logs_dir = util::JoinPath(root_, L"logs");
    const std::wstring out_dir = util::JoinPath(root_, L"out");
    util::EnsureDirectory(logs_dir);
    util::EnsureDirectory(out_dir);

    const std::wstring loader_log = util::JoinPath(logs_dir, L"spindle-loader.log");
    if (FileExists(loader_log)) {
        const std::wstring archive_dir = util::JoinPath(logs_dir, L"archive");
        if (util::EnsureDirectory(archive_dir)) {
            const std::wstring archive_path =
                util::JoinPath(archive_dir, L"spindle-loader." + LocalTimestamp(true) + L".log");
            MoveFileExW(loader_log.c_str(), archive_path.c_str(), MOVEFILE_REPLACE_EXISTING);
        }
    }

    request_path_ = util::JoinPath(out_dir, L"launch.request.json");
    result_path_ = util::JoinPath(out_dir, L"launch.result.json");
    progress_path_ = util::JoinPath(out_dir, L"launch.progress.json");
    exit_code_path_ = util::JoinPath(out_dir, L"injector.exit.txt");
    DeleteFileW(result_path_.c_str());
    DeleteFileW(progress_path_.c_str());
    DeleteFileW(exit_code_path_.c_str());
    return true;
}

std::wstring FindLatestGenshinMappingVersion(const std::wstring& root, const std::wstring& game_exe);

bool LauncherApp::WriteRequestFile() {
    const std::wstring bin_dir = util::JoinPath(root_, L"bin");
    const std::wstring adapter_dir = util::JoinPath(root_, L"adapters\\genshin");
    const std::wstring mods_dir = util::JoinPath(root_, L"mods");
    const std::wstring config_dir = util::JoinPath(root_, L"config");
    const std::wstring log_dir = util::JoinPath(root_, L"logs");
    const std::wstring mapping_dir = util::JoinPath(root_, L"mappings");

    json::Value root = json::Value::MakeObject();
    root.Set("schemaVersion", static_cast<int64_t>(1));
    root.Set("targetExe", util::WideToUtf8(game_exe_));
    root.Set("arguments", json::Value::MakeArray());
    root.Set("workingDirectory", util::WideToUtf8(util::DirName(game_exe_)));
    root.Set("runtimeDir", util::WideToUtf8(bin_dir));
    root.Set("adapterDir", util::WideToUtf8(adapter_dir));
    root.Set("adapterModule", "SpindleAdapter.Genshin.dll");
    root.Set("modsDir", util::WideToUtf8(mods_dir));
    root.Set("configDir", util::WideToUtf8(config_dir));
    root.Set("logDir", util::WideToUtf8(log_dir));
    root.Set("mappingDir", util::WideToUtf8(mapping_dir));
    root.Set("resultPath", util::WideToUtf8(result_path_));
    root.Set("gameId", "genshin");
    const std::wstring game_version = FindLatestGenshinMappingVersion(root_, game_exe_);
    root.Set("gameVersion", game_version.empty() ? "7.3.0" : util::WideToUtf8(game_version));
    root.Set("timeoutMs", static_cast<int64_t>(30000));
    return util::WriteTextFileAtomic(request_path_, json::Dump(root, 2) + "\n");
}

bool LauncherApp::StartInjectorProcess() {
    const std::wstring exe = util::JoinPath(root_, L"bin\\SpindleInjector.exe");
    const std::wstring command = L"\"" + exe + L"\" --request \"" + request_path_ + L"\" --progress \"" + progress_path_ +
                                 L"\"";
    std::vector<wchar_t> mutable_command(command.begin(), command.end());
    mutable_command.push_back(L'\0');
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    PROCESS_INFORMATION process{};
    if (!CreateProcessW(exe.c_str(), mutable_command.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr,
                        root_.c_str(), &startup, &process)) {
        AppendLauncherLog(root_, L"CreateProcess(SpindleInjector) failed: " +
                                    util::Utf8ToWide(util::Win32ErrorMessage(GetLastError())));
        return false;
    }
    child_process_ = process.hProcess;
    child_thread_ = process.hThread;
    child_pid_ = process.dwProcessId;
    return true;
}

std::wstring FindLatestGenshinMappingVersion(const std::wstring& root, const std::wstring& game_exe) {
    const std::wstring module_name = util::FileName(game_exe);
    const std::wstring mapping_ns = util::EqualsNoCase(module_name, L"GenshinImpact.exe")
                                        ? L"genshin-os" : L"genshin";
    const std::wstring mapping_root = util::JoinPath(util::JoinPath(root, L"mappings"), mapping_ns);
    std::error_code ec;
    std::filesystem::directory_iterator it(std::filesystem::path(mapping_root), ec);
    if (ec) return std::wstring();
    std::vector<std::wstring> versions;
    for (const auto& entry : it) {
        std::error_code entry_ec;
        if (!entry.is_directory(entry_ec) || entry_ec) continue;
        const std::wstring version = entry.path().filename().wstring();
        if (!util::IsDottedNumericVersion(version)) continue;
        if (FileExists(util::JoinPath(entry.path().wstring(), L"core.json"))) {
            versions.push_back(version);
        }
    }
    if (versions.empty()) return std::wstring();
    auto parse_parts = [](const std::wstring& text) {
        std::vector<uint64_t> parts;
        size_t pos = 0;
        while (pos < text.size()) {
            size_t dot = text.find(L'.', pos);
            const std::wstring seg = text.substr(pos, dot == std::wstring::npos ? std::wstring::npos : dot - pos);
            parts.push_back(std::wcstoull(seg.c_str(), nullptr, 10));
            if (dot == std::wstring::npos) break;
            pos = dot + 1;
        }
        return parts;
    };
    std::sort(versions.begin(), versions.end(), [&](const std::wstring& a, const std::wstring& b) {
        const auto pa = parse_parts(a);
        const auto pb = parse_parts(b);
        const size_t n = std::max(pa.size(), pb.size());
        for (size_t i = 0; i < n; ++i) {
            const uint64_t va = i < pa.size() ? pa[i] : 0;
            const uint64_t vb = i < pb.size() ? pb[i] : 0;
            if (va != vb) return va > vb;
        }
        return a > b;
    });
    return versions.front();
}

bool HasGenshinCoreMapping(const std::wstring& root, const std::wstring& game_exe) {
    return !FindLatestGenshinMappingVersion(root, game_exe).empty();
}

void LauncherApp::RunPreflight() {
    if (options_.fps_override != 0 &&
        (options_.fps_override < 30 || options_.fps_override > 1000)) {
        FailAttempt(L"FPS must be between 30 and 1000");
        return;
    }

    for (const wchar_t* relative : kRequiredFiles) {
        if (!FileExists(util::JoinPath(root_, relative))) {
            FailAttempt(std::wstring(L"Missing: ") + relative);
            return;
        }
    }
    AppendLauncherLog(root_, L"launcher start, package root=" + root_);

    if (options_.fps_override != 0) {
        const std::wstring fps_path =
            util::JoinPath(root_, L"config\\mods\\spindle.sample.fps_unlock\\fps_unlock.txt");
        if (!WriteFpsOverrideConfig(fps_path, options_.fps_override)) {
            FailAttempt(L"Failed to write FPS config");
            return;
        }
        AppendLauncherLog(root_, L"fps override=" + std::to_wstring(options_.fps_override));
    }

    std::wstring game_exe = FindGameExe(options_.explicit_game);
    if (game_exe.empty()) {
        const std::wstring picked = PickGameExe(window_.hwnd());
        if (picked.empty()) {
            AppendLauncherLog(root_, L"game selection cancelled");
            StartDismiss(0);
            return;
        }
        game_exe = NormalizeGameInput(picked);
        if (game_exe.empty()) {
            FailAttempt(L"Select YuanShen.exe or GenshinImpact.exe inside the game folder");
            return;
        }
    }
    game_exe_ = game_exe;
    AppendLauncherLog(root_, L"game exe=" + game_exe_);

    if (!HasGenshinCoreMapping(root_, game_exe_)) {
        FailAttempt(L"Missing: mappings\\genshin\\<version>\\core.json or mappings\\genshin-os\\<version>\\core.json");
        return;
    }

    const std::wstring running = FindRunningYuanShen();
    if (!running.empty()) {
        FailAttempt(L"Game is already running (PID " + running + L")");
        return;
    }

    if (!PrepareOutputFiles()) {
        FailAttempt(L"Failed to prepare launch files");
        return;
    }
    if (!WriteRequestFile()) {
        FailAttempt(L"Failed to write launch request");
        return;
    }
    if (!StartInjectorProcess()) {
        FailAttempt(L"Failed to start SpindleInjector");
        return;
    }
    AppendLauncherLog(root_, L"injector started pid=" + std::to_wstring(child_pid_));
    step_ = Step::Waiting;
}

void LauncherApp::ApplyProgress(const ProgressEntry& entry) {
    if (entry.index <= 0 || entry.total <= 0) return;
    UiModel next = model_;
    bool changed = false;

    if (entry.index > displayed_index_ ||
        (entry.index == displayed_index_ && entry.message != displayed_message_)) {
        displayed_index_ = entry.index;
        total_stages_ = entry.total;
        displayed_message_ = entry.message;
        next.retry_visible = false;
        next.closable = false;
        if (entry.percent >= 100) {
            next.phase = UiPhase::Completing;
            next.indeterminate = false;
            next.status = FormatStage(entry.total, entry.total, L"Ready");
            next.target_progress = 100.0;
        } else {
            next.phase = UiPhase::Injecting;
            next.indeterminate = false;
            next.status = FormatStage(entry.index, entry.total, entry.message);
            next.target_progress =
                std::max(model_.target_progress, static_cast<double>(std::clamp(entry.percent, 0, 100)));
        }
        changed = true;
    } else if (entry.index == displayed_index_) {
        const double target = std::max(model_.target_progress,
                                       static_cast<double>(std::clamp(entry.percent, 0, 100)));
        if (std::abs(target - model_.target_progress) > 0.001) {
            next.target_progress = target;
            changed = true;
        }
    }

    if (changed) {
        model_ = next;
        window_.UpdateModel(model_);
    }
}

void LauncherApp::PollWaiting() {
    const double now = NowSeconds();
    const bool allow = (now - attempt_start_) >= kMinCheckingSeconds;
    if (allow && !progress_path_.empty()) {
        const ProgressEntry entry = ReadProgressFile(progress_path_);
        if (entry.valid && entry.state != "failed") ApplyProgress(entry);
    }
    if (child_process_ != nullptr) {
        const DWORD wait = WaitForSingleObject(child_process_, 0);
        if (wait == WAIT_OBJECT_0) {
            if (!allow) return;
            FinishInjector();
        }
    }
}

void LauncherApp::FinishInjector() {
    DWORD exit_code = 1;
    if (child_process_ != nullptr) GetExitCodeProcess(child_process_, &exit_code);
    const DWORD pid = child_pid_;
    CleanupChild();
    WriteExitCodeFile(exit_code_path_, exit_code);
    const ResultInfo result = ReadResultFile(result_path_);
    const bool success = exit_code == 0 && result.parsed && result.ok;

    AppendLauncherLog(root_, L"injector exit pid=" + std::to_wstring(pid) + L" code=" + std::to_wstring(exit_code) +
                                  L" ok=" + (result.parsed ? (result.ok ? L"true" : L"false") : L"(no result)") +
                                  L" stage=" + result.stage + L" message=" + result.message);

    if (success) {
        model_.phase = UiPhase::Completing;
        model_.indeterminate = false;
        model_.target_progress = 100.0;
        model_.status = FormatStage(total_stages_, total_stages_, L"Ready");
        model_.retry_visible = false;
        model_.closable = false;
        window_.UpdateModel(model_);
        step_ = Step::Completing;
        completing_start_ = NowSeconds();
    } else {
        const std::wstring compact = MakeConciseError(result, exit_code);
        model_.phase = UiPhase::Error;
        model_.indeterminate = false;
        model_.target_progress = std::max(model_.target_progress, 62.0);
        model_.status = compact;
        model_.retry_visible = true;
        model_.closable = true;
        window_.UpdateModel(model_);
        step_ = Step::Error;
        AppendLauncherLog(root_, L"compact error=" + compact);
    }
    SpawnReportGenerator(root_);
}

void LauncherApp::StartDismiss(int exit_code) {
    if (mode_ == Mode::Dismissing || mode_ == Mode::Done) return;
    exit_code_ = exit_code;
    mode_ = Mode::Dismissing;
    step_ = Step::None;
    CleanupChild();
    window_.StartDismiss([this]() { mode_ = Mode::Done; });
}

void LauncherApp::HandleRetry() {
    if (mode_ == Mode::PreviewHold || mode_ == Mode::PreviewDemo) {
        StartPreviewDemo();
        return;
    }
    if (mode_ == Mode::Run && step_ == Step::Error) BeginAttempt();
}

void LauncherApp::HandleCloseRequest() {
    if (mode_ == Mode::PreviewHold || mode_ == Mode::PreviewDemo) {
        StartDismiss(0);
        return;
    }
    if (mode_ == Mode::Run && step_ == Step::Error) StartDismiss(1);
}

}  // namespace

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE, PWSTR, int) {
    EnableDpiAwareness();

    Options options;
    std::wstring error;
    int argc = 0;
    wchar_t** argv = CommandLineToArgvW(GetCommandLineW(), &argc);
    bool args_ok = true;
    if (argv == nullptr) {
        args_ok = false;
        error = L"Failed to parse command line";
    } else {
        args_ok = ParseArgs(argc, argv, options, error);
        LocalFree(argv);
    }
    if (!args_ok) {
        MessageBoxW(nullptr, error.c_str(), L"Spindle", MB_OK | MB_ICONERROR);
        return 1;
    }

    std::wstring gfx_error;
    if (!InitializeGraphics(gfx_error)) {
        MessageBoxW(nullptr, gfx_error.c_str(), L"Spindle", MB_OK | MB_ICONERROR);
        return 1;
    }

    if (!options.snapshot_state.empty()) {
        const UiModel model = PreviewModel(options.snapshot_state);
        std::wstring snapshot_error;
        const bool ok = RenderSnapshot(model, options.snapshot_scale, options.snapshot_path, snapshot_error);
        ShutdownGraphics();
        return ok ? 0 : 2;
    }

    LauncherWindow window;
    if (!window.Create(instance, error)) {
        MessageBoxW(nullptr, error.c_str(), L"Spindle", MB_OK | MB_ICONERROR);
        ShutdownGraphics();
        return 1;
    }

    const std::wstring root = ResolvePackageRoot(options.package_root);
    LauncherApp app(window, options, root);
    window.SetTickCallback([&app]() { app.Tick(); });
    window.SetRetryCallback([&app]() { app.HandleRetry(); });
    window.SetCloseCallback([&app]() { app.HandleCloseRequest(); });

    app.Start();
    window.ShowCentered();

    MSG msg{};
    while (GetMessageW(&msg, nullptr, 0, 0) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    const int exit_code = app.exit_code();
    window.Destroy();
    ShutdownGraphics();
    return exit_code;
}
