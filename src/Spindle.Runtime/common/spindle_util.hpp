#ifndef SPINDLE_UTIL_HPP
#define SPINDLE_UTIL_HPP

#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>

#include <algorithm>
#include <chrono>
#include <cstdarg>
#include <cstdio>
#include <cwchar>
#include <filesystem>
#include <string>
#include <string_view>
#include <system_error>
#include <vector>

namespace spindle::util {

inline std::string WideToUtf8(std::wstring_view w) {
    if (w.empty()) return std::string();
    int needed = WideCharToMultiByte(CP_UTF8, 0, w.data(), static_cast<int>(w.size()), nullptr, 0, nullptr, nullptr);
    if (needed <= 0) return std::string();
    std::string out(static_cast<size_t>(needed), '\0');
    WideCharToMultiByte(CP_UTF8, 0, w.data(), static_cast<int>(w.size()), out.data(), needed, nullptr, nullptr);
    return out;
}

inline std::wstring Utf8ToWide(std::string_view s) {
    if (s.empty()) return std::wstring();
    int needed = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, s.data(), static_cast<int>(s.size()), nullptr, 0);
    if (needed <= 0) {
        needed = MultiByteToWideChar(CP_ACP, 0, s.data(), static_cast<int>(s.size()), nullptr, 0);
        if (needed <= 0) return std::wstring();
        std::wstring out(static_cast<size_t>(needed), L'\0');
        MultiByteToWideChar(CP_ACP, 0, s.data(), static_cast<int>(s.size()), out.data(), needed);
        return out;
    }
    std::wstring out(static_cast<size_t>(needed), L'\0');
    MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, s.data(), static_cast<int>(s.size()), out.data(), needed);
    return out;
}

inline std::wstring ModulePath(HMODULE module = nullptr) {
    std::wstring buffer(1024, L'\0');
    for (;;) {
        DWORD len = GetModuleFileNameW(module, buffer.data(), static_cast<DWORD>(buffer.size()));
        if (len == 0) return std::wstring();
        if (len < buffer.size() - 1) {
            buffer.resize(len);
            return buffer;
        }
        buffer.resize(buffer.size() * 2);
    }
}

inline std::wstring DirName(const std::wstring& path) {
    size_t pos = path.find_last_of(L"\\/");
    if (pos == std::wstring::npos) return std::wstring();
    if (pos == 2 && path.size() >= 3 && path[1] == L':') return path.substr(0, 3);
    if (pos == 0) return path.substr(0, 1);
    return path.substr(0, pos);
}

inline std::wstring FileName(const std::wstring& path) {
    size_t pos = path.find_last_of(L"\\/");
    return pos == std::wstring::npos ? path : path.substr(pos + 1);
}

inline std::wstring ModuleDir(HMODULE module = nullptr) {
    return DirName(ModulePath(module));
}

inline std::wstring FullPath(const std::wstring& path) {
    if (path.empty()) return std::wstring();
    DWORD needed = GetFullPathNameW(path.c_str(), 0, nullptr, nullptr);
    if (needed == 0) return path;
    std::wstring out(static_cast<size_t>(needed), L'\0');
    DWORD len = GetFullPathNameW(path.c_str(), needed, out.data(), nullptr);
    if (len == 0) return path;
    out.resize(len);
    return out;
}

inline std::wstring JoinPath(const std::wstring& a, const std::wstring& b) {
    if (a.empty()) return b;
    if (b.empty()) return a;
    wchar_t last = a.back();
    if (last == L'\\' || last == L'/') return a + b;
    return a + L"\\" + b;
}

inline bool IsSeparator(wchar_t c) { return c == L'\\' || c == L'/'; }

inline bool EqualsNoCase(std::wstring_view a, std::wstring_view b) {
    if (a.size() != b.size()) return false;
    for (size_t i = 0; i < a.size(); ++i) {
        wchar_t ca = a[i], cb = b[i];
        if (ca >= L'A' && ca <= L'Z') ca = static_cast<wchar_t>(ca - L'A' + L'a');
        if (cb >= L'A' && cb <= L'Z') cb = static_cast<wchar_t>(cb - L'A' + L'a');
        if (ca != cb) return false;
    }
    return true;
}

inline bool IsDottedNumericVersion(std::wstring_view version) {
    if (version.empty()) return false;
    bool segment_has_digit = false;
    for (wchar_t c : version) {
        if (c >= L'0' && c <= L'9') {
            segment_has_digit = true;
        } else if (c == L'.') {
            if (!segment_has_digit) return false;
            segment_has_digit = false;
        } else {
            return false;
        }
    }
    return segment_has_digit;
}

inline int CompareDottedVersions(std::wstring_view a, std::wstring_view b) {
    if (a == b) return 0;
    if (!IsDottedNumericVersion(a) || !IsDottedNumericVersion(b)) {
        return a < b ? -1 : 1;
    }
    auto split = [](std::wstring_view text) {
        std::vector<std::wstring_view> parts;
        size_t start = 0;
        for (;;) {
            const size_t dot = text.find(L'.', start);
            const size_t end = dot == std::wstring_view::npos ? text.size() : dot;
            parts.push_back(text.substr(start, end - start));
            if (dot == std::wstring_view::npos) break;
            start = dot + 1;
        }
        return parts;
    };
    const std::vector<std::wstring_view> left = split(a);
    const std::vector<std::wstring_view> right = split(b);
    const size_t count = std::max(left.size(), right.size());
    for (size_t i = 0; i < count; ++i) {
        std::wstring_view lv = i < left.size() ? left[i] : std::wstring_view();
        std::wstring_view rv = i < right.size() ? right[i] : std::wstring_view();
        while (!lv.empty() && lv.front() == L'0') lv.remove_prefix(1);
        while (!rv.empty() && rv.front() == L'0') rv.remove_prefix(1);
        if (lv.size() != rv.size()) return lv.size() < rv.size() ? -1 : 1;
        if (!lv.empty()) {
            const int cmp = lv.compare(rv);
            if (cmp != 0) return cmp < 0 ? -1 : 1;
        }
    }
    return 0;
}

inline bool IsPathInside(const std::wstring& base_dir, const std::wstring& candidate_path) {
    std::wstring base = FullPath(base_dir);
    std::wstring child = FullPath(candidate_path);
    while (!base.empty() && IsSeparator(base.back()) && base.size() > 3) base.pop_back();
    if (base.empty()) return false;
    if (child.size() < base.size()) return false;
    if (!EqualsNoCase(std::wstring_view(child).substr(0, base.size()), base)) return false;
    if (child.size() == base.size()) return true;
    return IsSeparator(child[base.size()]);
}

inline bool EnsureDirectory(const std::wstring& dir) {
    if (dir.empty()) return false;
    std::error_code ec;
    std::filesystem::create_directories(std::filesystem::path(dir), ec);
    if (ec && !std::filesystem::is_directory(std::filesystem::path(dir), ec)) return false;
    return std::filesystem::is_directory(std::filesystem::path(dir), ec);
}

inline std::string Win32ErrorMessage(DWORD code) {
    if (code == 0) return "ok";
    wchar_t* buffer = nullptr;
    DWORD flags = FORMAT_MESSAGE_ALLOCATE_BUFFER | FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS;
    DWORD len = FormatMessageW(flags, nullptr, code, 0, reinterpret_cast<wchar_t*>(&buffer), 0, nullptr);
    std::wstring message;
    if (len != 0 && buffer != nullptr) {
        message.assign(buffer, len);
        while (!message.empty() && (message.back() == L'\r' || message.back() == L'\n' || message.back() == L' ')) message.pop_back();
    }
    if (buffer != nullptr) LocalFree(buffer);
    if (message.empty()) message = L"Win32 error " + std::to_wstring(code);
    return WideToUtf8(message);
}

inline bool ReadTextFile(const std::wstring& path, std::string& out, size_t max_bytes = 32u * 1024u * 1024u) {
    HANDLE file = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                              nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) return false;
    LARGE_INTEGER size{};
    if (!GetFileSizeEx(file, &size) || size.QuadPart < 0 || static_cast<uint64_t>(size.QuadPart) > max_bytes) {
        CloseHandle(file);
        return false;
    }
    out.resize(static_cast<size_t>(size.QuadPart));
    size_t total = 0;
    while (total < out.size()) {
        DWORD chunk = static_cast<DWORD>(std::min<size_t>(out.size() - total, 1u << 20));
        DWORD read = 0;
        if (!ReadFile(file, out.data() + total, chunk, &read, nullptr) || read == 0) {
            CloseHandle(file);
            return false;
        }
        total += read;
    }
    CloseHandle(file);
    return true;
}

inline bool ReadBytes(const std::wstring& path, std::vector<uint8_t>& out, size_t max_bytes = 64u * 1024u * 1024u) {
    HANDLE file = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                              nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) return false;
    LARGE_INTEGER size{};
    if (!GetFileSizeEx(file, &size) || size.QuadPart < 0 || static_cast<uint64_t>(size.QuadPart) > max_bytes) {
        CloseHandle(file);
        return false;
    }
    out.resize(static_cast<size_t>(size.QuadPart));
    size_t total = 0;
    while (total < out.size()) {
        DWORD chunk = static_cast<DWORD>(std::min<size_t>(out.size() - total, 1u << 20));
        DWORD read = 0;
        if (!ReadFile(file, out.data() + total, chunk, &read, nullptr) || read == 0) {
            CloseHandle(file);
            return false;
        }
        total += read;
    }
    CloseHandle(file);
    return true;
}

inline bool WriteTextFileAtomic(const std::wstring& path, std::string_view data) {
    std::wstring dir = DirName(FullPath(path));
    if (!dir.empty() && !EnsureDirectory(dir)) return false;
    std::wstring temp = path + L".tmp." + std::to_wstring(GetCurrentProcessId()) + L"." + std::to_wstring(GetCurrentThreadId());
    HANDLE file = CreateFileW(temp.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
    if (file == INVALID_HANDLE_VALUE) return false;
    size_t total = 0;
    bool ok = true;
    while (total < data.size()) {
        DWORD chunk = static_cast<DWORD>(std::min<size_t>(data.size() - total, 1u << 20));
        DWORD written = 0;
        if (!WriteFile(file, data.data() + total, chunk, &written, nullptr) || written == 0) {
            ok = false;
            break;
        }
        total += written;
    }
    if (ok) FlushFileBuffers(file);
    CloseHandle(file);
    if (!ok) {
        DeleteFileW(temp.c_str());
        return false;
    }
    if (!MoveFileExW(temp.c_str(), path.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
        DeleteFileW(temp.c_str());
        return false;
    }
    return true;
}

inline std::string FormatString(const char* fmt, ...) {
    va_list args;
    va_start(args, fmt);
    va_list copy;
    va_copy(copy, args);
    int needed = std::vsnprintf(nullptr, 0, fmt, copy);
    va_end(copy);
    if (needed <= 0) {
        va_end(args);
        return std::string();
    }
    std::string out(static_cast<size_t>(needed), '\0');
    std::vsnprintf(out.data(), out.size() + 1, fmt, args);
    va_end(args);
    return out;
}

inline uint64_t UnixTimeMs() {
    FILETIME ft{};
    GetSystemTimeAsFileTime(&ft);
    ULARGE_INTEGER li{};
    li.LowPart = ft.dwLowDateTime;
    li.HighPart = ft.dwHighDateTime;
    constexpr uint64_t kEpochDiff100ns = 116444736000000000ULL;
    return (li.QuadPart - kEpochDiff100ns) / 10000ULL;
}

inline uint64_t SteadyNanos() {
    static LARGE_INTEGER frequency = [] {
        LARGE_INTEGER f{};
        QueryPerformanceFrequency(&f);
        return f;
    }();
    LARGE_INTEGER counter{};
    QueryPerformanceCounter(&counter);
    if (frequency.QuadPart <= 0) return 0;
    return static_cast<uint64_t>((counter.QuadPart * 1000000000ULL) / static_cast<uint64_t>(frequency.QuadPart));
}

inline std::string HexBytes(const uint8_t* data, size_t len) {
    static const char* kHex = "0123456789ABCDEF";
    std::string out;
    out.reserve(len * 3);
    for (size_t i = 0; i < len; ++i) {
        if (i != 0) out.push_back(' ');
        out.push_back(kHex[(data[i] >> 4) & 0xF]);
        out.push_back(kHex[data[i] & 0xF]);
    }
    return out;
}

}  // namespace spindle::util

#endif  // SPINDLE_UTIL_HPP
