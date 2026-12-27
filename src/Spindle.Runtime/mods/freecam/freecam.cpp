#include <spindle/genshin.h>
#include <spindle/spindle.h>

#include <windows.h>

#include "default_config.hpp"

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>

namespace {

const SpindleModContext* g_context = nullptr;

using CameraUpdateFn = void (SPINDLE_CALL*)(void* self, float delta_time);
using FlushStateDataFn = void (SPINDLE_CALL*)(void* self, void* data);

CameraUpdateFn g_original_camera_update = nullptr;
FlushStateDataFn g_original_flush_state_data = nullptr;
SpindleHookHandle g_camera_update_hook = 0;
SpindleHookHandle g_flush_state_data_hook = 0;

// 7.3.0 miHoYoCamera.CameraStateData prefix, verified from
// CameraStateMgr.FlushStateData: Position @ +0x30, Orientation @ +0x48.
struct Vec3d {
    double x;
    double y;
    double z;
};

struct Quatd {
    double x;
    double y;
    double z;
    double w;
};

struct CameraStateDataPrefix {
    double fov;             // +0x00
    double near_clip;       // +0x08
    double dutch;           // +0x10
    Vec3d up;               // +0x18
    Vec3d position;         // +0x30
    Quatd orientation;      // +0x48
};

static_assert(offsetof(CameraStateDataPrefix, fov) == 0x00, "CameraStateData.fov offset changed");
static_assert(offsetof(CameraStateDataPrefix, position) == 0x30, "CameraStateData.position offset changed");
static_assert(offsetof(CameraStateDataPrefix, orientation) == 0x48, "CameraStateData.orientation offset changed");

constexpr double kPi = 3.14159265358979323846;
constexpr double kDegToRad = kPi / 180.0;
constexpr double kRadToDeg = 180.0 / kPi;
constexpr double kMaxPitchRad = 89.0 * kDegToRad;

struct FreecamConfig {
    int toggle_vk = VK_END;
    double speed = 8.0;
    double boost = 3.0;
    double sensitivity = 0.12;   // degrees per mouse count
    double key_look_speed = 90.0; // degrees per second (arrow keys)
    bool capture_input = true;
    // TOGGLE: press to enable, press again to exit. HOLD: active while the key
    // is held. Persisted in freecam.txt as toggle_mode=TOGGLE|HOLD.
    bool hold_mode = false;
};

std::atomic<bool> g_active{false};
std::atomic<bool> g_pending_capture{false};
std::atomic<bool> g_toggle_down{false};
std::atomic<bool> g_overlay_visible{false};
std::atomic<bool> g_reload_pending{false};

FreecamConfig g_config;
FreecamConfig ReadConfigFromFile();
Vec3d g_position{0.0, 0.0, 0.0};
Quatd g_orientation{0.0, 0.0, 0.0, 1.0};
double g_speed = 8.0;
double g_boost = 3.0;

LONGLONG g_qpc_frequency = 1;
uint64_t g_last_qpc = 0;
uint64_t g_active_flush_frames = 0;
uint64_t g_logged_flush_frames = 0;

// Input isolation: while freecam is active the game window procedure is
// subclassed. WM_INPUT is consumed to collect raw mouse deltas and to keep
// gameplay from seeing keyboard/mouse while the camera is flying.
HWND g_hwnd = nullptr;
WNDPROC g_prev_wndproc = nullptr;
bool g_capture_installed = false;
volatile LONG g_mouse_dx = 0;
volatile LONG g_mouse_dy = 0;
volatile LONG g_wheel_delta = 0;
bool g_last_cursor_valid = false;
POINT g_last_cursor{0, 0};

void Log(int32_t level, const char* format, ...) {
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->log == nullptr) return;
    char message[512];
    va_list args;
    va_start(args, format);
    vsnprintf(message, sizeof(message), format, args);
    va_end(args);
    g_context->api->log(g_context, level, message);
}

void EnsureDefaultConfig(const SpindleModContext* context) {
    DWORD error = 0;
    const auto result = spindle::defaults::EnsureConfigFileFromResource(
        reinterpret_cast<const void*>(&EnsureDefaultConfig), context->config_dir,
        L"freecam.txt", spindle::defaults::kDefaultConfigResourceId, &error);
    if (result == spindle::defaults::DefaultConfigResult::Created) {
        Log(SPINDLE_LOG_INFO, "freecam: created default config freecam.txt (embedded)");
    } else if (result == spindle::defaults::DefaultConfigResult::Failed) {
        Log(SPINDLE_LOG_WARN, "freecam: failed to initialize default config freecam.txt (win32=%lu)",
            static_cast<unsigned long>(error));
    }
}

uint64_t QpcNow() {
    LARGE_INTEGER counter{};
    QueryPerformanceCounter(&counter);
    return static_cast<uint64_t>(counter.QuadPart);
}

bool KeyDown(int vk) {
    return vk != 0 && (GetAsyncKeyState(vk) & 0x8000) != 0;
}

double ClampDouble(double value, double low, double high) {
    if (value < low) return low;
    if (value > high) return high;
    return value;
}

bool IsGameForeground() {
    HWND foreground = GetForegroundWindow();
    if (foreground == nullptr) return false;
    DWORD pid = 0;
    GetWindowThreadProcessId(foreground, &pid);
    return pid == GetCurrentProcessId();
}

struct EnumWindowContext {
    DWORD pid;
    HWND best;
    LONGLONG area;
};

BOOL CALLBACK EnumGameWindowProc(HWND hwnd, LPARAM lparam) {
    auto* ctx = reinterpret_cast<EnumWindowContext*>(lparam);
    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);
    if (pid != ctx->pid || !IsWindowVisible(hwnd)) return TRUE;
    RECT rc{};
    if (!GetClientRect(hwnd, &rc)) return TRUE;
    const LONG w = rc.right - rc.left;
    const LONG h = rc.bottom - rc.top;
    if (w < 320 || h < 240) return TRUE;
    const LONGLONG area = static_cast<LONGLONG>(w) * static_cast<LONGLONG>(h);
    if (area > ctx->area) {
        ctx->area = area;
        ctx->best = hwnd;
    }
    return TRUE;
}

HWND FindGameWindow() {
    const DWORD pid = GetCurrentProcessId();
    HWND foreground = GetForegroundWindow();
    if (foreground != nullptr) {
        DWORD fg_pid = 0;
        GetWindowThreadProcessId(foreground, &fg_pid);
        if (fg_pid == pid) return foreground;
    }
    EnumWindowContext ctx{pid, nullptr, 0};
    EnumWindows(&EnumGameWindowProc, reinterpret_cast<LPARAM>(&ctx));
    return ctx.best;
}

bool ComputeCursorCenter(POINT* out) {
    if (out == nullptr) return false;
    if (g_hwnd == nullptr || !IsWindow(g_hwnd)) {
        g_hwnd = FindGameWindow();
        if (g_hwnd == nullptr) return false;
    }
    RECT rc{};
    if (!GetClientRect(g_hwnd, &rc)) return false;
    POINT center{(rc.right - rc.left) / 2, (rc.bottom - rc.top) / 2};
    if (!ClientToScreen(g_hwnd, &center)) return false;
    *out = center;
    return true;
}

void ResetMouseState() {
    InterlockedExchange(&g_mouse_dx, 0);
    InterlockedExchange(&g_mouse_dy, 0);
    InterlockedExchange(&g_wheel_delta, 0);
    g_last_cursor_valid = false;
}

LRESULT CALLBACK FreecamWindowProc(HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam) {
    if (g_overlay_visible.load(std::memory_order_relaxed)) {
        if (g_prev_wndproc == nullptr) return DefWindowProcW(hwnd, msg, wparam, lparam);
        return CallWindowProcW(g_prev_wndproc, hwnd, msg, wparam, lparam);
    }
    if (g_active.load(std::memory_order_relaxed) && hwnd == g_hwnd) {
        if (msg == WM_INPUT) {
            alignas(RAWINPUT) BYTE buffer[sizeof(RAWINPUT) + 64];
            UINT size = static_cast<UINT>(sizeof(buffer));
            const UINT got = GetRawInputData(reinterpret_cast<HRAWINPUT>(lparam), RID_INPUT, buffer, &size,
                                             sizeof(RAWINPUTHEADER));
            if (got != static_cast<UINT>(-1) && got >= sizeof(RAWINPUTHEADER)) {
                const RAWINPUT* raw = reinterpret_cast<const RAWINPUT*>(buffer);
                if (raw->header.dwType == RIM_TYPEMOUSE) {
                    const RAWMOUSE& mouse = raw->data.mouse;
                    if ((mouse.usFlags & MOUSE_MOVE_ABSOLUTE) == 0) {
                        InterlockedExchangeAdd(&g_mouse_dx, mouse.lLastX);
                        InterlockedExchangeAdd(&g_mouse_dy, mouse.lLastY);
                    }
                    if ((mouse.usButtonFlags & RI_MOUSE_WHEEL) != 0) {
                        InterlockedExchangeAdd(&g_wheel_delta, static_cast<LONG>(static_cast<SHORT>(mouse.usButtonData)));
                    }
                }
            }
            return 0;
        }
        switch (msg) {
            case WM_MOUSEMOVE:
            case WM_LBUTTONDOWN:
            case WM_LBUTTONUP:
            case WM_LBUTTONDBLCLK:
            case WM_RBUTTONDOWN:
            case WM_RBUTTONUP:
            case WM_RBUTTONDBLCLK:
            case WM_MBUTTONDOWN:
            case WM_MBUTTONUP:
            case WM_MBUTTONDBLCLK:
            case WM_XBUTTONDOWN:
            case WM_XBUTTONUP:
                return 0;
            case WM_MOUSEWHEEL:
            case WM_MOUSEHWHEEL:
                InterlockedExchangeAdd(&g_wheel_delta, static_cast<LONG>(GET_WHEEL_DELTA_WPARAM(wparam)));
                return 0;
            case WM_KEYDOWN:
            case WM_KEYUP:
            case WM_CHAR:
            case WM_DEADCHAR:
            case WM_SYSCHAR:
            case WM_UNICHAR:
                return 0;
            default:
                break;
        }
    }
    if (g_prev_wndproc == nullptr) return DefWindowProcW(hwnd, msg, wparam, lparam);
    return CallWindowProcW(g_prev_wndproc, hwnd, msg, wparam, lparam);
}

void InstallInputCapture() {
    if (!g_config.capture_input) {
        Log(SPINDLE_LOG_INFO, "freecam: capture_input disabled; game input stays active and mouse look uses cursor deltas");
        return;
    }
    if (g_hwnd == nullptr || !IsWindow(g_hwnd)) {
        g_hwnd = FindGameWindow();
    }
    if (g_hwnd == nullptr) {
        Log(SPINDLE_LOG_WARN, "freecam: game window not found; keyboard/mouse input cannot be isolated");
        return;
    }
    ResetMouseState();
    SetLastError(0);
    const LONG_PTR previous = SetWindowLongPtrW(g_hwnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(&FreecamWindowProc));
    if (previous == 0) {
        const DWORD error = GetLastError();
        if (error != 0) {
            Log(SPINDLE_LOG_WARN, "freecam: input hook install failed error=%lu; game input stays active", error);
            return;
        }
    }
    g_prev_wndproc = reinterpret_cast<WNDPROC>(previous);
    g_capture_installed = true;
    g_last_cursor_valid = false;
    Log(SPINDLE_LOG_INFO, "freecam: input capture installed (raw mouse look, gameplay keyboard/mouse suppressed)");
}

void RemoveInputCapture() {
    if (g_capture_installed) {
        if (g_hwnd != nullptr && IsWindow(g_hwnd) && g_prev_wndproc != nullptr) {
            SetWindowLongPtrW(g_hwnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(g_prev_wndproc));
            Log(SPINDLE_LOG_INFO, "freecam: input capture removed");
        }
        g_capture_installed = false;
        g_prev_wndproc = nullptr;
    }
    ResetMouseState();
}

// ---------- math ----------

Vec3d VecAdd(const Vec3d& a, const Vec3d& b) {
    return {a.x + b.x, a.y + b.y, a.z + b.z};
}

Vec3d VecSub(const Vec3d& a, const Vec3d& b) {
    return {a.x - b.x, a.y - b.y, a.z - b.z};
}

Vec3d VecMul(const Vec3d& a, double s) {
    return {a.x * s, a.y * s, a.z * s};
}

double VecDot(const Vec3d& a, const Vec3d& b) {
    return a.x * b.x + a.y * b.y + a.z * b.z;
}

Vec3d VecCross(const Vec3d& a, const Vec3d& b) {
    return {a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x};
}

double VecLength(const Vec3d& v) {
    return std::sqrt(VecDot(v, v));
}

Quatd QuatMul(const Quatd& a, const Quatd& b) {
    const Vec3d av{a.x, a.y, a.z};
    const Vec3d bv{b.x, b.y, b.z};
    const double w = a.w * b.w - VecDot(av, bv);
    const Vec3d v = VecAdd(VecAdd(VecMul(bv, a.w), VecMul(av, b.w)), VecCross(av, bv));
    return {v.x, v.y, v.z, w};
}

Quatd QuatNormalize(const Quatd& q) {
    const double len = std::sqrt(q.x * q.x + q.y * q.y + q.z * q.z + q.w * q.w);
    if (len < 1e-12) return {0.0, 0.0, 0.0, 1.0};
    const double inv = 1.0 / len;
    return {q.x * inv, q.y * inv, q.z * inv, q.w * inv};
}

Quatd QuatFromAxisAngle(const Vec3d& axis, double radians) {
    const double len = VecLength(axis);
    if (len < 1e-12) return {0.0, 0.0, 0.0, 1.0};
    const double half = radians * 0.5;
    const double s = std::sin(half) / len;
    return {axis.x * s, axis.y * s, axis.z * s, std::cos(half)};
}

Vec3d QuatRotate(const Quatd& q, const Vec3d& v) {
    const Vec3d u{q.x, q.y, q.z};
    const Vec3d t = VecMul(VecCross(u, v), 2.0);
    return VecAdd(VecAdd(v, VecMul(t, q.w)), VecCross(u, t));
}

Quatd QuatFromCamera(const Quatd& raw) {
    return QuatNormalize(raw);
}

double CameraPitch(const Quatd& q) {
    const Vec3d forward = QuatRotate(q, {0.0, 0.0, 1.0});
    const double y = ClampDouble(forward.y, -1.0, 1.0);
    return std::asin(y);
}

double CameraYawDegrees(const Quatd& q) {
    const Vec3d forward = QuatRotate(q, {0.0, 0.0, 1.0});
    return std::atan2(forward.x, forward.z) * kRadToDeg;
}

void ApplyLook(double yaw_degrees_right, double pitch_degrees_down) {
    if (yaw_degrees_right != 0.0) {
        const Quatd yaw = QuatFromAxisAngle({0.0, 1.0, 0.0}, yaw_degrees_right * kDegToRad);
        g_orientation = QuatNormalize(QuatMul(yaw, g_orientation));
    }
    if (pitch_degrees_down != 0.0) {
        const double pitch = CameraPitch(g_orientation);
        const double target = ClampDouble(pitch - pitch_degrees_down * kDegToRad, -kMaxPitchRad, kMaxPitchRad);
        const double rotation_angle = pitch - target;
        if (std::fabs(rotation_angle) > 1e-12) {
            const Vec3d right = QuatRotate(g_orientation, {1.0, 0.0, 0.0});
            const Quatd q = QuatFromAxisAngle(right, rotation_angle);
            g_orientation = QuatNormalize(QuatMul(q, g_orientation));
        }
    }
}

void ApplyMovement(double dt) {
    if (dt <= 0.0) return;
    Vec3d move{0.0, 0.0, 0.0};
    const Vec3d forward = QuatRotate(g_orientation, {0.0, 0.0, 1.0});
    const Vec3d right = QuatRotate(g_orientation, {1.0, 0.0, 0.0});
    if (KeyDown('W')) move = VecAdd(move, forward);
    if (KeyDown('S')) move = VecSub(move, forward);
    if (KeyDown('D')) move = VecAdd(move, right);
    if (KeyDown('A')) move = VecSub(move, right);
    if (KeyDown(VK_SPACE)) move.y += 1.0;
    if (KeyDown(VK_SHIFT)) move.y -= 1.0;
    const double length = VecLength(move);
    if (length < 1e-9) return;
    double speed = g_speed;
    if (KeyDown(VK_CONTROL)) speed *= g_boost;
    const double scale = speed * dt / length;
    g_position = VecAdd(g_position, VecMul(move, scale));
}

// ---------- input ----------

const char* KeyDisplayName(int vk, char* buffer, size_t buffer_size) {
    if (vk >= VK_F1 && vk <= VK_F12) {
        snprintf(buffer, buffer_size, "F%d", vk - VK_F1 + 1);
        return buffer;
    }
    switch (vk) {
        case VK_END: snprintf(buffer, buffer_size, "END"); return buffer;
        case VK_HOME: snprintf(buffer, buffer_size, "HOME"); return buffer;
        case VK_INSERT: snprintf(buffer, buffer_size, "INSERT"); return buffer;
        case VK_DELETE: snprintf(buffer, buffer_size, "DELETE"); return buffer;
        case VK_PRIOR: snprintf(buffer, buffer_size, "PAGEUP"); return buffer;
        case VK_NEXT: snprintf(buffer, buffer_size, "PAGEDOWN"); return buffer;
        case VK_PAUSE: snprintf(buffer, buffer_size, "PAUSE"); return buffer;
        case VK_SCROLL: snprintf(buffer, buffer_size, "SCROLLLOCK"); return buffer;
        case VK_TAB: snprintf(buffer, buffer_size, "TAB"); return buffer;
        case VK_CAPITAL: snprintf(buffer, buffer_size, "CAPSLOCK"); return buffer;
        case VK_BACK: snprintf(buffer, buffer_size, "BACKSPACE"); return buffer;
        default: break;
    }
    if (vk > 0x20 && vk < 0x7F) {
        const char c = static_cast<char>(vk);
        snprintf(buffer, buffer_size, "%c", c);
    } else {
        snprintf(buffer, buffer_size, "VK_0x%02X", vk);
    }
    return buffer;
}

void ShowFreecamToast(bool enabled) {
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->event_emit == nullptr) return;
    SpindleToastEvent event{};
    event.struct_size = sizeof(event);
    event.abi_version = SPINDLE_EVENT_ABI_VERSION;
    event.title = "自由相机";
    event.message = "相机 · 自由视角";
    event.keycap = enabled ? "ON" : "OFF";
    event.severity = enabled ? SPINDLE_TOAST_INFO : SPINDLE_TOAST_WARN;
    event.duration_ms = 0;
    g_context->api->event_emit(g_context, SPINDLE_EVENT_TOAST, &event, sizeof(event));
}

void ActivateFreecam() {
    g_active.store(true, std::memory_order_relaxed);
    g_pending_capture.store(true, std::memory_order_relaxed);
    g_active_flush_frames = 0;
    g_logged_flush_frames = 0;
    g_last_qpc = QpcNow();
    ResetMouseState();
    g_hwnd = FindGameWindow();
    InstallInputCapture();
    ShowFreecamToast(true);
    char key_name[24];
    if (g_config.hold_mode) {
        Log(SPINDLE_LOG_INFO,
            "freecam: enabled (hold %s to fly, release to exit; WASD move, Space up, Shift down, Ctrl boost, mouse/arrows look, wheel speed)",
            KeyDisplayName(g_config.toggle_vk, key_name, sizeof(key_name)));
    } else {
        Log(SPINDLE_LOG_INFO,
            "freecam: enabled (toggle=%s again to exit; WASD move, Space up, Shift down, Ctrl boost, mouse/arrows look, wheel speed)",
            KeyDisplayName(g_config.toggle_vk, key_name, sizeof(key_name)));
    }
}

void DeactivateFreecam(bool notify = true) {
    g_active.store(false, std::memory_order_relaxed);
    g_pending_capture.store(false, std::memory_order_relaxed);
    RemoveInputCapture();
    ResetMouseState();
    if (notify) ShowFreecamToast(false);
    Log(SPINDLE_LOG_INFO, "freecam: disabled; game camera restored (freecam applied %llu frame(s))",
        static_cast<unsigned long long>(g_active_flush_frames));
}

void UpdateFreecamInput() {
    if (g_overlay_visible.load(std::memory_order_relaxed)) {
        if (g_active.load(std::memory_order_relaxed)) DeactivateFreecam(false);
        g_toggle_down.store(false, std::memory_order_relaxed);
        g_last_cursor_valid = false;
        return;
    }
    if (g_reload_pending.exchange(false, std::memory_order_relaxed)) {
        const FreecamConfig updated = ReadConfigFromFile();
        g_config = updated;
        g_speed = updated.speed;
        g_boost = updated.boost;
        char reload_key[24];
        KeyDisplayName(g_config.toggle_vk, reload_key, sizeof(reload_key));
        Log(SPINDLE_LOG_INFO,
            "freecam: config hot-reloaded (toggle=%s mode=%s speed=%.1f boost=%.1f sensitivity=%.2f key_look=%.0f capture_input=%d)",
            reload_key, g_config.hold_mode ? "HOLD" : "TOGGLE", g_config.speed, g_config.boost, g_config.sensitivity,
            g_config.key_look_speed, g_config.capture_input ? 1 : 0);
    }
    const uint64_t now = QpcNow();
    double dt = 0.0;
    if (g_last_qpc != 0 && now > g_last_qpc) {
        dt = static_cast<double>(now - g_last_qpc) / static_cast<double>(g_qpc_frequency);
    }
    g_last_qpc = now;
    if (dt > 0.1) dt = 0.1;

    const bool foreground = IsGameForeground();
    const bool toggle_down = foreground && KeyDown(g_config.toggle_vk);
    if (g_config.hold_mode) {
        if (toggle_down && !g_active.load(std::memory_order_relaxed)) {
            ActivateFreecam();
        } else if (!toggle_down && g_active.load(std::memory_order_relaxed)) {
            DeactivateFreecam();
        }
    } else if (toggle_down && !g_toggle_down.load(std::memory_order_relaxed)) {
        if (g_active.load(std::memory_order_relaxed)) {
            DeactivateFreecam();
        } else {
            ActivateFreecam();
        }
    }
    g_toggle_down.store(toggle_down, std::memory_order_relaxed);

    if (!g_active.load(std::memory_order_relaxed)) return;
    if (!foreground) {
        g_last_cursor_valid = false;
        return;
    }

    LONG dx = InterlockedExchange(&g_mouse_dx, 0);
    LONG dy = InterlockedExchange(&g_mouse_dy, 0);
    const LONG wheel = InterlockedExchange(&g_wheel_delta, 0);

    if (g_pending_capture.load(std::memory_order_relaxed)) {
        // The first frame only captures the game camera inside FlushStateData.
        g_last_cursor_valid = false;
        return;
    }

    if (!g_capture_installed) {
        // Fallback for capture_input=0: the game still owns the cursor, so
        // derive deltas from cursor movement and recenter each frame. When raw
        // input capture is active, WM_INPUT deltas are authoritative and the
        // cursor is never read: the game's CursorLockMode keeps moving it and
        // mixing both sources would inject phantom rotation.
        POINT cursor{0, 0};
        if (dx == 0 && dy == 0 && GetCursorPos(&cursor) && g_last_cursor_valid) {
            dx = cursor.x - g_last_cursor.x;
            dy = cursor.y - g_last_cursor.y;
        }
        POINT center{0, 0};
        if (ComputeCursorCenter(&center)) {
            SetCursorPos(center.x, center.y);
            g_last_cursor = center;
            g_last_cursor_valid = true;
        } else {
            g_last_cursor_valid = false;
        }
    }

    if (wheel != 0) {
        const double steps = static_cast<double>(wheel) / static_cast<double>(WHEEL_DELTA);
        const double updated = ClampDouble(g_speed * std::pow(1.2, steps), 0.5, 100.0);
        if (std::fabs(updated - g_speed) > 1e-9) {
            g_speed = updated;
            Log(SPINDLE_LOG_INFO, "freecam: speed=%.1f m/s (boost x%.1f)", g_speed, g_boost);
        }
    }

    double yaw_degrees = static_cast<double>(dx) * g_config.sensitivity;
    double pitch_degrees = static_cast<double>(dy) * g_config.sensitivity;
    const double key_turn = g_config.key_look_speed * dt;
    if (KeyDown(VK_RIGHT)) yaw_degrees += key_turn;
    if (KeyDown(VK_LEFT)) yaw_degrees -= key_turn;
    if (KeyDown(VK_UP)) pitch_degrees -= key_turn;
    if (KeyDown(VK_DOWN)) pitch_degrees += key_turn;
    ApplyLook(yaw_degrees, pitch_degrees);
    ApplyMovement(dt);
}

// ---------- hooks ----------

void SPINDLE_CALL HookedCameraUpdate(void* self, float delta_time) {
    UpdateFreecamInput();
    if (g_original_camera_update != nullptr) {
        g_original_camera_update(self, delta_time);
    }
}

void SPINDLE_CALL HookedFlushStateData(void* self, void* data_ptr) {
    if (data_ptr != nullptr && g_active.load(std::memory_order_relaxed)) {
        auto* data = static_cast<CameraStateDataPrefix*>(data_ptr);
        if (g_pending_capture.load(std::memory_order_relaxed)) {
            g_position = data->position;
            g_orientation = QuatFromCamera(data->orientation);
            g_pending_capture.store(false, std::memory_order_relaxed);
            Log(SPINDLE_LOG_INFO,
                "freecam: captured camera pos=(%.2f, %.2f, %.2f) yaw=%.1f pitch=%.1f fov=%.1f near=%.3f",
                g_position.x, g_position.y, g_position.z,
                CameraYawDegrees(g_orientation), CameraPitch(g_orientation) * kRadToDeg, data->fov, data->near_clip);
        } else {
            data->position = g_position;
            data->orientation = g_orientation;
            ++g_active_flush_frames;
            if (g_logged_flush_frames == 0 || g_active_flush_frames >= g_logged_flush_frames + 300) {
                g_logged_flush_frames = g_active_flush_frames;
                Log(SPINDLE_LOG_INFO,
                    "freecam: active frame=%llu pos=(%.2f, %.2f, %.2f) yaw=%.1f pitch=%.1f speed=%.1f",
                    static_cast<unsigned long long>(g_active_flush_frames),
                    g_position.x, g_position.y, g_position.z,
                    CameraYawDegrees(g_orientation), CameraPitch(g_orientation) * kRadToDeg, g_speed);
            }
        }
    }
    if (g_original_flush_state_data != nullptr) {
        g_original_flush_state_data(self, data_ptr);
    }
}

// ---------- config ----------

char* Trim(char* text) {
    while (*text == ' ' || *text == '\t') ++text;
    size_t length = strlen(text);
    while (length > 0 && (text[length - 1] == '\r' || text[length - 1] == '\n' ||
                          text[length - 1] == ' ' || text[length - 1] == '\t')) {
        text[--length] = '\0';
    }
    return text;
}

int ParseToggleKey(const char* value) {
    if (value == nullptr || *value == '\0') return 0;
    if ((value[0] == 'F' || value[0] == 'f') && value[1] >= '1' && value[1] <= '9') {
        char* end = nullptr;
        const long number = strtol(value + 1, &end, 10);
        if (end != value + 1 && *end == '\0' && number >= 1 && number <= 12) {
            return VK_F1 + static_cast<int>(number) - 1;
        }
    }
    struct NamedKey {
        const char* name;
        int vk;
    };
    static const NamedKey kNamed[] = {
        {"HOME", VK_HOME}, {"END", VK_END}, {"INSERT", VK_INSERT}, {"DELETE", VK_DELETE},
        {"PAGEUP", VK_PRIOR}, {"PAGEDOWN", VK_NEXT}, {"PAUSE", VK_PAUSE}, {"SCROLLLOCK", VK_SCROLL},
        {"TAB", VK_TAB}, {"CAPSLOCK", VK_CAPITAL}, {"BACKSPACE", VK_BACK},
    };
    for (const NamedKey& key : kNamed) {
        if (_stricmp(value, key.name) == 0) return key.vk;
    }
    if (value[0] == '0' && (value[1] == 'x' || value[1] == 'X')) {
        char* end = nullptr;
        const unsigned long vk = strtoul(value + 2, &end, 16);
        if (end != value + 2 && *end == '\0' && vk > 0 && vk <= 0xFE) return static_cast<int>(vk);
        return 0;
    }
    if (value[1] == '\0') {
        const char c = value[0];
        if (c >= 'A' && c <= 'Z') return c;
        if (c >= 'a' && c <= 'z') return c - 'a' + 'A';
        if (c >= '0' && c <= '9') return c;
    }
    return 0;
}

bool ParseBool(const char* value, bool fallback) {
    if (value == nullptr) return fallback;
    if (_stricmp(value, "1") == 0 || _stricmp(value, "true") == 0 ||
        _stricmp(value, "yes") == 0 || _stricmp(value, "on") == 0) return true;
    if (_stricmp(value, "0") == 0 || _stricmp(value, "false") == 0 ||
        _stricmp(value, "no") == 0 || _stricmp(value, "off") == 0) return false;
    return fallback;
}

FreecamConfig ReadConfigFromFile() {
    FreecamConfig config;
    if (g_context == nullptr || g_context->config_dir == nullptr) return config;
    wchar_t path[1024];
    swprintf_s(path, L"%ls\\freecam.txt", g_context->config_dir);
    FILE* file = nullptr;
    if (_wfopen_s(&file, path, L"rb") != 0 || file == nullptr) return config;

    bool loaded = false;
    char line[256];
    while (fgets(line, sizeof(line), file) != nullptr) {
        char* p = Trim(line);
        if (*p == '\0' || *p == '#' || *p == ';') continue;
        char* hash = strchr(p, '#');
        if (hash != nullptr) *hash = '\0';
        char* eq = strchr(p, '=');
        if (eq == nullptr) continue;
        *eq = '\0';
        char* key = Trim(p);
        char* value = Trim(eq + 1);
        if (*key == '\0' || *value == '\0') continue;
        if (_stricmp(key, "toggle") == 0) {
            const int vk = ParseToggleKey(value);
            if (vk != 0) {
                config.toggle_vk = vk;
                loaded = true;
            }
        } else if (_stricmp(key, "speed") == 0) {
            char* end = nullptr;
            const double v = strtod(value, &end);
            if (end != value && std::isfinite(v)) {
                config.speed = ClampDouble(v, 0.5, 100.0);
                loaded = true;
            }
        } else if (_stricmp(key, "boost") == 0) {
            char* end = nullptr;
            const double v = strtod(value, &end);
            if (end != value && std::isfinite(v)) {
                config.boost = ClampDouble(v, 1.0, 10.0);
                loaded = true;
            }
        } else if (_stricmp(key, "sensitivity") == 0) {
            char* end = nullptr;
            const double v = strtod(value, &end);
            if (end != value && std::isfinite(v)) {
                config.sensitivity = ClampDouble(v, 0.01, 2.0);
                loaded = true;
            }
        } else if (_stricmp(key, "key_look_speed") == 0) {
            char* end = nullptr;
            const double v = strtod(value, &end);
            if (end != value && std::isfinite(v)) {
                config.key_look_speed = ClampDouble(v, 10.0, 360.0);
                loaded = true;
            }
        } else if (_stricmp(key, "capture_input") == 0) {
            config.capture_input = ParseBool(value, config.capture_input);
            loaded = true;
        } else if (_stricmp(key, "toggle_mode") == 0) {
            if (_stricmp(value, "HOLD") == 0 || _stricmp(value, "hold") == 0) {
                config.hold_mode = true;
                loaded = true;
            } else if (_stricmp(value, "TOGGLE") == 0 || _stricmp(value, "toggle") == 0) {
                config.hold_mode = false;
                loaded = true;
            }
        }
    }
    fclose(file);
    if (loaded) {
        Log(SPINDLE_LOG_INFO,
            "freecam: config toggle_vk=0x%02X mode=%s speed=%.1f boost=%.1f sensitivity=%.2f key_look=%.0f capture_input=%d",
            config.toggle_vk, config.hold_mode ? "HOLD" : "TOGGLE", config.speed, config.boost,
            config.sensitivity, config.key_look_speed, config.capture_input ? 1 : 0);
    }
    return config;
}

void SPINDLE_CALL OnConfigChanged(const SpindleModContext* context, const char* event_id,
                                  const void* payload, size_t payload_size, void* user) {
    (void)context;
    (void)event_id;
    (void)user;
    if (payload == nullptr || payload_size < sizeof(SpindleConfigChangedEvent)) return;
    const auto* event = static_cast<const SpindleConfigChangedEvent*>(payload);
    if (event->struct_size < sizeof(SpindleConfigChangedEvent)) return;
    if (g_context == nullptr || event->mod_id == nullptr || strcmp(event->mod_id, g_context->id) != 0) return;
    g_reload_pending.store(true, std::memory_order_relaxed);
}

void SPINDLE_CALL OnOverlayVisibility(const SpindleModContext* context, const char* event_id,
                                      const void* payload, size_t payload_size, void* user) {
    (void)context;
    (void)event_id;
    (void)user;
    if (payload == nullptr || payload_size < sizeof(SpindleOverlayVisibilityEvent)) return;
    const auto* event = static_cast<const SpindleOverlayVisibilityEvent*>(payload);
    if (event->struct_size < sizeof(SpindleOverlayVisibilityEvent) || event->abi_version != SPINDLE_EVENT_ABI_VERSION) return;
    g_overlay_visible.store(event->visible != 0, std::memory_order_relaxed);
}

bool Resolve(const char* symbol, uintptr_t* out_address, const char* what) {
    *out_address = 0;
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->resolve_symbol == nullptr) return false;
    const char* signature = nullptr;
    const int32_t status = g_context->api->resolve_symbol(g_context, symbol, out_address, &signature);
    if (status != SPINDLE_OK || *out_address == 0) {
        Log(SPINDLE_LOG_WARN, "freecam: resolve %s failed status=%d", what, status);
        return false;
    }
    Log(SPINDLE_LOG_INFO, "freecam: resolve %s -> 0x%llX (%s)", what,
        static_cast<unsigned long long>(*out_address), signature != nullptr ? signature : "");
    return true;
}

bool AttachHook(const char* symbol, const char* signature, void* detour, void** out_original,
                SpindleHookHandle* out_handle, const char* what) {
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->hook_attach == nullptr) return false;
    SpindleHookOptions options{};
    options.struct_size = sizeof(SpindleHookOptions);
    options.signature = signature;
    options.priority = 100;
    options.flags = SPINDLE_HOOK_FLAG_ENABLE_NOW;
    const int32_t status = g_context->api->hook_attach(g_context, symbol, detour, out_original, &options, out_handle);
    if (status != SPINDLE_OK) {
        Log(SPINDLE_LOG_ERROR, "freecam: hook %s (%s) failed status=%d", what, symbol, status);
        return false;
    }
    Log(SPINDLE_LOG_INFO, "freecam: hook %s installed handle=%llu", what,
        static_cast<unsigned long long>(*out_handle));
    return true;
}

}  // namespace

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_main(const SpindleModContext* context) {
    g_context = context;
    if (context == nullptr || context->api == nullptr) return;

    LARGE_INTEGER frequency{};
    if (QueryPerformanceFrequency(&frequency) && frequency.QuadPart > 0) {
        g_qpc_frequency = frequency.QuadPart;
    }
    EnsureDefaultConfig(context);
    g_config = ReadConfigFromFile();
    g_speed = g_config.speed;
    g_boost = g_config.boost;

    char toggle_name[24];
    KeyDisplayName(g_config.toggle_vk, toggle_name, sizeof(toggle_name));
    Log(SPINDLE_LOG_INFO, "freecam: spindle_main (MC-style detached camera for Genshin 7.3.0)");
    Log(SPINDLE_LOG_INFO, "freecam: controls toggle=%s WASD=move Space=up Shift=down Ctrl=boost Mouse/Arrows=look Wheel=speed", toggle_name);

    uintptr_t address = 0;
    Resolve("HHIKNMLNICD::IBJPNNMGNEE(System.Single)", &address, "HHIKNMLNICD.IBJPNNMGNEE");
    Resolve("miHoYoCamera.CameraStateMgr::FlushStateData(miHoYoCamera.CameraStateData)", &address,
            "CameraStateMgr.FlushStateData");

    const bool update_ok = AttachHook("HHIKNMLNICD::IBJPNNMGNEE(System.Single)", "void(void*, float)",
        reinterpret_cast<void*>(&HookedCameraUpdate),
        reinterpret_cast<void**>(&g_original_camera_update), &g_camera_update_hook, "HHIKNMLNICD.IBJPNNMGNEE");
    const bool flush_ok = AttachHook("miHoYoCamera.CameraStateMgr::FlushStateData(miHoYoCamera.CameraStateData)",
        "void(void*, void*)", reinterpret_cast<void*>(&HookedFlushStateData),
        reinterpret_cast<void**>(&g_original_flush_state_data), &g_flush_state_data_hook, "CameraStateMgr.FlushStateData");

    if (!update_ok || !flush_ok) {
        Log(SPINDLE_LOG_ERROR, "freecam: hooks incomplete (camera_update=%s flush_state_data=%s)",
            update_ok ? "ok" : "failed", flush_ok ? "ok" : "failed");
        return;
    }
    Log(SPINDLE_LOG_INFO, "freecam: active; press %s in game to detach/release the camera", toggle_name);

    if (context->api->event_subscribe != nullptr) {
        SpindleSubscription sub = 0;
        context->api->event_subscribe(context, SPINDLE_EVENT_CONFIG_CHANGED, &OnConfigChanged, nullptr, 0, &sub);
        context->api->event_subscribe(context, SPINDLE_EVENT_OVERLAY_VISIBILITY, &OnOverlayVisibility, nullptr, 0, &sub);
    }
}

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_client(const SpindleModContext* context) {
    (void)context;
    char toggle_name[24];
    KeyDisplayName(g_config.toggle_vk, toggle_name, sizeof(toggle_name));
    Log(SPINDLE_LOG_INFO, "freecam: client ready (toggle %s; WASD/Space/Shift/Ctrl + mouse or arrows)", toggle_name);
}
