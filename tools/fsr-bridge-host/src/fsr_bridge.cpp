#include <spindle/fsr_bridge.h>
#include <spindle/spindle.h>

#include <windows.h>

#include <algorithm>
#include <atomic>
#include <cctype>
#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <string>
#include <vector>

namespace {

constexpr wchar_t kBridgeDllRelative[] = L"Bridge\\Dx11FsrBridge.dll";
constexpr wchar_t kBridgeIniRelative[] = L"Bridge\\Dx11FsrBridge.ini";
constexpr wchar_t kUserBridgeIniName[] = L"Dx11FsrBridge.ini";
constexpr wchar_t kHostConfigName[] = L"fsr_bridge.txt";

const char kDefaultHostConfig[] =
    "# Spindle FSR Bridge host settings\n"
    "# Edit this file and restart the game.\n"
    "Enabled=1\n"
    "RenderScaleOwner=spindle\n"
    "UpscaleBackend=native\n"
    "BridgeOsd=0\n"
    "FrameGen=0\n"
    "LowLatency=off\n";

const SpindleModContext* g_context = nullptr;
std::atomic<uint32_t> g_caps{0};
std::atomic<uintptr_t> g_bridge_module{0};

void Log(int32_t level, const char* fmt, ...) {
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->log == nullptr) return;
    char message[1024];
    va_list args;
    va_start(args, fmt);
    _vsnprintf_s(message, sizeof(message), _TRUNCATE, fmt, args);
    va_end(args);
    g_context->api->log(g_context, level, message);
}

std::wstring JoinPath(const std::wstring& base, const wchar_t* tail) {
    if (base.empty()) return tail != nullptr ? std::wstring(tail) : std::wstring();
    if (tail == nullptr || tail[0] == L'\0') return base;
    if (base.back() == L'\\' || base.back() == L'/') return base + tail;
    return base + L"\\" + tail;
}

std::string WideToUtf8(const std::wstring& text) {
    if (text.empty()) return std::string();
    const int size = WideCharToMultiByte(CP_UTF8, 0, text.data(), static_cast<int>(text.size()),
                                         nullptr, 0, nullptr, nullptr);
    if (size <= 0) return std::string();
    std::string out(static_cast<size_t>(size), '\0');
    WideCharToMultiByte(CP_UTF8, 0, text.data(), static_cast<int>(text.size()),
                        out.data(), size, nullptr, nullptr);
    return out;
}

std::string TrimCopy(const std::string& text) {
    size_t first = 0;
    while (first < text.size() && std::isspace(static_cast<unsigned char>(text[first]))) ++first;
    size_t last = text.size();
    while (last > first && std::isspace(static_cast<unsigned char>(text[last - 1]))) --last;
    return text.substr(first, last - first);
}

std::string LowerCopy(std::string text) {
    for (char& c : text) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    return text;
}

bool FileExists(const std::wstring& path) {
    const DWORD attr = GetFileAttributesW(path.c_str());
    return attr != INVALID_FILE_ATTRIBUTES && (attr & FILE_ATTRIBUTE_DIRECTORY) == 0;
}

bool ReadTextFile(const std::wstring& path, std::string& out) {
    std::ifstream in(path, std::ios::binary);
    if (!in) return false;
    in.seekg(0, std::ios::end);
    const std::streamoff size = in.tellg();
    if (size < 0) return false;
    out.resize(static_cast<size_t>(size));
    in.seekg(0, std::ios::beg);
    if (size > 0) in.read(out.data(), size);
    return in.good() || in.eof();
}

bool WriteTextFile(const std::wstring& path, const std::string& text) {
    std::ofstream out(path, std::ios::binary | std::ios::trunc);
    if (!out) return false;
    if (!text.empty()) out.write(text.data(), static_cast<std::streamsize>(text.size()));
    return out.good();
}

bool ParseBool(const std::string& raw, bool fallback) {
    const std::string value = LowerCopy(TrimCopy(raw));
    if (value == "1" || value == "true" || value == "on" || value == "yes") return true;
    if (value == "0" || value == "false" || value == "off" || value == "no") return false;
    return fallback;
}

std::string ReadKeyValue(const std::string& text, const char* key, const std::string& fallback) {
    const std::string wanted = LowerCopy(key);
    size_t start = 0;
    while (start <= text.size()) {
        const size_t newline = text.find('\n', start);
        const size_t end = newline == std::string::npos ? text.size() : newline;
        std::string line = text.substr(start, end - start);
        if (!line.empty() && line.back() == '\r') line.pop_back();
        const std::string trimmed = TrimCopy(line);
        if (!trimmed.empty() && trimmed[0] != '#' && trimmed[0] != ';' && trimmed[0] != '[') {
            const size_t eq = trimmed.find('=');
            if (eq != std::string::npos && LowerCopy(TrimCopy(trimmed.substr(0, eq))) == wanted) {
                return TrimCopy(trimmed.substr(eq + 1));
            }
        }
        if (newline == std::string::npos) break;
        start = newline + 1;
    }
    return fallback;
}

/* Rewrite key=value in [section] while preserving comments and the rest of
   the file. Bridge reads the INI with the Win32 profile API, so UTF-8
   content is kept byte-for-byte and only ASCII keys are touched. */
bool SetIniValue(std::string& text, const std::string& section, const std::string& key,
                 const std::string& value) {
    const std::string newline = text.find("\r\n") != std::string::npos ? "\r\n" : "\n";
    const bool had_trailing_newline = !text.empty() && text.back() == '\n';

    std::vector<std::string> lines;
    size_t start = 0;
    while (start <= text.size()) {
        const size_t newline_pos = text.find('\n', start);
        const size_t end = newline_pos == std::string::npos ? text.size() : newline_pos;
        std::string line = text.substr(start, end - start);
        if (!line.empty() && line.back() == '\r') line.pop_back();
        lines.push_back(std::move(line));
        if (newline_pos == std::string::npos) break;
        start = newline_pos + 1;
    }
    if (had_trailing_newline && !lines.empty() && lines.back().empty()) lines.pop_back();

    const std::string wanted_section = "[" + LowerCopy(section) + "]";
    const std::string wanted_key = LowerCopy(key);
    size_t section_index = lines.size();
    for (size_t i = 0; i < lines.size(); ++i) {
        if (LowerCopy(TrimCopy(lines[i])) == wanted_section) {
            section_index = i;
            break;
        }
    }
    if (section_index == lines.size()) {
        if (!lines.empty() && !lines.back().empty()) lines.push_back(std::string());
        lines.push_back("[" + section + "]");
        section_index = lines.size() - 1;
    }

    size_t section_end = lines.size();
    for (size_t i = section_index + 1; i < lines.size(); ++i) {
        const std::string trimmed = TrimCopy(lines[i]);
        if (!trimmed.empty() && trimmed[0] == '[') {
            section_end = i;
            break;
        }
    }

    size_t key_index = lines.size();
    for (size_t i = section_index + 1; i < section_end; ++i) {
        const std::string trimmed = TrimCopy(lines[i]);
        if (trimmed.empty() || trimmed[0] == '#' || trimmed[0] == ';') continue;
        const size_t eq = trimmed.find('=');
        if (eq != std::string::npos &&
            LowerCopy(TrimCopy(trimmed.substr(0, eq))) == wanted_key) {
            key_index = i;
            break;
        }
    }

    const std::string replacement = key + "=" + value;
    if (key_index < lines.size()) {
        lines[key_index] = replacement;
    } else {
        lines.insert(lines.begin() + static_cast<std::ptrdiff_t>(section_end), replacement);
    }

    text.clear();
    for (size_t i = 0; i < lines.size(); ++i) {
        text += lines[i];
        if (i + 1 < lines.size() || had_trailing_newline) text += newline;
    }
    return true;
}

uint32_t ReadProfileInt(const std::wstring& path, const wchar_t* key, uint32_t fallback) {
    return static_cast<uint32_t>(GetPrivateProfileIntW(L"Dx11FsrBridge", key,
                                                         static_cast<INT>(fallback),
                                                         path.c_str()));
}

struct HostConfig {
    bool enabled = true;
    std::string render_scale_owner = "spindle";
    std::string upscale_backend = "native";
    bool bridge_osd = false;
    bool frame_gen = false;
    std::string low_latency = "off";
};

HostConfig LoadHostConfig(const std::string& text) {
    HostConfig cfg;
    cfg.enabled = ParseBool(ReadKeyValue(text, "Enabled", "1"), true);
    cfg.render_scale_owner = LowerCopy(ReadKeyValue(text, "RenderScaleOwner", "spindle"));
    if (cfg.render_scale_owner != "spindle" && cfg.render_scale_owner != "bridge") {
        Log(SPINDLE_LOG_WARN, "fsr_bridge: invalid RenderScaleOwner '%s'; using spindle",
            cfg.render_scale_owner.c_str());
        cfg.render_scale_owner = "spindle";
    }
    cfg.upscale_backend = LowerCopy(ReadKeyValue(text, "UpscaleBackend", "native"));
    if (cfg.upscale_backend != "native" && cfg.upscale_backend != "ngx" &&
        cfg.upscale_backend != "auto") {
        Log(SPINDLE_LOG_WARN, "fsr_bridge: invalid UpscaleBackend '%s'; using native",
            cfg.upscale_backend.c_str());
        cfg.upscale_backend = "native";
    }
    cfg.bridge_osd = ParseBool(ReadKeyValue(text, "BridgeOsd", "0"), false);
    cfg.frame_gen = ParseBool(ReadKeyValue(text, "FrameGen", "0"), false);
    cfg.low_latency = LowerCopy(ReadKeyValue(text, "LowLatency", "off"));
    if (cfg.low_latency != "off" && cfg.low_latency != "on" && cfg.low_latency != "boost") {
        Log(SPINDLE_LOG_WARN, "fsr_bridge: invalid LowLatency '%s'; using off",
            cfg.low_latency.c_str());
        cfg.low_latency = "off";
    }
    return cfg;
}

void SetCaps(uint32_t value) {
    g_caps.store(value, std::memory_order_release);
}

}  // namespace

SPINDLE_MOD_EXPORT uint32_t SPINDLE_CALL spindle_fsr_bridge_caps() {
    return g_caps.load(std::memory_order_acquire);
}

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_main(const SpindleModContext* context) {
    g_context = context;
    SetCaps(0);
    if (context == nullptr || context->api == nullptr) return;

    const std::wstring mod_dir = context->mod_dir != nullptr ? context->mod_dir : L"";
    const std::wstring config_dir = context->config_dir != nullptr ? context->config_dir : L"";
    if (mod_dir.empty() || config_dir.empty()) {
        Log(SPINDLE_LOG_ERROR, "fsr_bridge: missing mod_dir or config_dir");
        return;
    }
    if (GetFileAttributesW(config_dir.c_str()) == INVALID_FILE_ATTRIBUTES) {
        CreateDirectoryW(config_dir.c_str(), nullptr);
    }

    const std::wstring host_config_path = JoinPath(config_dir, kHostConfigName);
    if (!FileExists(host_config_path)) {
        if (!WriteTextFile(host_config_path, kDefaultHostConfig)) {
            Log(SPINDLE_LOG_WARN, "fsr_bridge: failed to create default fsr_bridge.txt (win32=%lu)",
                static_cast<unsigned long>(GetLastError()));
        }
    }

    std::string host_text = kDefaultHostConfig;
    if (FileExists(host_config_path) && !ReadTextFile(host_config_path, host_text)) {
        Log(SPINDLE_LOG_WARN, "fsr_bridge: failed to read fsr_bridge.txt; using defaults");
        host_text = kDefaultHostConfig;
    }
    const HostConfig cfg = LoadHostConfig(host_text);

    if (!cfg.enabled) {
        Log(SPINDLE_LOG_INFO, "fsr_bridge: disabled by fsr_bridge.txt; Dx11FsrBridge.dll not loaded");
        return;
    }

    const std::wstring user_ini_path = JoinPath(config_dir, kUserBridgeIniName);
    const std::wstring bundled_ini_path = JoinPath(mod_dir, kBridgeIniRelative);
    if (!FileExists(user_ini_path)) {
        if (!FileExists(bundled_ini_path) ||
            !CopyFileW(bundled_ini_path.c_str(), user_ini_path.c_str(), FALSE)) {
            Log(SPINDLE_LOG_ERROR,
                "fsr_bridge: missing Dx11FsrBridge.ini seed (win32=%lu)",
                static_cast<unsigned long>(GetLastError()));
            return;
        }
    }

    std::string ini_text;
    if (!ReadTextFile(user_ini_path, ini_text)) {
        Log(SPINDLE_LOG_ERROR, "fsr_bridge: failed to read %ls (win32=%lu)",
            user_ini_path.c_str(), static_cast<unsigned long>(GetLastError()));
        return;
    }

    const std::string render_scale = cfg.render_scale_owner == "bridge" ? "1" : "0";
    const std::string bridge_osd = cfg.bridge_osd ? "1" : "0";
    const std::string frame_gen = cfg.frame_gen ? "1" : "0";
    SetIniValue(ini_text, "Dx11FsrBridge", "Enabled", "1");
    SetIniValue(ini_text, "Dx11FsrBridge", "RenderScaleMenu", render_scale);
    SetIniValue(ini_text, "Dx11FsrBridge", "FbUpscaleBackend", cfg.upscale_backend);
    SetIniValue(ini_text, "Dx11FsrBridge", "FbOsd", bridge_osd);
    SetIniValue(ini_text, "Dx11FsrBridge", "FbFrameGen", frame_gen);
    SetIniValue(ini_text, "Dx11FsrBridge", "FbLowLatency", cfg.low_latency);
    /* Spindle owns frame limiting; Bridge must not install a second cap. */
    SetIniValue(ini_text, "Dx11FsrBridge", "FfxAntiLag2MaxFps", "0");

    const std::wstring effective_ini_path = JoinPath(mod_dir, kBridgeIniRelative);
    if (!WriteTextFile(effective_ini_path, ini_text)) {
        Log(SPINDLE_LOG_ERROR,
            "fsr_bridge: failed to write %ls (win32=%lu); Bridge not loaded",
            effective_ini_path.c_str(), static_cast<unsigned long>(GetLastError()));
        return;
    }

    uint32_t caps = 0;
    if (ReadProfileInt(effective_ini_path, L"FbUpscale", 1) != 0) {
        caps |= SPINDLE_FSR_BRIDGE_CAPS_UPSCALE;
    }
    if (ReadProfileInt(effective_ini_path, L"RenderScaleMenu", 0) != 0) {
        caps |= SPINDLE_FSR_BRIDGE_CAPS_RENDER_SCALE;
    }
    SetCaps(caps);

    Log(SPINDLE_LOG_INFO,
        "fsr_bridge: config enabled=1 owner=%s backend=%s osd=%s frame_gen=%s low_latency=%s caps=0x%X",
        cfg.render_scale_owner.c_str(), cfg.upscale_backend.c_str(), bridge_osd.c_str(),
        frame_gen.c_str(), cfg.low_latency.c_str(), caps);

    const std::wstring bridge_dll_path = JoinPath(mod_dir, kBridgeDllRelative);
    if (!FileExists(bridge_dll_path)) {
        Log(SPINDLE_LOG_ERROR, "fsr_bridge: Dx11FsrBridge.dll missing at %s",
            WideToUtf8(bridge_dll_path).c_str());
        return;
    }

    HMODULE module = GetModuleHandleW(L"Dx11FsrBridge.dll");
    if (module == nullptr) {
        module = LoadLibraryExW(bridge_dll_path.c_str(), nullptr, LOAD_WITH_ALTERED_SEARCH_PATH);
    }
    if (module == nullptr) {
        const DWORD error = GetLastError();
        SetCaps(0);
        Log(SPINDLE_LOG_ERROR, "fsr_bridge: LoadLibraryExW failed win32=%lu path=%s",
            static_cast<unsigned long>(error), WideToUtf8(bridge_dll_path).c_str());
        return;
    }

    g_bridge_module.store(reinterpret_cast<uintptr_t>(module), std::memory_order_release);
    Log(SPINDLE_LOG_INFO, "fsr_bridge: loaded Dx11FsrBridge.dll handle=%p", module);
}

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_client(const SpindleModContext* context) {
    (void)context;
    Log(SPINDLE_LOG_INFO, "fsr_bridge: client ready caps=0x%X",
        g_caps.load(std::memory_order_acquire));
}
