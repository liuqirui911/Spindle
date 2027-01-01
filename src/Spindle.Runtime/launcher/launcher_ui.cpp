#include "launcher_ui.hpp"
#include "spindle_util.hpp"

#include <gdiplus.h>
#include <windowsx.h>

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <cwchar>
#include <memory>
#include <string>
#include <vector>

using namespace Gdiplus;

namespace spindle::launcher {
namespace {

constexpr double kEnterDuration = 0.38;
constexpr double kDismissDuration = 0.38;
constexpr double kProgressDuration = 0.28;
constexpr double kIndeterminateDuration = 1.25;

constexpr float kCardX = 56.0f;
constexpr float kCardY = 44.0f;
constexpr float kCardW = 312.0f;
constexpr float kCardH = 137.0f;
constexpr float kPillX = 66.0f;    // kCardX + 10
constexpr float kPillTop = 121.0f; // relative to kCardY
constexpr float kPillW = 292.0f;
constexpr float kPillHNormal = 35.0f;
constexpr float kPillHError = 69.0f;
constexpr float kTrackX = 83.0f; // kCardX + 27
constexpr float kTrackY = 179.5f;
constexpr float kTrackW = 258.0f;
constexpr float kTrackH = 6.0f;
constexpr float kCanvasW = 424.0f;
constexpr float kCanvasH = 281.0f;

constexpr uint32_t kColWindow = 0x110F12;
constexpr uint32_t kColPill = 0x161418;
constexpr uint32_t kColTrack = 0x080709;
constexpr uint32_t kColTeal = 0x006466;
constexpr uint32_t kColTealHover = 0x077D80;
constexpr uint32_t kColGlow = 0x07C2C5;
constexpr uint32_t kColError = 0xFA2A67;
constexpr uint32_t kColErrorDark = 0x9E1640;
constexpr uint32_t kColText = 0xFFFFFF;
constexpr uint32_t kColMuted = 0x7A7580;
constexpr uint32_t kColDots = 0x2B262E;
constexpr uint32_t kColDotsHover = 0x423B47;
constexpr uint32_t kColIconBg = 0x19161A;

ULONG_PTR g_gdiplus_token = 0;
bool g_gdiplus_ready = false;

double NowSeconds() {
    return static_cast<double>(util::SteadyNanos()) / 1000000000.0;
}

double Clamp01(double value) {
    return value < 0.0 ? 0.0 : (value > 1.0 ? 1.0 : value);
}

// cubic-bezier(0.22, 1, 0.36, 1) used throughout the motion demo.
double EaseCurve(double u) {
    u = Clamp01(u);
    if (u <= 0.0) return 0.0;
    if (u >= 1.0) return 1.0;
    double lo = 0.0;
    double hi = 1.0;
    for (int i = 0; i < 22; ++i) {
        const double t = (lo + hi) * 0.5;
        const double mt = 1.0 - t;
        const double x = 3.0 * mt * mt * t * 0.22 + 3.0 * mt * t * t * 0.36 + t * t * t;
        if (x < u) lo = t;
        else hi = t;
    }
    const double t = (lo + hi) * 0.5;
    const double mt = 1.0 - t;
    return 1.0 - mt * mt * mt;
}

Color Rgb(uint32_t rgb, BYTE alpha = 255) {
    return Color(alpha, static_cast<BYTE>((rgb >> 16) & 0xFF), static_cast<BYTE>((rgb >> 8) & 0xFF),
                 static_cast<BYTE>(rgb & 0xFF));
}

void AddRoundRect(GraphicsPath& path, float x, float y, float w, float h, float r) {
    if (w <= 0.0f || h <= 0.0f) return;
    if (r * 2.0f > w) r = w * 0.5f;
    if (r * 2.0f > h) r = h * 0.5f;
    if (r <= 0.0f) {
        path.AddRectangle(RectF(x, y, w, h));
        return;
    }
    const float d = r * 2.0f;
    path.AddArc(x, y, d, d, 180.0f, 90.0f);
    path.AddArc(x + w - d, y, d, d, 270.0f, 90.0f);
    path.AddArc(x + w - d, y + h - d, d, d, 0.0f, 90.0f);
    path.AddArc(x, y + h - d, d, d, 90.0f, 90.0f);
    path.CloseFigure();
}

void FillRounded(Graphics& g, float x, float y, float w, float h, float r, const Color& color) {
    if (w <= 0.0f || h <= 0.0f) return;
    GraphicsPath path;
    AddRoundRect(path, x, y, w, h, r);
    SolidBrush brush(color);
    g.FillPath(&brush, &path);
}

void FillRounded(Graphics& g, float x, float y, float w, float h, float r, Brush& brush) {
    if (w <= 0.0f || h <= 0.0f) return;
    GraphicsPath path;
    AddRoundRect(path, x, y, w, h, r);
    g.FillPath(&brush, &path);
}

void StrokeRounded(Graphics& g, float x, float y, float w, float h, float r, const Color& color,
                   float width = 1.0f) {
    if (w <= 0.0f || h <= 0.0f) return;
    GraphicsPath path;
    AddRoundRect(path, x, y, w, h, r);
    Pen pen(color, width);
    g.DrawPath(&pen, &path);
}

void FillPoly(Graphics& g, std::initializer_list<PointF> pts, const Color& color) {
    SolidBrush brush(color);
    g.FillPolygon(&brush, pts.begin(), static_cast<INT>(pts.size()));
}

void FillPolyHole(Graphics& g, std::initializer_list<PointF> outer, std::initializer_list<PointF> hole,
                  const Color& color) {
    GraphicsPath path(FillModeAlternate);
    path.AddPolygon(outer.begin(), static_cast<INT>(outer.size()));
    path.AddPolygon(hole.begin(), static_cast<INT>(hole.size()));
    SolidBrush brush(color);
    g.FillPath(&brush, &path);
}

// Vector version of the Spindle flagship icon (spindle-icon.svg, 128x128).
void DrawBrandIcon(Graphics& g, float x, float y, float size) {
    const GraphicsState state = g.Save();
    g.TranslateTransform(x, y);
    g.ScaleTransform(size / 128.0f, size / 128.0f);

    FillRounded(g, 0.0f, 0.0f, 128.0f, 128.0f, 28.0f, Rgb(kColIconBg));
    {
        GraphicsPath ring;
        AddRoundRect(ring, 1.0f, 1.0f, 126.0f, 126.0f, 27.0f);
        Pen pen(Rgb(0xFFFFFF, 20), 2.0f);
        g.DrawPath(&pen, &ring);
    }
    FillPoly(g, {{44, 28}, {78, 28}, {67, 39}, {46, 39}, {46, 58}, {52, 58}, {41, 69}, {35, 63}, {35, 37}},
             Rgb(kColTeal));
    FillPoly(g, {{87, 59}, {93, 65}, {93, 91}, {84, 100}, {50, 100}, {61, 89}, {82, 89}, {82, 70}, {76, 70}},
             Rgb(kColTeal));

    const GraphicsState spindle_state = g.Save();
    g.TranslateTransform(64.0f, 64.0f);
    g.RotateTransform(-45.0f);
    FillPolyHole(g, {{-24, 0}, {-10, -9}, {14, -9}, {50, 0}, {14, 9}, {-10, 9}},
                 {{-5, 0}, {4, -2.6f}, {15, -2.6f}, {23, 0}, {15, 2.6f}, {4, 2.6f}}, Rgb(kColGlow));
    FillPoly(g, {{-47, -5}, {-35, -9}, {-28, 0}, {-35, 9}, {-47, 5}, {-40, 0}}, Rgb(kColGlow));
    g.Restore(spindle_state);
    g.Restore(state);
}

// Vector version of the SPINDLE wordmark (spindle-wordmark-white.svg).
void DrawWordmark(Graphics& g, float x, float y, float width, float height) {
    const GraphicsState state = g.Save();
    g.TranslateTransform(x, y);
    g.ScaleTransform(width / 286.0f, height / 60.0f);
    auto P = [](float px, float py) { return PointF(px + 4.0f, py + 6.0f); };
    const Color white = Rgb(kColText);
    const Color glow = Rgb(kColGlow);
    FillPoly(g, {P(5, 0), P(34, 0), P(29, 10), P(10, 10), P(10, 19), P(29, 19), P(34, 24), P(34, 43),
                 P(29, 48), P(0, 48), P(5, 38), P(24, 38), P(24, 29), P(5, 29), P(0, 24), P(0, 5)}, white);
    FillPolyHole(g, {P(42, 0), P(75, 0), P(75, 29), P(52, 29), P(52, 48), P(42, 48)},
                 {P(52, 10), P(65, 10), P(65, 19), P(52, 19)}, white);
    FillPoly(g, {P(83, 0), P(93, 0), P(93, 17), P(83, 27)}, white);
    FillPoly(g, {P(83, 32), P(93, 22), P(93, 48), P(83, 48)}, glow);
    FillPoly(g, {P(101, 0), P(112, 0), P(126, 29), P(126, 0), P(136, 0), P(136, 48), P(125, 48),
                 P(111, 19), P(111, 48), P(101, 48)}, white);
    FillPolyHole(g, {P(145, 0), P(169, 0), P(179, 10), P(179, 38), P(169, 48), P(145, 48)},
                 {P(155, 10), P(155, 38), P(165, 38), P(169, 34), P(169, 14), P(165, 10)}, white);
    FillPoly(g, {P(187, 0), P(197, 0), P(197, 38), P(216, 38), P(216, 48), P(187, 48)}, white);
    FillPoly(g, {P(221, 0), P(252, 0), P(252, 10), P(231, 10), P(231, 19), P(246, 19), P(246, 29),
                 P(231, 29), P(231, 38), P(252, 38), P(252, 48), P(221, 48)}, white);
    SolidBrush glow_brush(glow);
    g.FillRectangle(&glow_brush, 264.0f, 44.0f, 10.0f, 10.0f);
    g.Restore(state);
}

std::wstring EllipsizeText(Graphics& g, const std::wstring& text, Font& font, const StringFormat& measure_fmt,
                           float max_width) {
    RectF layout;
    g.MeasureString(text.c_str(), static_cast<INT>(text.size()), &font, PointF(0.0f, 0.0f), &measure_fmt, &layout);
    if (layout.Width <= max_width) return text;
    const std::wstring ellipsis = L"\u2026";
    size_t lo = 0;
    size_t hi = text.size();
    while (lo < hi) {
        const size_t mid = (lo + hi + 1) / 2;
        const std::wstring candidate = text.substr(0, mid) + ellipsis;
        RectF cand_layout;
        g.MeasureString(candidate.c_str(), static_cast<INT>(candidate.size()), &font, PointF(0.0f, 0.0f),
                        &measure_fmt, &cand_layout);
        if (cand_layout.Width <= max_width) lo = mid;
        else hi = mid - 1;
    }
    if (lo == 0) return ellipsis;
    return text.substr(0, lo) + ellipsis;
}

void DrawCenteredText(Graphics& g, const std::wstring& text, const RectF& box, const Color& color, bool bold,
                      float font_size) {
    Font font(L"Segoe UI", font_size, bold ? FontStyleBold : FontStyleRegular, UnitPixel);
    StringFormat measure_fmt(StringFormat::GenericTypographic());
    measure_fmt.SetFormatFlags(StringFormatFlagsNoWrap | StringFormatFlagsMeasureTrailingSpaces);
    const std::wstring shown = EllipsizeText(g, text, font, measure_fmt, box.Width);

    StringFormat draw_fmt(StringFormat::GenericTypographic());
    draw_fmt.SetFormatFlags(StringFormatFlagsNoWrap);
    draw_fmt.SetAlignment(StringAlignmentCenter);
    draw_fmt.SetLineAlignment(StringAlignmentCenter);
    SolidBrush brush(color);
    g.DrawString(shown.c_str(), static_cast<INT>(shown.size()), &font, box, &draw_fmt, &brush);
}

bool PointInRect(const RectF& rect, float x, float y) {
    return x >= rect.X && x <= rect.X + rect.Width && y >= rect.Y && y <= rect.Y + rect.Height;
}

RectF RetryButtonRect() {
    return RectF(kPillX + 218.0f, kCardY + kPillTop + 29.0f, 57.0f, 26.0f);
}

RectF CloseDotHitRect() {
    return RectF(kCardX + 290.0f - 3.0f, kCardY + 15.0f - 3.0f, 13.0f, 13.0f);
}

std::unique_ptr<Bitmap> BuildMaskBitmap(int width, int height, float x, float y, float w, float h, float radius,
                                        std::vector<uint8_t>& alpha_out) {
    alpha_out.assign(static_cast<size_t>(width) * static_cast<size_t>(height), 0);
    std::unique_ptr<Bitmap> bmp(new Bitmap(width, height, PixelFormat32bppPARGB));
    if (bmp->GetLastStatus() != Ok) return nullptr;
    {
        Graphics g(bmp.get());
        g.Clear(Color(0, 0, 0, 0));
        g.SetSmoothingMode(SmoothingModeAntiAlias);
        g.SetPixelOffsetMode(PixelOffsetModeHighQuality);
        FillRounded(g, x, y, w, h, radius, Color(255, 0, 0, 0));
        g.Flush(FlushIntentionSync);
    }
    Rect rect(0, 0, width, height);
    BitmapData data{};
    if (bmp->LockBits(&rect, ImageLockModeRead, PixelFormat32bppPARGB, &data) != Ok) return nullptr;
    for (int row = 0; row < height; ++row) {
        const uint8_t* src = static_cast<const uint8_t*>(data.Scan0) + row * data.Stride;
        for (int col = 0; col < width; ++col) {
            alpha_out[static_cast<size_t>(row) * static_cast<size_t>(width) + static_cast<size_t>(col)] =
                src[col * 4 + 3];
        }
    }
    bmp->UnlockBits(&data);
    return bmp;
}

void BoxBlurPass(std::vector<uint8_t>& alpha, std::vector<uint8_t>& temp, int w, int h, int radius) {
    if (radius <= 0 || w <= 0 || h <= 0) return;
    const int win = radius * 2 + 1;
    for (int y = 0; y < h; ++y) {
        const int row = y * w;
        int sum = 0;
        for (int k = -radius; k <= radius; ++k) {
            const int xx = std::clamp(k, 0, w - 1);
            sum += alpha[static_cast<size_t>(row + xx)];
        }
        for (int x = 0; x < w; ++x) {
            temp[static_cast<size_t>(row + x)] = static_cast<uint8_t>((sum + win / 2) / win);
            const int add = std::clamp(x + radius + 1, 0, w - 1);
            const int sub = std::clamp(x - radius, 0, w - 1);
            sum += static_cast<int>(alpha[static_cast<size_t>(row + add)]) -
                   static_cast<int>(alpha[static_cast<size_t>(row + sub)]);
        }
    }
    for (int x = 0; x < w; ++x) {
        int sum = 0;
        for (int k = -radius; k <= radius; ++k) {
            const int yy = std::clamp(k, 0, h - 1);
            sum += temp[static_cast<size_t>(yy * w + x)];
        }
        for (int y = 0; y < h; ++y) {
            alpha[static_cast<size_t>(y * w + x)] = static_cast<uint8_t>((sum + win / 2) / win);
            const int add = std::clamp(y + radius + 1, 0, h - 1);
            const int sub = std::clamp(y - radius, 0, h - 1);
            sum += static_cast<int>(temp[static_cast<size_t>(add * w + x)]) -
                   static_cast<int>(temp[static_cast<size_t>(sub * w + x)]);
        }
    }
}

void BlurAlpha(std::vector<uint8_t>& alpha, int w, int h, int radius) {
    if (radius <= 0 || alpha.empty()) return;
    std::vector<uint8_t> temp(alpha.size(), 0);
    for (int pass = 0; pass < 3; ++pass) BoxBlurPass(alpha, temp, w, h, radius);
}

struct ShadowCache {
    std::unique_ptr<Bitmap> bitmap;
    int width = 0;
    int height = 0;
    float scale = 0.0f;
    bool retry = false;
};

void EnsureShadow(ShadowCache& cache, float scale, bool retry_visible) {
    if (cache.bitmap && cache.scale == scale && cache.retry == retry_visible) return;
    const int width = static_cast<int>(std::lround(kCanvasW * scale));
    const int height = static_cast<int>(std::lround(kCanvasH * scale));

    // box-shadow: 0 20px 48px rgba(0, 0, 0, 0.65)
    std::vector<uint8_t> card_alpha;
    std::unique_ptr<Bitmap> mask = BuildMaskBitmap(width, height, kCardX * scale, (kCardY + 20.0f) * scale,
                                                   kCardW * scale, kCardH * scale, 16.0f * scale, card_alpha);
    if (mask) {
        for (uint8_t& value : card_alpha) value = static_cast<uint8_t>((static_cast<int>(value) * 166 + 127) / 255);
        BlurAlpha(card_alpha, width, height, std::max(1, static_cast<int>(std::lround(24.0f * scale))));
    }

    // box-shadow: 0 14px 32px rgba(0, 0, 0, 0.72) on the floating progress pill.
    const float pill_height = retry_visible ? kPillHError : kPillHNormal;
    std::vector<uint8_t> pill_alpha;
    std::unique_ptr<Bitmap> pill_mask = BuildMaskBitmap(width, height, kPillX * scale, (kCardY + kPillTop + 14.0f) * scale,
                                                        kPillW * scale, pill_height * scale, 12.0f * scale, pill_alpha);
    if (pill_mask) {
        for (uint8_t& value : pill_alpha) value = static_cast<uint8_t>((static_cast<int>(value) * 184 + 127) / 255);
        BlurAlpha(pill_alpha, width, height, std::max(1, static_cast<int>(std::lround(16.0f * scale))));
    }

    std::unique_ptr<Bitmap> out(new Bitmap(width, height, PixelFormat32bppPARGB));
    if (out->GetLastStatus() == Ok) {
        Rect rect(0, 0, width, height);
        BitmapData data{};
        if (out->LockBits(&rect, ImageLockModeWrite, PixelFormat32bppPARGB, &data) == Ok) {
            for (int y = 0; y < height; ++y) {
                uint8_t* dst = static_cast<uint8_t*>(data.Scan0) + y * data.Stride;
                for (int x = 0; x < width; ++x) {
                    const size_t index = static_cast<size_t>(y) * static_cast<size_t>(width) + static_cast<size_t>(x);
                    const int a = std::min(255, static_cast<int>(card_alpha[index]) + static_cast<int>(pill_alpha[index]));
                    dst[x * 4 + 0] = 0;
                    dst[x * 4 + 1] = 0;
                    dst[x * 4 + 2] = 0;
                    dst[x * 4 + 3] = static_cast<uint8_t>(a);
                }
            }
            out->UnlockBits(&data);
        }
    }
    cache.bitmap = std::move(out);
    cache.width = width;
    cache.height = height;
    cache.scale = scale;
    cache.retry = retry_visible;
}

struct PaintParams {
    const UiModel* model = nullptr;
    double progress = 0.0;
    double now = 0.0;
    double indeterminate_start = 0.0;
    bool dots_lit = false;
    bool retry_hover = false;
    bool retry_pressed = false;
};

void PaintCard(Graphics& g, const PaintParams& params) {
    const UiModel& model = *params.model;
    const bool error = model.phase == UiPhase::Error;
    const bool completing = model.phase == UiPhase::Completing;

    // Dark shader ring from the 0 0 0 1px box-shadow, then the card surface.
    StrokeRounded(g, kCardX - 0.5f, kCardY - 0.5f, kCardW + 1.0f, kCardH + 1.0f, 16.5f, Color(128, 0, 0, 0), 1.0f);
    GraphicsPath card_path;
    AddRoundRect(card_path, kCardX, kCardY, kCardW, kCardH, 16.0f);
    SolidBrush base(Rgb(kColWindow));
    g.FillPath(&base, &card_path);
    {
        LinearGradientBrush sheen(PointF(kCardX, kCardY), PointF(kCardX + kCardW, kCardY + kCardH),
                                  Color(10, 255, 255, 255), Color(0, 255, 255, 255));
        Color colors[3] = {Color(10, 255, 255, 255), Color(0, 255, 255, 255), Color(0, 255, 255, 255)};
        REAL positions[3] = {0.0f, 0.45f, 1.0f};
        sheen.SetInterpolationColors(colors, positions, 3);
        g.FillPath(&sheen, &card_path);
    }
    StrokeRounded(g, kCardX + 0.5f, kCardY + 0.5f, kCardW - 1.0f, kCardH - 1.0f, 15.5f,
                  Color(20, 255, 255, 255), 1.0f);

    // Minimal dual-dot window controls.
    const Color dot_color = Rgb(params.dots_lit ? kColDotsHover : kColDots);
    SolidBrush dot_brush(dot_color);
    g.FillEllipse(&dot_brush, kCardX + 277.0f, kCardY + 15.0f, 7.0f, 7.0f);
    g.FillEllipse(&dot_brush, kCardX + 290.0f, kCardY + 15.0f, 7.0f, 7.0f);

    // Brand lockup.
    DrawBrandIcon(g, kCardX + 52.0f, kCardY + 25.0f, 40.0f);
    DrawWordmark(g, kCardX + 104.0f, kCardY + 29.0f, 156.0f, 32.0f);

    // Status line.
    Color status_color = Rgb(kColMuted);
    if (error) status_color = Rgb(kColError);
    else if (completing) status_color = Rgb(kColGlow);
    DrawCenteredText(g, model.status, RectF(kCardX + 21.0f, kCardY + 77.0f, 270.0f, 17.0f), status_color, false, 12.0f);

    // Floating progress pill overlapping the bottom edge of the card.
    const float pill_y = kCardY + kPillTop;
    const float pill_h = model.retry_visible ? kPillHError : kPillHNormal;
    Color pill_border = Color(23, 255, 255, 255);
    if (error) pill_border = Color(115, 250, 42, 103);
    else if (completing) pill_border = Color(115, 7, 194, 197);
    FillRounded(g, kPillX, pill_y, kPillW, pill_h, 12.0f, Rgb(kColPill));
    StrokeRounded(g, kPillX + 0.5f, pill_y + 0.5f, kPillW - 1.0f, pill_h - 1.0f, 11.5f, pill_border, 1.0f);

    const double progress = std::clamp(params.progress, 0.0, 100.0);
    const float fill_w = static_cast<float>(kTrackW * progress / 100.0);
    const uint32_t fill_a = error ? kColErrorDark : kColTeal;
    const uint32_t fill_b = error ? kColError : kColGlow;

    // Soft halo around the completed portion.
    if (!model.indeterminate && fill_w > 0.4f) {
        const uint32_t glow_rgb = error ? kColError : kColGlow;
        struct GlowLayer {
            float width;
            BYTE alpha;
        };
        const GlowLayer layers[] = {{14.0f, 24}, {10.0f, 28}, {6.5f, 42}};
        for (const GlowLayer& layer : layers) {
            Pen pen(Rgb(glow_rgb, layer.alpha), layer.width);
            pen.SetStartCap(LineCapRound);
            pen.SetEndCap(LineCapRound);
            g.DrawLine(&pen, kTrackX, kTrackY + 3.0f, kTrackX + fill_w, kTrackY + 3.0f);
        }
    }

    FillRounded(g, kTrackX, kTrackY, kTrackW, kTrackH, 3.0f, Rgb(kColTrack));

    GraphicsPath clip_path;
    AddRoundRect(clip_path, kTrackX, kTrackY, kTrackW, kTrackH, 3.0f);
    const GraphicsState saved = g.Save();
    g.SetClip(&clip_path, CombineModeReplace);
    if (model.indeterminate) {
        double t = std::fmod(params.now - params.indeterminate_start, kIndeterminateDuration);
        if (t < 0.0) t += kIndeterminateDuration;
        t /= kIndeterminateDuration;
        const float bar_w = kTrackW * 0.32f;
        const float x = kTrackX - bar_w + static_cast<float>(t) * (kTrackW + bar_w);
        LinearGradientBrush fill(PointF(x, kTrackY), PointF(x + bar_w, kTrackY), Rgb(kColTeal), Rgb(kColGlow));
        FillRounded(g, x, kTrackY, bar_w, kTrackH, 3.0f, fill);
    } else if (fill_w > 0.05f) {
        LinearGradientBrush fill(PointF(kTrackX, kTrackY), PointF(kTrackX + fill_w, kTrackY), Rgb(fill_a),
                                 Rgb(fill_b));
        FillRounded(g, kTrackX, kTrackY, fill_w, kTrackH, std::min(3.0f, fill_w * 0.5f), fill);
    }
    g.Restore(saved);

    if (model.retry_visible) {
        const RectF button = RetryButtonRect();
        const Color button_color = Rgb((params.retry_hover || params.retry_pressed) ? kColTealHover : kColTeal);
        FillRounded(g, button.X, button.Y, button.Width, button.Height, 6.0f, button_color);
        DrawCenteredText(g, L"Retry", button, Rgb(kColText), true, 12.0f);
    }
}

void ComposeFrame(Bitmap& frame, const ShadowCache& shadow, float scale, const UiModel& model, double progress,
                  double now, double indeterminate_start, bool dots_lit, bool retry_hover, bool retry_pressed,
                  double opacity, double anim_scale, double offset_y_logical) {
    const int width = frame.GetWidth();
    const int height = frame.GetHeight();
    PaintParams params;
    params.model = &model;
    params.progress = progress;
    params.now = now;
    params.indeterminate_start = indeterminate_start;
    params.dots_lit = dots_lit;
    params.retry_hover = retry_hover;
    params.retry_pressed = retry_pressed;

    auto setup = [](Graphics& g) {
        g.SetSmoothingMode(SmoothingModeAntiAlias);
        g.SetPixelOffsetMode(PixelOffsetModeHighQuality);
        g.SetInterpolationMode(InterpolationModeHighQualityBicubic);
        g.SetTextRenderingHint(TextRenderingHintAntiAliasGridFit);
    };

    const bool transforming =
        opacity < 0.999 || std::abs(anim_scale - 1.0) > 0.0001 || std::abs(offset_y_logical) > 0.001;
    Graphics fg(&frame);
    fg.Clear(Color(0, 0, 0, 0));
    setup(fg);

    auto paint_scene = [&](Graphics& g) {
        if (shadow.bitmap) {
            const GraphicsState shadow_state = g.Save();
            g.SetInterpolationMode(InterpolationModeNearestNeighbor);
            g.DrawImage(shadow.bitmap.get(), static_cast<INT>(0), static_cast<INT>(0));
            g.Restore(shadow_state);
        }
        g.ScaleTransform(scale, scale);
        PaintCard(g, params);
    };

    if (!transforming) {
        paint_scene(fg);
        return;
    }

    Bitmap scene(width, height, PixelFormat32bppPARGB);
    {
        Graphics sg(&scene);
        sg.Clear(Color(0, 0, 0, 0));
        setup(sg);
        paint_scene(sg);
    }
    const float center_x = (kCardX + kCardW * 0.5f) * scale;
    const float center_y = (kCardY + kCardH * 0.5f) * scale;
    const float k = static_cast<float>(anim_scale);
    const RectF dest(center_x - center_x * k, center_y - center_y * k + static_cast<float>(offset_y_logical * scale),
                     width * k, height * k);
    ColorMatrix matrix{};
    matrix.m[0][0] = 1.0f;
    matrix.m[1][1] = 1.0f;
    matrix.m[2][2] = 1.0f;
    matrix.m[3][3] = static_cast<float>(std::clamp(opacity, 0.0, 1.0));
    ImageAttributes attributes;
    attributes.SetColorMatrix(&matrix, ColorMatrixFlagsDefault, ColorAdjustTypeBitmap);
    fg.DrawImage(&scene, dest, 0.0f, 0.0f, static_cast<REAL>(width), static_cast<REAL>(height), UnitPixel, &attributes);
}

bool GetPngEncoderClsid(CLSID& clsid) {
    UINT count = 0;
    UINT size = 0;
    if (GetImageEncodersSize(&count, &size) != Ok || size == 0) return false;
    std::vector<uint8_t> buffer(size);
    ImageCodecInfo* infos = reinterpret_cast<ImageCodecInfo*>(buffer.data());
    if (GetImageEncoders(count, size, infos) != Ok) return false;
    for (UINT i = 0; i < count; ++i) {
        if (infos[i].MimeType != nullptr && std::wcscmp(infos[i].MimeType, L"image/png") == 0) {
            clsid = infos[i].Clsid;
            return true;
        }
    }
    return false;
}

}  // namespace

bool InitializeGraphics(std::wstring& error) {
    if (g_gdiplus_ready) return true;
    GdiplusStartupInput input;
    const Status status = GdiplusStartup(&g_gdiplus_token, &input, nullptr);
    if (status != Ok) {
        error = L"GDI+ initialization failed";
        return false;
    }
    g_gdiplus_ready = true;
    return true;
}

void ShutdownGraphics() {
    if (!g_gdiplus_ready) return;
    GdiplusShutdown(g_gdiplus_token);
    g_gdiplus_token = 0;
    g_gdiplus_ready = false;
}

bool RenderSnapshot(const UiModel& model, int scale_percent, const std::wstring& png_path, std::wstring& error) {
    if (!g_gdiplus_ready) {
        error = L"graphics not initialized";
        return false;
    }
    const float scale = static_cast<float>(std::max(50, std::min(scale_percent, 400))) / 100.0f;
    const int width = static_cast<int>(std::lround(kCanvasW * scale));
    const int height = static_cast<int>(std::lround(kCanvasH * scale));
    ShadowCache shadow;
    EnsureShadow(shadow, scale, model.retry_visible);
    Bitmap frame(width, height, PixelFormat32bppPARGB);
    if (frame.GetLastStatus() != Ok) {
        error = L"failed to allocate snapshot bitmap";
        return false;
    }
    const double now = 0.0;
    const double indeterminate_start = model.indeterminate ? -0.35 * kIndeterminateDuration : 0.0;
    ComposeFrame(frame, shadow, scale, model, model.target_progress, now, indeterminate_start, false, false, false,
                 1.0, 1.0, 0.0);

    CLSID png_clsid{};
    if (!GetPngEncoderClsid(png_clsid)) {
        error = L"PNG encoder not available";
        return false;
    }
    const std::wstring dir = util::DirName(util::FullPath(png_path));
    if (!dir.empty() && !util::EnsureDirectory(dir)) {
        error = L"failed to create snapshot directory";
        return false;
    }
    if (frame.Save(png_path.c_str(), &png_clsid, nullptr) != Ok) {
        error = L"failed to save snapshot PNG";
        return false;
    }
    return true;
}

struct LauncherWindow::Impl {
    static constexpr UINT_PTR kTimerId = 1;
    static constexpr UINT kTimerIntervalMs = 16;

    HINSTANCE instance = nullptr;
    HWND hwnd = nullptr;
    float dpi_scale = 1.0f;
    int canvas_w = 0;
    int canvas_h = 0;

    UiModel model;
    ShadowCache shadow;

    LauncherWindow::Callback tick_callback;
    LauncherWindow::Callback retry_callback;
    LauncherWindow::Callback close_callback;
    LauncherWindow::Callback dismiss_callback;

    bool shown = false;
    double shown_at = 0.0;
    bool entrance_active = false;
    bool dismissing = false;
    double dismiss_start = 0.0;

    double progress_current = 0.0;
    double progress_from = 0.0;
    double progress_to = 0.0;
    double progress_start = 0.0;
    bool progress_animating = false;
    double indeterminate_start = 0.0;

    bool dots_lit = false;
    bool retry_hover = false;
    bool retry_pressed = false;
    bool close_dot_hover = false;
    bool close_dot_pressed = false;
    bool tracking_mouse = false;
    bool dirty = true;
    bool in_timer = false;
    bool in_mouse = false;

    HDC mem_dc = nullptr;
    HBITMAP dib = nullptr;
    HGDIOBJ old_dib = nullptr;
    void* dib_bits = nullptr;
    int dib_width = 0;
    int dib_height = 0;

    static LRESULT CALLBACK WndProc(HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam) {
        Impl* self = reinterpret_cast<Impl*>(GetWindowLongPtrW(hwnd, GWLP_USERDATA));
        if (msg == WM_NCCREATE) {
            auto* create = reinterpret_cast<CREATESTRUCTW*>(lparam);
            self = static_cast<Impl*>(create->lpCreateParams);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, reinterpret_cast<LONG_PTR>(self));
            if (self != nullptr) self->hwnd = hwnd;
        }
        if (self == nullptr) return DefWindowProcW(hwnd, msg, wparam, lparam);

        switch (msg) {
            case WM_CREATE:
                SetTimer(hwnd, kTimerId, kTimerIntervalMs, nullptr);
                return 0;
            case WM_ERASEBKGND:
                return 1;
            case WM_PAINT: {
                PAINTSTRUCT ps{};
                BeginPaint(hwnd, &ps);
                EndPaint(hwnd, &ps);
                return 0;
            }
            case WM_TIMER:
                if (wparam == kTimerId) self->OnTimer();
                return 0;
            case WM_NCHITTEST:
                return self->OnHitTest(lparam);
            case WM_MOUSEMOVE:
                self->OnMouseMove(lparam);
                return 0;
            case WM_MOUSELEAVE:
                self->tracking_mouse = false;
                if (self->dots_lit || self->retry_hover || self->close_dot_hover || self->retry_pressed ||
                    self->close_dot_pressed) {
                    self->dots_lit = false;
                    self->retry_hover = false;
                    self->close_dot_hover = false;
                    self->retry_pressed = false;
                    self->close_dot_pressed = false;
                    self->dirty = true;
                }
                return 0;
            case WM_LBUTTONDOWN:
                self->OnLButtonDown(lparam);
                return 0;
            case WM_LBUTTONUP:
                self->OnLButtonUp(lparam);
                return 0;
            case WM_SETCURSOR:
                if (LOWORD(lparam) == HTCLIENT) {
                    const bool hand = self->retry_hover || self->close_dot_hover;
                    SetCursor(LoadCursorW(nullptr, hand ? IDC_HAND : IDC_ARROW));
                    return TRUE;
                }
                break;
            case WM_KEYDOWN:
                if (wparam == VK_ESCAPE) {
                    self->RequestUserClose();
                    return 0;
                }
                if (wparam == VK_RETURN && self->model.phase == UiPhase::Error && self->model.retry_visible &&
                    !self->dismissing) {
                    if (self->retry_callback) {
                        auto callback = self->retry_callback;
                        callback();
                    }
                    return 0;
                }
                break;
            case WM_CLOSE:
                self->RequestUserClose();
                return 0;
            case WM_DESTROY:
                KillTimer(hwnd, kTimerId);
                PostQuitMessage(0);
                return 0;
            case WM_NCDESTROY:
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                self->hwnd = nullptr;
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            default:
                break;
        }
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    void EnsureDib() {
        if (mem_dc != nullptr && dib != nullptr && dib_width == canvas_w && dib_height == canvas_h) return;
        if (mem_dc != nullptr) {
            if (old_dib != nullptr) SelectObject(mem_dc, old_dib);
            if (dib != nullptr) DeleteObject(dib);
            DeleteDC(mem_dc);
            mem_dc = nullptr;
            dib = nullptr;
            old_dib = nullptr;
            dib_bits = nullptr;
        }
        HDC screen = GetDC(nullptr);
        mem_dc = CreateCompatibleDC(screen);
        ReleaseDC(nullptr, screen);
        BITMAPINFO info{};
        info.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
        info.bmiHeader.biWidth = canvas_w;
        info.bmiHeader.biHeight = -canvas_h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        dib = CreateDIBSection(mem_dc, &info, DIB_RGB_COLORS, &dib_bits, nullptr, 0);
        if (dib != nullptr) old_dib = SelectObject(mem_dc, dib);
        dib_width = canvas_w;
        dib_height = canvas_h;
    }

    void RenderFrame(double now) {
        if (hwnd == nullptr || canvas_w <= 0 || canvas_h <= 0) return;
        EnsureShadow(shadow, dpi_scale, model.retry_visible);
        Bitmap frame(canvas_w, canvas_h, PixelFormat32bppPARGB);
        if (frame.GetLastStatus() != Ok) return;

        double opacity = 1.0;
        double anim_scale = 1.0;
        double offset_y = 0.0;
        if (dismissing) {
            const double t = Clamp01((now - dismiss_start) / kDismissDuration);
            const double p = EaseCurve(t);
            opacity = 1.0 - p;
            anim_scale = 1.0 - 0.05 * p;
            offset_y = -8.0 * p;
        } else if (shown) {
            const double t = Clamp01((now - shown_at) / kEnterDuration);
            const double p = EaseCurve(t);
            opacity = p;
            anim_scale = 0.96 + 0.04 * p;
            offset_y = 10.0 * (1.0 - p);
        }

        ComposeFrame(frame, shadow, dpi_scale, model, progress_current, now, indeterminate_start, dots_lit,
                     retry_hover && model.retry_visible, retry_pressed, opacity, anim_scale, offset_y);

        EnsureDib();
        if (mem_dc == nullptr || dib_bits == nullptr) return;
        Rect rect(0, 0, canvas_w, canvas_h);
        BitmapData data{};
        if (frame.LockBits(&rect, ImageLockModeRead, PixelFormat32bppPARGB, &data) == Ok) {
            const int row_bytes = canvas_w * 4;
            for (int y = 0; y < canvas_h; ++y) {
                std::memcpy(static_cast<uint8_t*>(dib_bits) + y * row_bytes,
                            static_cast<const uint8_t*>(data.Scan0) + y * data.Stride, static_cast<size_t>(row_bytes));
            }
            frame.UnlockBits(&data);
        }
        GdiFlush();
        POINT src{0, 0};
        BLENDFUNCTION blend{};
        blend.BlendOp = AC_SRC_OVER;
        blend.BlendFlags = 0;
        blend.SourceConstantAlpha = 255;
        blend.AlphaFormat = AC_SRC_ALPHA;
        RECT window_rect{};
        GetWindowRect(hwnd, &window_rect);
        POINT dst{window_rect.left, window_rect.top};
        SIZE size{canvas_w, canvas_h};
        UpdateLayeredWindow(hwnd, nullptr, &dst, &size, mem_dc, &src, 0, &blend, ULW_ALPHA);
        dirty = false;
    }

    void OnTimer() {
        if (in_timer || hwnd == nullptr) return;
        in_timer = true;
        struct Guard {
            bool& flag;
            ~Guard() { flag = false; }
        } guard{in_timer};

        if (!dismissing && tick_callback) {
            auto callback = tick_callback;
            callback();
        }
        const double now = NowSeconds();
        if (progress_animating) {
            const double t = (now - progress_start) / kProgressDuration;
            if (t >= 1.0) {
                progress_current = progress_to;
                progress_animating = false;
                dirty = true;
            } else {
                progress_current = progress_from + (progress_to - progress_from) * EaseCurve(t);
            }
        }
        const bool entrance_now = shown && !dismissing && (now - shown_at) < kEnterDuration;
        if (entrance_active && !entrance_now) dirty = true;
        entrance_active = entrance_now;

        if (dismissing) {
            if (now - dismiss_start >= kDismissDuration) {
                RenderFrame(now);
                FinishDismiss();
                return;
            }
            RenderFrame(now);
            return;
        }
        if (dirty || progress_animating || entrance_now || (model.indeterminate && shown) ||
            (retry_pressed && model.retry_visible)) {
            RenderFrame(now);
        }
    }

    void FinishDismiss() {
        auto callback = std::move(dismiss_callback);
        dismiss_callback = nullptr;
        dismissing = false;
        if (callback) callback();
        if (hwnd != nullptr) DestroyWindow(hwnd);
    }

    void RequestUserClose() {
        if (dismissing || !model.closable) return;
        if (close_callback) {
            auto callback = close_callback;
            callback();
        } else {
            StartDismiss(nullptr);
        }
    }

    void StartDismiss(LauncherWindow::Callback on_finished) {
        if (dismissing || hwnd == nullptr) return;
        dismissing = true;
        dismiss_start = NowSeconds();
        dismiss_callback = std::move(on_finished);
        dirty = true;
    }

    bool HitVisual(float x, float y) const {
        const float pill_h = model.retry_visible ? kPillHError : kPillHNormal;
        return PointInRect(RectF(kCardX, kCardY, kCardW, kCardH), x, y) ||
               PointInRect(RectF(kPillX, kCardY + kPillTop, kPillW, pill_h), x, y);
    }

    bool HitRetry(float x, float y) const {
        return model.retry_visible && PointInRect(RetryButtonRect(), x, y);
    }

    bool HitCloseDot(float x, float y) const {
        return model.closable && PointInRect(CloseDotHitRect(), x, y);
    }

    void ClientLogicalFromLParam(LPARAM lparam, float& x, float& y) const {
        x = static_cast<float>(GET_X_LPARAM(lparam)) / dpi_scale;
        y = static_cast<float>(GET_Y_LPARAM(lparam)) / dpi_scale;
    }

    LRESULT OnHitTest(LPARAM lparam) {
        POINT screen{GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam)};
        POINT client = screen;
        ScreenToClient(hwnd, &client);
        const float x = static_cast<float>(client.x) / dpi_scale;
        const float y = static_cast<float>(client.y) / dpi_scale;
        if (dismissing) return HTTRANSPARENT;
        return HitVisual(x, y) ? HTCLIENT : HTTRANSPARENT;
    }

    void OnMouseMove(LPARAM lparam) {
        if (in_mouse || dismissing) return;
        in_mouse = true;
        struct Guard {
            bool& flag;
            ~Guard() { flag = false; }
        } guard{in_mouse};
        float x = 0.0f;
        float y = 0.0f;
        ClientLogicalFromLParam(lparam, x, y);

        const bool new_dots = HitVisual(x, y);
        const bool new_retry = HitRetry(x, y);
        const bool new_close = HitCloseDot(x, y);
        if (new_dots != dots_lit || new_retry != retry_hover || new_close != close_dot_hover) {
            dots_lit = new_dots;
            retry_hover = new_retry;
            close_dot_hover = new_close;
            dirty = true;
        }
        if (!tracking_mouse) {
            TRACKMOUSEEVENT track{};
            track.cbSize = sizeof(track);
            track.dwFlags = TME_LEAVE;
            track.hwndTrack = hwnd;
            if (TrackMouseEvent(&track)) tracking_mouse = true;
        }
    }

    void OnLButtonDown(LPARAM lparam) {
        if (dismissing) return;
        float x = 0.0f;
        float y = 0.0f;
        ClientLogicalFromLParam(lparam, x, y);
        if (HitRetry(x, y)) {
            retry_pressed = true;
            SetCapture(hwnd);
            dirty = true;
            return;
        }
        if (HitCloseDot(x, y)) {
            close_dot_pressed = true;
            SetCapture(hwnd);
            return;
        }
        if (HitVisual(x, y)) {
            ReleaseCapture();
            SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION, 0);
        }
    }

    void OnLButtonUp(LPARAM lparam) {
        float x = 0.0f;
        float y = 0.0f;
        ClientLogicalFromLParam(lparam, x, y);
        if (retry_pressed) {
            retry_pressed = false;
            if (GetCapture() == hwnd) ReleaseCapture();
            dirty = true;
            if (HitRetry(x, y) && retry_callback) {
                auto callback = retry_callback;
                callback();
            }
            return;
        }
        if (close_dot_pressed) {
            close_dot_pressed = false;
            if (GetCapture() == hwnd) ReleaseCapture();
            if (HitCloseDot(x, y)) RequestUserClose();
        }
    }

    void ApplyModel(const UiModel& next) {
        const bool was_indeterminate = model.indeterminate;
        const bool phase_changed = next.phase != model.phase;
        const double previous_target = model.target_progress;

        if (next.phase == UiPhase::Checking && (phase_changed || !was_indeterminate)) {
            progress_current = 0.0;
            progress_from = 0.0;
            progress_to = 0.0;
            progress_animating = false;
            indeterminate_start = NowSeconds();
        } else if (next.indeterminate && !was_indeterminate) {
            indeterminate_start = NowSeconds();
        } else if (std::abs(next.target_progress - previous_target) > 0.001) {
            progress_from = progress_current;
            progress_to = std::clamp(next.target_progress, 0.0, 100.0);
            progress_start = NowSeconds();
            progress_animating = true;
        }

        const bool retry_changed = next.retry_visible != model.retry_visible;
        model = next;
        if (retry_changed) shadow.bitmap.reset();
        dirty = true;
    }

    void DestroyResources() {
        if (mem_dc != nullptr) {
            if (old_dib != nullptr) SelectObject(mem_dc, old_dib);
            if (dib != nullptr) DeleteObject(dib);
            DeleteDC(mem_dc);
            mem_dc = nullptr;
            dib = nullptr;
            old_dib = nullptr;
            dib_bits = nullptr;
        }
        shadow.bitmap.reset();
    }

    static bool RegisterWindowClass(HINSTANCE instance, const wchar_t* class_name) {
        static bool registered = false;
        if (registered) return true;
        WNDCLASSEXW wc{};
        wc.cbSize = sizeof(wc);
        wc.lpfnWndProc = &Impl::WndProc;
        wc.hInstance = instance;
        wc.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        wc.lpszClassName = class_name;
        if (RegisterClassExW(&wc) == 0) {
            if (GetLastError() == ERROR_CLASS_ALREADY_EXISTS) {
                registered = true;
                return true;
            }
            return false;
        }
        registered = true;
        return true;
    }
};

namespace {

constexpr wchar_t kWindowClass[] = L"SpindleLauncherWindow";

float QueryDpiScale(HWND hwnd) {
    using GetDpiForWindowFn = UINT(WINAPI*)(HWND);
    static GetDpiForWindowFn get_dpi = reinterpret_cast<GetDpiForWindowFn>(
        reinterpret_cast<void*>(GetProcAddress(GetModuleHandleW(L"user32.dll"), "GetDpiForWindow")));
    UINT dpi = 0;
    if (get_dpi != nullptr && hwnd != nullptr) dpi = get_dpi(hwnd);
    if (dpi == 0) {
        HDC dc = GetDC(nullptr);
        dpi = static_cast<UINT>(GetDeviceCaps(dc, LOGPIXELSX));
        ReleaseDC(nullptr, dc);
    }
    if (dpi == 0) dpi = 96;
    return static_cast<float>(dpi) / 96.0f;
}

}  // namespace

LauncherWindow::LauncherWindow() = default;

LauncherWindow::~LauncherWindow() {
    Destroy();
}

bool LauncherWindow::Create(HINSTANCE instance, std::wstring& error) {
    if (impl_ && impl_->hwnd != nullptr) return true;
    if (!Impl::RegisterWindowClass(instance, kWindowClass)) {
        error = L"failed to register launcher window class";
        return false;
    }
    impl_ = std::make_unique<Impl>();
    impl_->instance = instance;
    impl_->hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST, kWindowClass, L"Spindle Injector",
                                  WS_POPUP, 0, 0, static_cast<int>(kCanvasW), static_cast<int>(kCanvasH), nullptr,
                                  nullptr, instance, impl_.get());
    if (impl_->hwnd == nullptr) {
        error = L"failed to create launcher window";
        impl_.reset();
        return false;
    }
    impl_->dpi_scale = QueryDpiScale(impl_->hwnd);
    impl_->canvas_w = static_cast<int>(std::lround(kCanvasW * impl_->dpi_scale));
    impl_->canvas_h = static_cast<int>(std::lround(kCanvasH * impl_->dpi_scale));
    SetWindowPos(impl_->hwnd, HWND_TOP, 0, 0, impl_->canvas_w, impl_->canvas_h,
                 SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    EnsureShadow(impl_->shadow, impl_->dpi_scale, impl_->model.retry_visible);
    return true;
}

void LauncherWindow::Destroy() {
    if (!impl_) return;
    if (impl_->hwnd != nullptr && IsWindow(impl_->hwnd)) {
        DestroyWindow(impl_->hwnd);
    }
    impl_->DestroyResources();
    impl_.reset();
}

void LauncherWindow::SetTickCallback(Callback callback) {
    if (impl_) impl_->tick_callback = std::move(callback);
}

void LauncherWindow::SetRetryCallback(Callback callback) {
    if (impl_) impl_->retry_callback = std::move(callback);
}

void LauncherWindow::SetCloseCallback(Callback callback) {
    if (impl_) impl_->close_callback = std::move(callback);
}

void LauncherWindow::ShowCentered() {
    if (!impl_ || impl_->hwnd == nullptr) return;
    impl_->shown = true;
    impl_->shown_at = NowSeconds();
    impl_->entrance_active = true;
    impl_->dirty = true;
    if (impl_->model.indeterminate) impl_->indeterminate_start = impl_->shown_at;

    RECT work{};
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &work, 0);
    if (work.right <= work.left || work.bottom <= work.top) {
        work.left = 0;
        work.top = 0;
        work.right = GetSystemMetrics(SM_CXSCREEN);
        work.bottom = GetSystemMetrics(SM_CYSCREEN);
    }
    const int x = work.left + ((work.right - work.left) - impl_->canvas_w) / 2;
    const int y = work.top + ((work.bottom - work.top) - impl_->canvas_h) / 2;
    SetWindowPos(impl_->hwnd, HWND_TOPMOST, x, y, impl_->canvas_w, impl_->canvas_h, SWP_NOACTIVATE);
    impl_->RenderFrame(impl_->shown_at);
    ShowWindow(impl_->hwnd, SW_SHOWNORMAL);
    SetWindowPos(impl_->hwnd, HWND_TOPMOST, 0, 0, 0, 0,
                 SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    SetForegroundWindow(impl_->hwnd);
    SetFocus(impl_->hwnd);
}

void LauncherWindow::UpdateModel(const UiModel& model) {
    if (impl_) impl_->ApplyModel(model);
}

void LauncherWindow::StartDismiss(Callback on_finished) {
    if (impl_) impl_->StartDismiss(std::move(on_finished));
}

bool LauncherWindow::IsDismissing() const {
    return impl_ && impl_->dismissing;
}

bool LauncherWindow::IsShown() const {
    return impl_ && impl_->shown;
}

HWND LauncherWindow::hwnd() const {
    return impl_ ? impl_->hwnd : nullptr;
}

}  // namespace spindle::launcher
