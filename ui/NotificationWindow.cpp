#include "pch.h"
#include "NotificationWindow.h"
#include "Diagnostics.h"
#include "CommandLine.h"
#include <winrt/Microsoft.UI.Xaml.Automation.Peers.h>
#include <winrt/Microsoft.UI.Xaml.Hosting.h>
#include <winrt/Windows.Foundation.Numerics.h>
#include <winrt/Windows.System.Threading.h>
#include <cstdio>
#include <limits>
#include <cerrno>
#include <cmath>
#include <memory>
#include <type_traits>
using namespace winrt;
using namespace Microsoft::UI::Xaml;
using namespace Microsoft::UI::Xaml::Controls;
using namespace Microsoft::UI::Windowing;
using namespace std::chrono;

namespace
{
constexpr float popupWidth = 320.f, minimumHeight = 80.f;
constexpr int enterDurationMs = 280, enterStaggerMs = 110;
constexpr int exitDurationMs = 180, exitStaggerMs = 80;

RECT NotificationWorkArea(MONITORINFO const &monitor)
{
    auto work = monitor.rcWork;
    auto const &screen = monitor.rcMonitor;
    // An auto-hidden bar may still slide over the work area when revealed.
    for (auto edge : {ABE_LEFT, ABE_TOP, ABE_RIGHT, ABE_BOTTOM})
    {
        APPBARDATA bar{};
        bar.cbSize = static_cast<DWORD>(sizeof(bar));
        bar.uEdge = edge;
        bar.rc = screen;
        // SHAppBarMessage returns the appbar window as an opaque handle value.
        const auto hwnd = reinterpret_cast<HWND>( // NOLINT(performance-no-int-to-ptr): AppBar
                                                  // returns a handle value.
            SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &bar));
        RECT bounds{};
        if (!hwnd || !GetWindowRect(hwnd, &bounds))
            continue;
        const auto width = bounds.right - bounds.left;
        const auto height = bounds.bottom - bounds.top;
        switch (edge)
        {
        case ABE_LEFT:
            work.left = std::max(work.left, screen.left + width);
            break;
        case ABE_TOP:
            work.top = std::max(work.top, screen.top + height);
            break;
        case ABE_RIGHT:
            work.right = std::min(work.right, screen.right - width);
            break;
        case ABE_BOTTOM:
            work.bottom = std::min(work.bottom, screen.bottom - height);
            break;
        default:
            break;
        }
    }
    return work;
}
} // namespace

// DWM clearing/transparent brush pattern adapted from WinUIEx (MIT).
// See vendor/WINUIEX-MIT.txt and THIRD_PARTY_NOTICES.md.
void NotificationWindow::ConfigureTransparency()
{
    const MARGINS margins{};
    check_hresult(DwmExtendFrameIntoClientArea(hwnd, &margins));
    const std::unique_ptr<std::remove_pointer_t<HRGN>, decltype(&DeleteObject)> region{
        CreateRectRgn(-2, -2, -1, -1), DeleteObject};
    if (!region)
        throw hresult_error(HRESULT_FROM_WIN32(GetLastError()));
    DWM_BLURBEHIND blur{DWM_BB_ENABLE | DWM_BB_BLURREGION, TRUE, region.get(), FALSE};
    check_hresult(DwmEnableBlurBehindWindow(hwnd, &blur));
}

void NotificationWindow::UpdateAppearance()
{
    HIGHCONTRASTW contrast{};
    contrast.cbSize = static_cast<DWORD>(sizeof(contrast));
    const bool highContrast =
        !SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof(contrast), &contrast, 0) ||
        (contrast.dwFlags & HCF_HIGHCONTRASTON) != 0;
    const bool transparent = !highContrast && effectSettings.AdvancedEffectsEnabled();
    effectiveTransparency = transparent ? transparencyPercent : 0;
    const auto alpha = static_cast<uint8_t>((255 * (100 - effectiveTransparency) + 50) / 100);
    const auto systemColor = [](int index) {
        const auto value = GetSysColor(index);
        return Windows::UI::Color{255, GetRValue(value), GetGValue(value), GetBValue(value)};
    };
    const auto surface =
        highContrast ? systemColor(COLOR_WINDOW) : Windows::UI::Color{255, 16, 16, 16};
    auto background = surface;
    background.A = alpha;
    backgroundBrush.Color(background);
    accentBrush.Color(highContrast ? systemColor(COLOR_HIGHLIGHT)
                                   : Windows::UI::Color{alpha, 15, 108, 189});
    foregroundBrush.Color(highContrast ? systemColor(COLOR_WINDOWTEXT)
                                       : Windows::UI::Color{255, 245, 245, 245});
    if (iconBackingBrush)
        iconBackingBrush.Color(surface);
    deviceIcon.UpdateContrast(highContrast, foregroundBrush.Color());
}

Window NotificationWindow::Show(std::vector<std::wstring> const &arguments)
{
    std::wstring title = L"PowerDock", body, position = L"top-right";
    std::wstring_view encodedIcon, deviceType;
    bool primary = false, numberedIcon = false;
    for (size_t i = 1; i < arguments.size(); ++i)
    {
        auto const &arg = arguments[i];
        if (arg == L"--title" && i + 1 < arguments.size())
            title = arguments[++i];
        else if (arg == L"--body" && i + 1 < arguments.size())
            body = arguments[++i];
        else if (arg == L"--device-icon" && i + 1 < arguments.size())
            encodedIcon = arguments[++i];
        else if (arg == L"--device-type" && i + 1 < arguments.size())
            deviceType = std::wstring_view{arguments[++i]}.substr(0, 64);
        else if (arg == L"--numbered-device-icon")
            numberedIcon = true;
        else if (arg == L"--host" && i + 1 < arguments.size())
        {
            if (unsigned long long value = 0; ::TryParseUnsigned(arguments[++i].c_str(), value))
                // HWND is an opaque handle delivered as a decimal string by the host.
                // NOLINTNEXTLINE(performance-no-int-to-ptr): Win32 passes handles as integers.
                host = reinterpret_cast<HWND>(static_cast<uintptr_t>(value));
        }
        else if (arg == L"--parent" && i + 1 < arguments.size())
        {
            if (unsigned long long value = 0; ::TryParseUnsigned(arguments[++i].c_str(), value) &&
                                              value <= std::numeric_limits<DWORD>::max())
                parent = static_cast<DWORD>(value);
        }
        else if (arg == L"--reduce-motion")
            reduced = true;
        else if (arg == L"--smoke-test")
            smoke = true;
        else if (arg == L"--sound")
            sound = true;
        else if (arg == L"--position" && i + 1 < arguments.size())
            position = arguments[++i];
        else if (arg == L"--duration" && i + 1 < arguments.size())
            duration = std::clamp(wcstoul(arguments[++i].c_str(), nullptr, 10), 2ul, 30ul);
        else if (arg == L"--transparency")
        {
            if (i + 1 >= arguments.size())
                throw hresult_invalid_argument(L"Missing background transparency");
            const auto &value = arguments[++i];
            wchar_t *end = nullptr;
            errno = 0;
            const auto parsed = wcstoul(value.c_str(), &end, 10);
            if (errno == ERANGE || end == value.c_str() || !end || *end != L'\0' || parsed > 100)
                throw hresult_invalid_argument(
                    L"Background transparency must be between 0 and 100");
            transparencyPercent = parsed;
        }
        else if (arg == L"--primary-monitor")
            primary = true;
        else if (arg == L"--motion-probe")
            motionProbe = true;
    }
    title.resize(std::min(title.size(), size_t{128}));
    motionProbe = motionProbe && !host && !smoke;
    body.resize(std::min(body.size(), size_t{512}));
    BOOL animations = TRUE;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &animations, 0);
    reduced |= !animations;
    effectSettings = Windows::UI::ViewManagement::UISettings{};
    backgroundBrush = Media::SolidColorBrush{};
    foregroundBrush = Media::SolidColorBrush{};
    accentBrush = Media::SolidColorBrush{};
    window = Window{};
    window.Title(L"PowerDock notification");
    auto presenter = OverlappedPresenter::CreateForContextMenu();
    presenter.SetBorderAndTitleBar(false, false);
    presenter.IsAlwaysOnTop(true);
    window.AppWindow().SetPresenter(presenter);
    window.AppWindow().IsShownInSwitchers(motionProbe);
    window.as<IWindowNative>()->get_WindowHandle(&hwnd);
    const auto style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE,
                      motionProbe
                          ? (style | WS_EX_NOACTIVATE | WS_EX_APPWINDOW) & ~WS_EX_TOOLWINDOW
                          : (style | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT) &
                                ~WS_EX_APPWINDOW);
    SetWindowSubclass(hwnd, Subclass, 1, reinterpret_cast<DWORD_PTR>(this));
    const auto corner = DWMWCP_DONOTROUND;
    const auto border = DWMWA_COLOR_NONE;
    const BOOL disableSystemMotion = TRUE;
    DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner, sizeof(corner));
    DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border, sizeof(border));
    DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, &disableSystemMotion,
                          sizeof(disableSystemMotion));
    window.DispatcherQueue().EnsureSystemDispatcherQueue();
    backdropCompositor = Windows::UI::Composition::Compositor{};
    transparentBackdrop = backdropCompositor.CreateColorBrush({0, 0, 0, 0});
    window.as<Microsoft::UI::Composition::ICompositionSupportsSystemBackdrop>().SystemBackdrop(
        transparentBackdrop);
    ConfigureTransparency();

    const bool left = position == L"top-left" || position == L"bottom-left";
    const bool bottom = position == L"bottom-left" || position == L"bottom-right";
    viewport = Grid{};
    viewport.IsHitTestVisible(false);
    viewport.RequestedTheme(ElementTheme::Dark);
    viewport.UseLayoutRounding(true);
    backplate = Border{};
    backplate.Background(accentBrush);
    backplate.CornerRadius({0, 0, 0, 0});
    viewport.Children().Append(backplate);
    face = Border{};
    face.CornerRadius({0, 0, 0, 0});
    face.Background(backgroundBrush);
    face.BorderBrush(accentBrush);
    face.BorderThickness(left ? Thickness{0, 0, 4, 0} : Thickness{4, 0, 0, 0});
    face.MinHeight(minimumHeight);
    Grid content;
    content.Padding({16, 12, 16, 12});
    content.ColumnSpacing(12);
    ColumnDefinition iconColumn;
    iconColumn.Width({30, GridUnitType::Pixel});
    content.ColumnDefinitions().Append(iconColumn);
    content.ColumnDefinitions().Append(ColumnDefinition{});
    const auto icon = deviceIcon.Create(encodedIcon, deviceType, foregroundBrush);
    if (smoke && !encodedIcon.empty() && !icon.try_as<Image>())
    {
        std::fputs("Notification device icon failed to load\n", stderr);
        Close(false);
    }
    if (numberedIcon && icon.try_as<Image>())
    {
        // The number is cut out of the battery badge. Give it a solid surface even
        // when the popup reveals everything behind it.
        Border backing;
        backing.Height(30);
        backing.HorizontalAlignment(HorizontalAlignment::Stretch);
        backing.VerticalAlignment(VerticalAlignment::Center);
        backing.CornerRadius({4, 4, 4, 4});
        iconBackingBrush = Media::SolidColorBrush{};
        backing.Background(iconBackingBrush);
        backing.Child(icon);
        content.Children().Append(backing);
    }
    else
    {
        content.Children().Append(icon);
    }
    UpdateAppearance();
    StackPanel text;
    text.Spacing(4);
    text.VerticalAlignment(VerticalAlignment::Center);
    Grid::SetColumn(text, 1);
    TextBlock heading;
    heading.Text(title);
    heading.FontSize(15);
    heading.FontWeight(Windows::UI::Text::FontWeights::SemiBold());
    heading.MaxLines(2);
    heading.TextTrimming(TextTrimming::CharacterEllipsis);
    heading.Foreground(foregroundBrush);
    heading.TextWrapping(TextWrapping::Wrap);
    text.Children().Append(heading);
    TextBlock detail;
    detail.Text(body);
    detail.FontSize(13);
    detail.Foreground(foregroundBrush);
    detail.TextWrapping(TextWrapping::Wrap);
    detail.MaxLines(4);
    detail.TextTrimming(TextTrimming::CharacterEllipsis);
    text.Children().Append(detail);
    content.Children().Append(text);
    face.Child(content);
    viewport.Children().Append(face);
    Automation::AutomationProperties::SetName(viewport, hstring{title} + L" " + hstring{body});
    window.Content(viewport);
    if (smoke && !deviceType.empty())
    {
        const auto peer =
            Automation::Peers::FrameworkElementAutomationPeer::CreatePeerForElement(icon);
        if (!peer || !peer.IsContentElement() || peer.GetName() != hstring{deviceType})
        {
            std::fputs("Notification device type is missing from UI Automation\n", stderr);
            Close(false);
        }
    }

    MONITORINFO monitor{};
    monitor.cbSize = static_cast<DWORD>(sizeof(monitor));
    if (!GetMonitorInfoW(primary
                             ? MonitorFromPoint({0, 0}, MONITOR_DEFAULTTOPRIMARY)
                             : MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST),
                         &monitor))
        throw hresult_error(HRESULT_FROM_WIN32(GetLastError()));
    const auto work = NotificationWorkArea(monitor);
    const auto availableHeight = work.bottom - work.top;
    if (work.right <= work.left || availableHeight <= 0)
        throw hresult_error(E_FAIL, L"The notification monitor has no usable work area");
    SetWindowPos(hwnd, nullptr, work.left, work.top, 0, 0,
                 SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    const double scale = GetDpiForWindow(hwnd) / 96.;
    const auto width = std::min(static_cast<LONG>(popupWidth * scale), work.right - work.left);
    const auto logicalWidth = static_cast<float>(width / scale);
    viewport.Measure({logicalWidth, std::numeric_limits<float>::infinity()});
    const auto height = std::clamp(viewport.DesiredSize().Height, minimumHeight, 400.f);
    const auto physicalHeight =
        std::min(static_cast<LONG>(std::ceil(height * scale)), availableHeight);
    const auto verticalMargin = std::min(std::lround(16 * scale), availableHeight - physicalHeight);
    Media::RectangleGeometry clip;
    clip.Rect({0, 0, logicalWidth, std::min(height, static_cast<float>(physicalHeight / scale))});
    viewport.Clip(clip);
    offscreen = (left ? -1.f : 1.f) * (logicalWidth + 2);
    Hosting::ElementCompositionPreview::SetIsTranslationEnabled(backplate, true);
    Hosting::ElementCompositionPreview::SetIsTranslationEnabled(face, true);
    backVisual = Hosting::ElementCompositionPreview::GetElementVisual(backplate);
    faceVisual = Hosting::ElementCompositionPreview::GetElementVisual(face);
    const auto compositor = backVisual.Compositor();
    revealClip = compositor.CreateInsetClip();
    backVisual.Clip(revealClip);
    // Crop the accent plate at the moving face edge: translucent backgrounds
    // stay disjoint instead of stacking alpha during the wipe.
    revealExpression = compositor.CreateExpressionAnimation(
        left ? L"width - Clamp(back.Translation.X - front.Translation.X, 0, width)"
             : L"width - Clamp(front.Translation.X - back.Translation.X, 0, width)");
    revealExpression.SetScalarParameter(L"width", logicalWidth);
    revealExpression.SetReferenceParameter(L"back", backVisual.Properties());
    revealExpression.SetReferenceParameter(L"front", faceVisual.Properties());
    if (motionProbe && !reduced)
    {
        backVisual.Properties().InsertVector3(L"Translation", {offscreen * .25f, 0, 0});
        faceVisual.Properties().InsertVector3(L"Translation", {offscreen * .65f, 0, 0});
        SetRevealTracking(true);
    }
    else
    {
        const auto initial = reduced ? 0.f : offscreen;
        backVisual.Properties().InsertVector3(L"Translation", {initial, 0, 0});
        faceVisual.Properties().InsertVector3(L"Translation", {initial, 0, 0});
        SetRevealTracking(false);
    }
    window.AppWindow().MoveAndResize(
        {left ? work.left : work.right - width,
         bottom ? work.bottom - physicalHeight - verticalMargin : work.top + verticalMargin, width,
         physicalHeight});
    if (smoke)
    {
        RECT actual{};
        auto const &available = monitor.rcWork;
        if (!GetWindowRect(hwnd, &actual) || actual.left < available.left ||
            actual.top < available.top || actual.right > available.right ||
            actual.bottom > available.bottom ||
            (left ? actual.left != work.left : actual.right != work.right) ||
            (bottom ? actual.bottom != work.bottom - verticalMargin
                    : actual.top != work.top + verticalMargin))
        {
            std::fputs("Notification is outside the work area or misaligned\n", stderr);
            Close(false);
        }
        for (const auto radius : {backplate.CornerRadius(), face.CornerRadius()})
        {
            if (radius.TopLeft != 0 || radius.TopRight != 0 || radius.BottomLeft != 0 ||
                radius.BottomRight != 0)
            {
                std::fputs("Notification corners are not square\n", stderr);
                Close(false);
            }
        }
        std::fprintf(stdout,
                     "Notification work area alignment: %s-%s, horizontal_gap=0, vertical_gap=%ld "
                     "px, square=1\n",
                     bottom ? "bottom" : "top", left ? "left" : "right", verticalMargin);
    }

    auto weak = weak_from_this();
    const auto dispatcher = window.DispatcherQueue();
    const auto refreshAppearance = [weak, dispatcher](auto const &, auto const &) {
        dispatcher.TryEnqueue([weak] {
            if (auto current = weak.lock(); current && current->phase != Phase::Closed)
            {
                current->UpdateAppearance();
                current->appearanceRefreshObserved = true;
            }
        });
    };
    effectsChanged = effectSettings.AdvancedEffectsEnabledChanged(auto_revoke, refreshAppearance);
    colorsChanged = effectSettings.ColorValuesChanged(auto_revoke, refreshAppearance);
    if (smoke)
        Windows::System::Threading::ThreadPool::RunAsync(
            [refreshAppearance](auto const &) { refreshAppearance(nullptr, nullptr); });
    window.Closed([weak](auto const &, auto const &) {
        if (auto self = weak.lock())
        {
            self->phase = Phase::Closed;
            self->prepared.revoke();
            self->effectsChanged.revoke();
            self->colorsChanged.revoke();
            if (self->timer)
                self->timer.Stop();
            if (self->watchdog)
                self->watchdog.Stop();
            self->SetRevealTracking(false);
            self->backVisual.Clip(nullptr);
            self->revealExpression = nullptr;
            self->revealClip = nullptr;
            self->backVisual = nullptr;
            self->faceVisual = nullptr;
            self->window.as<Microsoft::UI::Composition::ICompositionSupportsSystemBackdrop>()
                .SystemBackdrop(nullptr);
            self->transparentBackdrop = nullptr;
            self->backdropCompositor = nullptr;
            RemoveWindowSubclass(self->hwnd, Subclass, 1);
        }
        Application::Current().Exit();
    });
    timer = DispatcherTimer{};
    timer.Interval(milliseconds(smoke ? 500 : duration * 1000));
    timer.Tick([weak](auto const &, auto const &) {
        if (auto self = weak.lock())
        {
            if (self->smoke && !self->appearanceRefreshObserved)
                return;
            self->timer.Stop();
            if (self->motionProbe)
                self->Close();
            else
                self->Animate(true);
        }
    });
    phaseStarted = steady_clock::now();
    prepared = Media::CompositionTarget::Rendering(auto_revoke, [weak](auto const &, auto const &) {
        if (auto self = weak.lock(); self && self->motionProbe)
        {
            self->prepared.revoke();
            self->phase = Phase::Visible;
            self->timer.Start();
            return;
        }
        if (auto self = weak.lock(); self && ++self->preparedFrames >= 2)
        {
            self->prepared.revoke();
            self->Animate(false);
        }
    });
    watchdog = DispatcherTimer{};
    watchdog.Interval(seconds(1));
    watchdog.Tick([weak](auto const &, auto const &) {
        if (auto self = weak.lock())
        {
            DWORD pid = 0;
            if (self->host && (!IsWindow(self->host) ||
                               !GetWindowThreadProcessId(self->host, &pid) || pid != self->parent))
            {
                self->Close();
                return;
            }
            if (self->phase != Phase::Visible &&
                steady_clock::now() - self->phaseStarted > seconds(5))
            {
                std::fputs("Notification motion did not complete\n", stderr);
                self->Close(false);
            }
        }
    });
    watchdog.Start();
    window.AppWindow().Show(false);
    SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    return window;
}

void NotificationWindow::SetRevealTracking(bool enabled)
{
    const auto property = offscreen < 0 ? L"LeftInset" : L"RightInset";
    if (enabled)
        revealClip.StartAnimation(property, revealExpression);
    else
    {
        revealClip.StopAnimation(property);
        const auto width = std::abs(offscreen) - 2;
        if (offscreen < 0)
            revealClip.LeftInset(width);
        else
            revealClip.RightInset(width);
    }
}

void NotificationWindow::Animate(bool exit)
{
    if (phase == Phase::Closed || (exit && phase != Phase::Visible))
        return;
    phase = exit ? Phase::Exiting : Phase::Entering;
    phaseStarted = steady_clock::now();
    if (reduced)
    {
        FinishMotion(exit);
        return;
    }
    auto compositor = backVisual.Compositor();
    SetRevealTracking(true);
    motion =
        compositor.CreateScopedBatch(Microsoft::UI::Composition::CompositionBatchTypes::Animation);
    motion.Completed([weak = weak_from_this(), exit](auto const &, auto const &) {
        if (auto self = weak.lock())
            self->FinishMotion(exit);
    });
    const auto slide = [&](Microsoft::UI::Composition::Visual const &visual, int durationMs,
                           int delayMs) {
        auto animation = compositor.CreateVector3KeyFrameAnimation();
        animation.Duration(milliseconds(durationMs));
        animation.DelayTime(milliseconds(delayMs));
        animation.DelayBehavior(
            Microsoft::UI::Composition::AnimationDelayBehavior::SetInitialValueBeforeDelay);
        // Settle gently on entry; accelerate away on exit instead of braking offscreen.
        auto ease = exit ? compositor.CreateCubicBezierEasingFunction({.4f, 0}, {1, 1})
                         : compositor.CreateCubicBezierEasingFunction({.2f, 0}, {.2f, 1});
        animation.InsertKeyFrame(0, {exit ? 0.f : offscreen, 0, 0});
        animation.InsertKeyFrame(1, {exit ? offscreen : 0.f, 0, 0}, ease);
        visual.StartAnimation(L"Translation", animation);
    };
    slide(backVisual, exit ? exitDurationMs : enterDurationMs, exit ? exitStaggerMs : 0);
    slide(faceVisual, exit ? exitDurationMs : enterDurationMs, exit ? 0 : enterStaggerMs);
    motion.End();
}

void NotificationWindow::FinishMotion(bool exit)
{
    if (phase != (exit ? Phase::Exiting : Phase::Entering))
        return;
    backVisual.StopAnimation(L"Translation");
    faceVisual.StopAnimation(L"Translation");
    backVisual.Properties().InsertVector3(L"Translation", {exit ? offscreen : 0.f, 0, 0});
    faceVisual.Properties().InsertVector3(L"Translation", {exit ? offscreen : 0.f, 0, 0});
    SetRevealTracking(false);
    const auto elapsed = duration_cast<milliseconds>(steady_clock::now() - phaseStarted).count();
    Windows::Data::Json::JsonObject trace;
    trace.Insert(L"elapsed_ms",
                 Windows::Data::Json::JsonValue::CreateNumberValue(static_cast<double>(elapsed)));
    trace.Insert(L"reduced_motion", Windows::Data::Json::JsonValue::CreateBooleanValue(reduced));
    PowerDockTrace(exit ? L"notification_exit_completed" : L"notification_enter_completed", trace);
    if (smoke)
    {
        std::fprintf(stdout, "Notification %s completed: %lld ms, reduced=%d\n",
                     exit ? "exit" : "enter", elapsed, reduced);
        std::fflush(stdout);
        const auto expected =
            exit ? exitDurationMs + exitStaggerMs : enterDurationMs + enterStaggerMs;
        if (!reduced && elapsed < expected - 20)
        {
            std::fputs("Card animation completed prematurely\n", stderr);
            Close(false);
            return;
        }
        if (!exit)
        {
            const auto content = face.Child().as<Grid>();
            const auto iconSlot = content.Children().GetAt(0);
            const auto backing = iconSlot.try_as<Border>();
            const auto icon = (backing ? backing.Child() : iconSlot).try_as<Image>();
            if ((backing || icon) &&
                (!icon || !icon.Source() || icon.ActualWidth() <= 0 || icon.ActualHeight() <= 0))
            {
                std::fputs("Notification device icon is not visible\n", stderr);
                Close(false);
                return;
            }
            const auto text = content.Children().GetAt(1).as<StackPanel>();
            const auto bounds = text.TransformToVisual(viewport).TransformBounds(
                {0, 0, static_cast<float>(text.ActualWidth()),
                 static_cast<float>(text.ActualHeight())});
            if (viewport.ActualWidth() > popupWidth + 1 ||
                viewport.ActualHeight() < minimumHeight - 1 || viewport.ActualHeight() > 400 ||
                bounds.X < 0 || bounds.Y < 0 ||
                bounds.X + bounds.Width > viewport.ActualWidth() + 1 ||
                bounds.Y + bounds.Height > viewport.ActualHeight() + 1)
            {
                std::fputs("Notification compact layout clipped its text\n", stderr);
                Close(false);
                return;
            }
            std::fprintf(stdout, "Notification layout: %.1f x %.1f, text %.1f x %.1f\n",
                         viewport.ActualWidth(), viewport.ActualHeight(), text.ActualWidth(),
                         text.ActualHeight());
        }
    }
    motion = nullptr;
    if (exit)
    {
        Close();
        return;
    }
    phase = Phase::Visible;
    if (sound && !smoke)
        MessageBeep(MB_ICONEXCLAMATION);
    timer.Start();
}

void NotificationWindow::Close(bool passed)
{
    if (phase == Phase::Closed)
        return;
    if (smoke && passed)
    {
        if (!appearanceRefreshObserved)
        {
            std::fputs("Notification appearance dispatch failed\n", stderr);
            passed = false;
        }
        const auto style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if (!(style & WS_EX_NOACTIVATE) || !(style & WS_EX_TOOLWINDOW) ||
            GetForegroundWindow() == hwnd || window.AppWindow().IsShownInSwitchers())
        {
            std::fputs("Notification activation policy failed\n", stderr);
            passed = false;
        }
        const auto alpha = static_cast<uint8_t>((255 * (100 - effectiveTransparency) + 50) / 100);
        if (backgroundBrush.Color().A != alpha || accentBrush.Color().A != alpha ||
            foregroundBrush.Color().A != 255 || face.Background() != backgroundBrush ||
            backplate.Background() != accentBrush || face.Opacity() != 1 ||
            viewport.Opacity() != 1 ||
            (offscreen < 0 ? revealClip.LeftInset() : revealClip.RightInset()) !=
                std::abs(offscreen) - 2)
        {
            std::fputs("Notification background transparency policy failed\n", stderr);
            passed = false;
        }
        if (iconBackingBrush)
        {
            const auto backingAlpha = iconBackingBrush.Color().A;
            std::fprintf(stdout, "Numbered icon backing: alpha=%u\n",
                         static_cast<unsigned>(backingAlpha));
            if (backingAlpha != 255)
            {
                std::fputs("Numbered notification icon needs an opaque backing\n", stderr);
                passed = false;
            }
        }
        std::fprintf(
            stdout,
            "Notification transparency: requested=%lu effective=%lu alpha=%u text_alpha=%u\n",
            transparencyPercent, effectiveTransparency, static_cast<unsigned>(alpha),
            static_cast<unsigned>(foregroundBrush.Color().A));
        if (passed)
        {
            std::fputs("WinUI notification passed\n", stdout);
            std::fflush(stdout);
        }
    }
    if (!passed)
    {
        std::fflush(stderr);
        std::exit(EXIT_FAILURE);
    }
    window.Close();
}

LRESULT CALLBACK NotificationWindow::Subclass(HWND window, UINT message, WPARAM wp, LPARAM lp,
                                              UINT_PTR, DWORD_PTR data)
{
    if (message == WM_MOUSEACTIVATE)
        return MA_NOACTIVATE;
    if (message == WM_NCHITTEST)
        return HTTRANSPARENT;
    if (message == WM_ERASEBKGND)
    {
        RECT rect{};
        if (GetClientRect(window, &rect))
        {
            // WM_ERASEBKGND delivers the device context in WPARAM.
            // NOLINTNEXTLINE(performance-no-int-to-ptr): WM_ERASEBKGND passes an HDC in WPARAM.
            FillRect(reinterpret_cast<HDC>(wp), &rect,
                     static_cast<HBRUSH>(GetStockObject(BLACK_BRUSH)));
            return 1;
        }
    }
    if (message == WM_DWMCOMPOSITIONCHANGED)
    {
        try
        {
            // The owning pointer travels through the window's reference data.
            reinterpret_cast<NotificationWindow *>( // NOLINT(performance-no-int-to-ptr): subclass
                                                    // reference data.
                data)
                ->ConfigureTransparency();
        }
        catch (hresult_error const &)
        {
            // Transparency is cosmetic and must not break the window procedure.
            static_cast<void>(0);
        }
    }
    return DefSubclassProc(window, message, wp, lp);
}
