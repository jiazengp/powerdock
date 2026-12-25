#include "pch.h"
#include "DeviceState.h"
#include "FrostedBackdrop.h"
#include "MainWindow.xaml.h"
#include "RowSync.h"
#include <cmath>
#include <utility>
#include <winrt/Microsoft.UI.Composition.h>
#include <winrt/Microsoft.UI.Xaml.Media.Animation.h>

using namespace winrt;
using namespace Microsoft::UI::Xaml;
using namespace Microsoft::UI::Xaml::Controls;
using namespace Microsoft::UI::Windowing;
using namespace Windows::Data::Json;

namespace winrt::PowerDockUI::implementation
{
namespace
{
constexpr uint32_t collapsedDeviceCount = 5;

void SetCompactText(TextBlock const &label, hstring const &text)
{
    if (label.Text() != text)
        label.Text(text);
}
template <typename T> T FindCompactElement(DependencyObject const &element)
{
    if (auto match = element.try_as<T>())
        return match;
    for (int32_t index = 0; index < Media::VisualTreeHelper::GetChildrenCount(element); ++index)
        if (auto match = FindCompactElement<T>(Media::VisualTreeHelper::GetChild(element, index)))
            return match;
    return nullptr;
}
void RoundCompactHover(DependencyObject const &container)
{
    if (const auto presenter = FindCompactElement<Primitives::ListViewItemPresenter>(container))
        presenter.CornerRadius({8, 8, 8, 8});
}
} // namespace

void MainWindow::ShowTrayFlyout()
{
    if (closed)
        return;
    const auto now = std::chrono::steady_clock::now();
    // Some shell versions deliver duplicate callbacks for a single button release.
    if (now - compactActivatedAt < std::chrono::milliseconds(100))
        return;
    compactActivatedAt = now;
    if (trayFlyoutWindow)
    {
        CloseTrayFlyout();
        return;
    }
    // Clicking the tray first deactivates the flyout, then sends the shell's
    // activation message. Treat that pair as one dismissal, not a new open.
    if (std::chrono::steady_clock::now() - compactDismissedAt < std::chrono::milliseconds(300))
        return;

    Window flyout;
    HWND flyoutHwnd{};
    check_hresult(flyout.as<IWindowNative>()->get_WindowHandle(&flyoutHwnd));
    const BOOL cloaked = TRUE;
    const bool canCloak =
        SUCCEEDED(DwmSetWindowAttribute(flyoutHwnd, DWMWA_CLOAK, &cloaked, sizeof(cloaked)));
    trayFlyoutWindow = flyout;
    compactActiveDevice = L"";
    compactFocusBounds = {};
    compactFocusSize = {};
    compactActiveReady = false;
    compactFocusDismissPending = false;
    flyout.Title(Text(L"AppName"));
    auto presenter = OverlappedPresenter::CreateForContextMenu();
    presenter.SetBorderAndTitleBar(false, false);
    presenter.IsAlwaysOnTop(true);
    flyout.AppWindow().SetPresenter(presenter);
    flyout.AppWindow().IsShownInSwitchers(false);
    flyout.SystemBackdrop(CreateWindowAcrylicBackdrop(true));
    trayFlyoutContent =
        Resource(L"CompactFlyoutTemplate").as<DataTemplate>().LoadContent().as<Grid>();
    trayFlyoutDevices = trayFlyoutContent.FindName(L"CompactDevices").as<ListView>();
    trayFlyoutDevices.ItemContainerTransitions(Media::Animation::TransitionCollection{});
    trayFlyoutDevices.ItemClick([weak = get_weak()](auto const &, ItemClickEventArgs const &e) {
        if (auto self = weak.get())
        {
            const auto id = unbox_value<hstring>(e.ClickedItem().as<FrameworkElement>().Tag());
            self->SetCompactActiveDevice(self->compactActiveDevice == id ? L"" : id);
        }
    });
    trayFlyoutContent.Loaded([weak = get_weak()](auto const &sender, auto const &) {
        if (auto self = weak.get(); self && self->trayFlyoutWindow)
            if (self->trayFlyoutContent == sender)
                self->PlaceTrayFlyout();
    });
    InitializeFrostedBackdrop(
        trayFlyoutContent.FindName(L"CompactFocusBackdrop").as<Border>(),
        trayFlyoutContent.FindName(L"CompactContentHost").as<FrameworkElement>(),
        trayFlyoutContent.FindName(L"CompactContent").as<FrameworkElement>());
    trayFlyoutContent.LayoutUpdated([weak = get_weak()](auto const &, auto const &) {
        if (auto self = weak.get())
            self->UpdateCompactFocus();
    });
    trayFlyoutDevices.Loaded([weak = get_weak()](auto const &, auto const &) {
        if (auto self = weak.get(); self && self->trayFlyoutDevices)
            if (auto scroller = FindCompactElement<ScrollViewer>(self->trayFlyoutDevices))
                scroller.ViewChanged([weak](auto const &, auto const &) {
                    if (auto current = weak.get())
                        current->UpdateCompactFocus();
                });
    });
    trayFlyoutContent.PointerPressed(
        [weak = get_weak()](auto const &, Input::PointerRoutedEventArgs const &e) {
            if (auto self = weak.get(); self && !self->compactActiveDevice.empty())
            {
                auto element = e.OriginalSource().try_as<DependencyObject>();
                while (element && element != self->trayFlyoutContent)
                {
                    uint32_t index{};
                    if (self->trayFlyoutDevices.Items().IndexOf(element, index))
                        return;
                    element = Media::VisualTreeHelper::GetParent(element);
                }
                self->SetCompactActiveDevice(L"");
            }
        });
    auto expand = trayFlyoutContent.FindName(L"CompactExpandButton").as<Button>();
    expand.Click([weak = get_weak()](auto const &, auto const &) {
        if (auto self = weak.get())
        {
            const bool expanded = !self->compactExpanded;
            if (!self->preview && !self->PatchPreference(L"compact_expanded",
                                                         JsonValue::CreateBooleanValue(expanded)))
                return;
            self->compactExpanded = expanded;
            self->compactActiveDevice = L"";
            self->RefreshTrayFlyout();
        }
    });
    trayFlyoutContent.KeyDown(
        [weak = get_weak()](auto const &, Input::KeyRoutedEventArgs const &e) {
            if (e.Key() == Windows::System::VirtualKey::Escape)
            {
                e.Handled(true);
                if (auto self = weak.get())
                {
                    if (!self->compactActiveDevice.empty())
                        self->SetCompactActiveDevice(L"");
                    else
                        self->CloseTrayFlyout();
                }
            }
        });
    flyout.Content(trayFlyoutContent);
    const auto style = GetWindowLongPtrW(flyoutHwnd, GWL_EXSTYLE);
    const bool inspectablePreview = preview && smokeCompact && keepOpen;
    SetWindowLongPtrW(flyoutHwnd, GWL_EXSTYLE,
                      inspectablePreview ? (style | WS_EX_APPWINDOW) & ~WS_EX_TOOLWINDOW
                                         : (style | WS_EX_TOOLWINDOW) & ~WS_EX_APPWINDOW);
    flyout.AppWindow().IsShownInSwitchers(inspectablePreview);
    ApplyWindowCorner(flyoutHwnd);
    flyout.Activated([weak = get_weak()](auto const &sender, WindowActivatedEventArgs const &e) {
        if (auto self = weak.get();
            self && self->trayFlyoutWindow == sender &&
            e.WindowActivationState() == WindowActivationState::Deactivated &&
            !self->compactRevealPending && !self->smokeCompact && !self->smokeTest &&
            !self->compactDialogOpen)
            self->CloseTrayFlyout();
    });
    flyout.Closed([weak = get_weak()](auto const &sender, auto const &) {
        if (auto self = weak.get(); self && self->trayFlyoutWindow == sender)
        {
            self->CancelTrayFlyoutReveal();
            self->trayFlyoutWindow = nullptr;
            self->trayFlyoutContent = nullptr;
            self->trayFlyoutDevices = nullptr;
            self->compactDismissedAt = std::chrono::steady_clock::now();
            self->CloseUnusedTrayOwner();
        }
    });
    compactRevealPending = true;
    RefreshTrayFlyout();
    CloseTrayMenu();
    if (!canCloak)
    {
        RevealTrayFlyout();
        return;
    }
    compactRenderedToken = Media::CompositionTarget::Rendered(
        [weak = get_weak()](auto const &, Media::RenderedEventArgs const &) {
            if (auto self = weak.get(); self && self->trayFlyoutContent &&
                                        self->trayFlyoutContent.IsLoaded() &&
                                        self->trayFlyoutWindow.AppWindow().IsVisible())
            {
                Media::CompositionTarget::Rendered(std::exchange(self->compactRenderedToken, {}));
                self->RevealTrayFlyoutAfterCommit(self->trayFlyoutWindow);
            }
        });
    compactRevealFallback = DispatcherQueue().CreateTimer();
    compactRevealFallback.Interval(std::chrono::milliseconds(500));
    compactRevealFallback.IsRepeating(false);
    compactRevealFallback.Tick([weak = get_weak()](auto const &timer, auto const &) {
        timer.Stop();
        if (auto self = weak.get())
            self->RevealTrayFlyout();
    });
    compactRevealFallback.Start();
    flyout.AppWindow().Show(false);
}

fire_and_forget MainWindow::RevealTrayFlyoutAfterCommit(Window flyout)
{
    const auto weak = get_weak();
    try
    {
        co_await flyout.Compositor().RequestCommitAsync();
    }
    catch (hresult_error const &error)
    {
        OutputDebugStringW(error.message().c_str());
        co_return;
    }
    if (auto self = weak.get(); self && self->trayFlyoutWindow == flyout)
        self->RevealTrayFlyout();
}

void MainWindow::CancelTrayFlyoutReveal()
{
    compactRevealPending = false;
    if (auto token = std::exchange(compactRenderedToken, {}); token.value)
        Media::CompositionTarget::Rendered(token);
    if (auto fallback = std::exchange(compactRevealFallback, nullptr))
        fallback.Stop();
}

void MainWindow::RevealTrayFlyout()
{
    if (!compactRevealPending || !trayFlyoutWindow || closed)
        return;
    CancelTrayFlyoutReveal();
    auto flyout = trayFlyoutWindow;
    AnimateCompactWindow(flyout, false);
    HWND flyoutHwnd{};
    flyout.as<IWindowNative>()->get_WindowHandle(&flyoutHwnd);
    const BOOL cloaked = FALSE;
    if (FAILED(DwmSetWindowAttribute(flyoutHwnd, DWMWA_CLOAK, &cloaked, sizeof(cloaked))))
        OutputDebugStringW(L"Failed to clear the compact flyout cloak.\n");
    flyout.Activate();
    SetForegroundWindow(flyoutHwnd);
    if (!trayFlyoutContent || !trayFlyoutDevices)
        return;
    trayFlyoutDevices.ClearValue(ItemsControl::ItemContainerTransitionsProperty());
    auto expand = trayFlyoutContent.FindName(L"CompactExpandButton").as<Button>();
    if (expand.Visibility() == Visibility::Visible)
        expand.Focus(FocusState::Programmatic);
    else
        trayFlyoutDevices.Focus(FocusState::Programmatic);
}

void MainWindow::CloseTrayFlyout()
{
    auto flyout = std::exchange(trayFlyoutWindow, nullptr);
    if (!flyout)
        return;
    const bool wasRevealed = !compactRevealPending;
    CancelTrayFlyoutReveal();
    // The click handler normally persists the toggle before closing. This
    // fallback covers a host snapshot that raced the dismissal.
    if (!preview && latestState &&
        latestState.GetNamedBoolean(L"compact_expanded", false) != compactExpanded &&
        !PatchPreference(L"compact_expanded", JsonValue::CreateBooleanValue(compactExpanded)))
        OutputDebugStringW(L"Failed to persist compact_expanded on dismissal.\n");
    compactDismissedAt = std::chrono::steady_clock::now();
    compactActiveDevice = L"";
    compactActiveReady = false;
    compactFocusDismissPending = false;
    StopCompactMotion();
    if (trayFlyoutContent)
        trayFlyoutContent.IsHitTestVisible(false);
    trayFlyoutContent = nullptr;
    trayFlyoutDevices = nullptr;
    if (wasRevealed)
        AnimateCompactWindow(flyout, true);
    else
    {
        flyout.Close();
        CloseUnusedTrayOwner();
    }
}

void MainWindow::RefreshTrayFlyout()
{
    if (!trayFlyoutWindow || !trayFlyoutContent || !trayFlyoutDevices || closed)
        return;
    trayFlyoutContent.RequestedTheme(Root().ActualTheme());
    trayFlyoutContent.Language(locale);
    const auto devices =
        latestState ? latestState.GetNamedArray(L"devices", JsonArray{}) : JsonArray{};

    std::vector<JsonObject> visible;
    uint32_t availableCount = 0;
    for (auto const &item : devices)
    {
        auto device = item.GetObject();
        if (DeviceHasFreshReading(device))
            ++availableCount;
        if (compactExpanded || visible.size() < collapsedDeviceCount)
            visible.push_back(device);
    }
    UpdateCompactHeader(devices, availableCount);
    if (std::none_of(visible.begin(), visible.end(), [&](auto const &device) {
            return device.GetNamedString(L"id", L"") == compactActiveDevice;
        }))
    {
        compactActiveDevice = L"";
        compactActiveReady = false;
    }
    SetFrostedBackdrop(trayFlyoutContent.FindName(L"CompactFocusBackdrop").as<Border>(),
                       !compactActiveDevice.empty(),
                       std::chrono::milliseconds(CompactAnimationsEnabled() ? 120 : 0));
    for (auto motion = compactMotions.begin(); motion != compactMotions.end();)
    {
        const bool present = std::any_of(visible.begin(), visible.end(), [&](auto const &device) {
            return device.GetNamedString(L"id", L"") == hstring{motion->first};
        });
        if (present)
        {
            ++motion;
            continue;
        }
        if (motion->second.animation)
            motion->second.animation.as<Microsoft::UI::Xaml::Media::Animation::Storyboard>().Stop();
        motion = compactMotions.erase(motion);
    }
    auto rowTemplate = Resource(L"CompactDeviceTemplate").as<DataTemplate>();
    SyncRows(
        trayFlyoutDevices.Items(), visible,
        [](JsonObject const &device) { return device.GetNamedString(L"id", L""); },
        [&](JsonObject const &device) {
            auto row = rowTemplate.LoadContent().as<FrameworkElement>();
            BindCompactRow(row, device.GetNamedString(L"id", L""));
            return row;
        },
        [&](FrameworkElement const &row, JsonObject const &device) {
            UpdateCompactRow(row, device);
        });
    PlaceTrayFlyout();
    UpdateCompactFocus();
}

void MainWindow::UpdateCompactHeader(JsonArray const &devices, uint32_t availableCount)
{
    const auto headerVisibility =
        devices.Size() > collapsedDeviceCount ? Visibility::Visible : Visibility::Collapsed;
    trayFlyoutContent.FindName(L"CompactHeader").as<UIElement>().Visibility(headerVisibility);
    trayFlyoutContent.FindName(L"CompactContent")
        .as<Grid>()
        .RowSpacing(headerVisibility == Visibility::Visible ? 4 : 0);
    auto expand = trayFlyoutContent.FindName(L"CompactExpandButton").as<Button>();
    expand.Visibility(headerVisibility);
    const auto expandLabel = Text(compactExpanded ? L"CollapseDevices" : L"ExpandDevices");
    Automation::AutomationProperties::SetName(expand, expandLabel);
    ToolTipService::SetToolTip(expand, box_value(expandLabel));
    trayFlyoutContent.FindName(L"CompactExpandGlyph")
        .as<FontIcon>()
        .Glyph(compactExpanded ? L"\uE70D" : L"\uE70E");
    auto empty = trayFlyoutContent.FindName(L"CompactEmptyState").as<TextBlock>();
    SetCompactText(empty, Text(L"NoDevices") + L"\n" + Text(L"CompactEmptyHint"));
    empty.Visibility(devices.Size() == 0 ? Visibility::Visible : Visibility::Collapsed);
    Automation::AutomationProperties::SetName(trayFlyoutDevices, Text(L"Overview"));
    SetCompactText(trayFlyoutContent.FindName(L"CompactSummary").as<TextBlock>(),
                   Format(devices.Size() == 1 ? L"DeviceCountOne" : L"DeviceCount",
                          {{L"count", to_hstring(devices.Size())},
                           {L"available", to_hstring(availableCount)}}));
}

void MainWindow::BindCompactRow(FrameworkElement const &row, hstring const &id)
{
    row.Loaded([](Windows::Foundation::IInspectable const &sender, RoutedEventArgs const &) {
        auto parent = Media::VisualTreeHelper::GetParent(sender.as<DependencyObject>());
        while (parent)
        {
            if (parent.try_as<ListViewItem>())
            {
                RoundCompactHover(parent);
                break;
            }
            parent = Media::VisualTreeHelper::GetParent(parent);
        }
    });
    row.FindName(L"CompactRefreshDevice")
        .as<Button>()
        .Click([weak = get_weak(), id](auto const &, auto const &) {
            if (const auto self = weak.get())
                self->RefreshDevice(id);
        });
    row.FindName(L"CompactActionBar")
        .as<FrameworkElement>()
        .SizeChanged([weak = get_weak()](auto const &, auto const &) {
            if (const auto self = weak.get())
                self->QueueCompactPlacement();
        });
}

void MainWindow::UpdateCompactRow(FrameworkElement const &row, JsonObject const &device)
{
    const auto name = device.GetNamedString(L"name", Text(L"AppName"));
    SetCompactText(row.FindName(L"CompactDeviceName").as<TextBlock>(), name);
    row.FindName(L"CompactDeviceGlyph")
        .as<FontIcon>()
        .Glyph(DeviceKindGlyph(
            device.GetNamedString(L"display_kind", device.GetNamedString(L"kind", L"other"))));
    const auto reading = ReadDeviceDisplay(device);
    const bool known = reading.known;
    const bool available = DeviceHasFreshReading(device);
    const bool cached = DeviceIsCached(device);
    auto label = row.FindName(L"CompactDevicePercent").as<TextBlock>();
    SetCompactText(label, reading.text);
    const bool charging = known && available && !cached && DevicePower(device) == L"Charging";
    row.FindName(L"CompactChargingGlyph")
        .as<UIElement>()
        .Visibility(charging ? Visibility::Visible : Visibility::Collapsed);
    Automation::AutomationProperties::SetName(label, name + L" · " + reading.text);
    Automation::AutomationProperties::SetHelpText(label, charging ? Text(L"ChargingNow") : L"");
    auto bar = row.FindName(L"CompactDeviceProgress").as<ProgressBar>();
    const auto percentage = known ? std::clamp(reading.percent, 0.0, 100.0) : 0;
    if (bar.Value() != percentage)
        bar.Value(percentage);
    bar.Visibility(known ? Visibility::Visible : Visibility::Collapsed);
    if (const auto styleKey = BatteryToneStyleKey(device); !*styleKey)
        bar.ClearValue(FrameworkElement::StyleProperty());
    else
        bar.Style(Resource(hstring{styleKey}).as<Style>());
    auto status = row.FindName(L"CompactDeviceState").as<TextBlock>();
    SetCompactText(status, cached                ? Text(L"CachedReading")
                           : known && !available ? Text(L"OldReading")
                                                 : L"");
    status.Visibility(status.Text().empty() ? Visibility::Collapsed : Visibility::Visible);
    ToolTipService::SetToolTip(row, box_value(name));
    UpdateCompactInteraction(row, device);
}

void MainWindow::PlaceTrayFlyout()
{
    if (!trayFlyoutWindow)
        return;
    POINT cursor{};
    GetCursorPos(&cursor);
    const auto location = hasAnchor ? anchor : RECT{cursor.x, cursor.y, cursor.x + 1, cursor.y + 1};
    MONITORINFO monitor{};
    monitor.cbSize = sizeof(monitor);
    if (!GetMonitorInfoW(MonitorFromRect(&location, MONITOR_DEFAULTTONEAREST), &monitor))
        return;
    // Move while still hidden so GetDpiForWindow measures the target monitor.
    HWND flyoutHwnd{};
    trayFlyoutWindow.as<IWindowNative>()->get_WindowHandle(&flyoutHwnd);
    if (!trayFlyoutWindow.AppWindow().IsVisible())
        trayFlyoutWindow.AppWindow().Move({location.left, location.top});
    const double scale = GetDpiForWindow(flyoutHwnd) / 96.0;
    const LONG gap = static_cast<LONG>(std::ceil(8 * scale));
    const auto work = monitor.rcWork;
    const LONG width = std::max<LONG>(
        1, std::min<LONG>(static_cast<LONG>(360 * scale), work.right - work.left - 2 * gap));
    const LONG maxHeight = std::max<LONG>(1, work.bottom - work.top - 2 * gap);
    trayFlyoutContent.MaxHeight(maxHeight / scale);
    // ListView needs its loaded XAML host before it can measure virtualized items.
    // Use a small first frame, then size the real content in Loaded.
    LONG height = std::min<LONG>(static_cast<LONG>(128 * scale), maxHeight);
    if (trayFlyoutContent.IsLoaded())
    {
        trayFlyoutContent.Measure(
            {static_cast<float>(width / scale), static_cast<float>(maxHeight / scale)});
        height = std::clamp<LONG>(
            static_cast<LONG>(std::ceil(trayFlyoutContent.DesiredSize().Height * scale)), 1,
            maxHeight);
    }
    LONG x = location.right - width;
    compactSlideOffset = {0, static_cast<int32_t>(std::ceil(32 * scale))};
    if (compactDialogOpen)
        height = std::max(height, std::min<LONG>(static_cast<LONG>(360 * scale), maxHeight));
    LONG y = location.top - height - gap;
    if (work.top > monitor.rcMonitor.top && location.bottom <= work.top)
    {
        y = location.bottom + gap;
        compactSlideOffset = {0, -compactSlideOffset.Y};
    }
    else if (work.left > monitor.rcMonitor.left && location.right <= work.left)
    {
        x = location.right + gap;
        y = location.bottom - height;
        compactSlideOffset = {-compactSlideOffset.Y, 0};
    }
    else if (work.right < monitor.rcMonitor.right && location.left >= work.right)
    {
        x = location.left - width - gap;
        y = location.bottom - height;
        compactSlideOffset = {compactSlideOffset.Y, 0};
    }
    x = std::clamp(x, work.left + gap, std::max(work.left + gap, work.right - width - gap));
    y = std::clamp(y, work.top + gap, std::max(work.top + gap, work.bottom - height - gap));
    const auto appWindow = trayFlyoutWindow.AppWindow();
    compactWindowPosition = {x, y};
    const auto size = appWindow.Size();
    if (size.Width != width || size.Height != height)
        appWindow.ResizeClient({width, height});
    if (compactRevealPending && CompactAnimationsEnabled())
    {
        x += compactSlideOffset.X;
        y += compactSlideOffset.Y;
    }
    const auto position = appWindow.Position();
    if ((!compactWindowMotion || !compactWindowMotion.IsRunning()) &&
        (position.X != x || position.Y != y))
        appWindow.Move({x, y});
}
} // namespace winrt::PowerDockUI::implementation
