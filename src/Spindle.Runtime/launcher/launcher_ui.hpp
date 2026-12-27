#ifndef SPINDLE_LAUNCHER_UI_HPP
#define SPINDLE_LAUNCHER_UI_HPP

#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>

#include <functional>
#include <memory>
#include <string>

namespace spindle::launcher {

enum class UiPhase { Checking, Injecting, Completing, Closing, Error };

struct UiModel {
    UiPhase phase = UiPhase::Checking;
    std::wstring status = L"Locating target process\u2026";
    bool indeterminate = true;
    double target_progress = 0.0;
    bool retry_visible = false;
    bool closable = false;
};

bool InitializeGraphics(std::wstring& error);
void ShutdownGraphics();

class LauncherWindow {
public:
    using Callback = std::function<void()>;

    LauncherWindow();
    ~LauncherWindow();
    LauncherWindow(const LauncherWindow&) = delete;
    LauncherWindow& operator=(const LauncherWindow&) = delete;

    bool Create(HINSTANCE instance, std::wstring& error);
    void Destroy();

    void SetTickCallback(Callback callback);
    void SetRetryCallback(Callback callback);
    void SetCloseCallback(Callback callback);

    void ShowCentered();
    void UpdateModel(const UiModel& model);
    void StartDismiss(Callback on_finished);
    bool IsDismissing() const;
    bool IsShown() const;
    HWND hwnd() const;

private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

bool RenderSnapshot(const UiModel& model, int scale_percent, const std::wstring& png_path,
                    std::wstring& error);

}  // namespace spindle::launcher

#endif
