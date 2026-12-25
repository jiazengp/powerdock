#include "pch.h"
#include "MainWindow.xaml.h"
#include <cstdio>
#include <cmath>
#include <winrt/Microsoft.UI.Composition.h>
#include <winrt/Microsoft.UI.Xaml.Hosting.h>
#include <winrt/Microsoft.UI.Xaml.Automation.Peers.h>
#include <winrt/Microsoft.UI.Xaml.Automation.Provider.h>

using namespace winrt;
using namespace Microsoft::UI::Xaml;
using namespace Microsoft::UI::Xaml::Controls;
using namespace Windows::Data::Json;

namespace winrt::PowerDockUI::implementation
{
JsonObject BatteryFixture(uint32_t percent, wchar_t const *power = L"Battery", bool cached = false)
{
    JsonObject battery;
    battery.Insert(L"value_kind", JsonValue::CreateStringValue(L"reported_percent"));
    battery.Insert(L"percent", JsonValue::CreateNumberValue(percent));
    battery.Insert(L"display", JsonValue::CreateStringValue(to_hstring(percent) + L"%"));
    battery.Insert(L"fresh", JsonValue::CreateBooleanValue(true));
    battery.Insert(L"presence", JsonValue::CreateStringValue(L"present"));
    battery.Insert(L"power",
                   cached ? JsonValue::CreateNullValue() : JsonValue::CreateStringValue(power));
    battery.Insert(L"source_cache", JsonValue::CreateBooleanValue(cached));
    battery.Insert(L"tone", JsonValue::CreateStringValue(cached ? L"unknown" : L"normal"));
    return battery;
}

void MainWindow::AdvanceLightweightSmoke()
{
    const auto require = [](bool condition, char const *message) {
        if (!condition)
        {
            std::fprintf(stderr, "Compact lightweight regression: %s\n", message);
            std::fflush(stderr);
            std::exit(EXIT_FAILURE);
        }
    };
    switch (++smokeTicks)
    {
    case 1: {
        require(lightweight && Content().as<Grid>() == Root(),
                "lightweight owner did not use the compact root");
        require(Root().Children().Size() == 0, "lightweight owner loaded the full window tree");
        JsonArray devices;
        for (uint32_t index = 0; index < 2; ++index)
        {
            JsonObject device;
            device.Insert(L"id", JsonValue::CreateStringValue(to_hstring(index)));
            device.Insert(L"name", JsonValue::CreateStringValue(L"Device " + to_hstring(index)));
            device.Insert(L"kind", JsonValue::CreateStringValue(L"mouse"));
            device.Insert(L"source", JsonValue::CreateStringValue(L"Simulated source"));
            device.Insert(L"state", JsonValue::CreateStringValue(L"Connected"));
            device.Insert(L"battery", BatteryFixture(40 + index));
            devices.Append(device);
        }
        JsonObject state;
        state.Insert(L"version", JsonValue::CreateNumberValue(1));
        state.Insert(L"devices", devices);
        state.Insert(L"demo", JsonValue::CreateBooleanValue(true));
        state.Insert(L"reduce_motion", JsonValue::CreateBooleanValue(true));
        state.Insert(L"locale", JsonValue::CreateStringValue(L"en-US"));
        ReceiveState(to_string(state.Stringify()));
        require(trayFlyoutWindow && trayFlyoutDevices && trayFlyoutDevices.Items().Size() == 2,
                "lightweight compact did not render incoming devices");
        const auto row = trayFlyoutDevices.Items().GetAt(0).as<FrameworkElement>();
        require(row.FindName(L"CompactDevicePercent").as<TextBlock>().Text() == L"40%",
                "lightweight compact row did not use the compact device template");
        break;
    }
    case 2: {
        require(trayFlyoutWindow && !compactRevealPending &&
                    trayFlyoutWindow.AppWindow().IsVisible(),
                "lightweight compact window never revealed");
        HWND popup{};
        check_hresult(trayFlyoutWindow.as<IWindowNative>()->get_WindowHandle(&popup));
        DWORD cloaked{};
        require(SUCCEEDED(DwmGetWindowAttribute(popup, DWMWA_CLOAKED, &cloaked, sizeof(cloaked))) &&
                    cloaked == 0,
                "lightweight compact window remained cloaked");
        auto state = JsonObject::Parse(latestState.Stringify());
        auto device = state.GetNamedArray(L"devices").GetObjectAt(0);
        auto battery = device.GetNamedObject(L"battery");
        battery.Insert(L"percent", JsonValue::CreateNumberValue(55));
        battery.Insert(L"display", JsonValue::CreateStringValue(L"55%"));
        device.Insert(L"battery", battery);
        ReceiveState(to_string(state.Stringify()));
        require(trayFlyoutDevices.Items().Size() == 2 && trayFlyoutDevices.Items()
                                                                 .GetAt(0)
                                                                 .as<FrameworkElement>()
                                                                 .FindName(L"CompactDevicePercent")
                                                                 .as<TextBlock>()
                                                                 .Text() == L"55%",
                "lightweight compact did not update an existing row");
        break;
    }
    case 3:
        std::fputs("WinUI compact lightweight passed\n", stdout);
        std::fflush(stdout);
        Close();
        break;
    default:
        require(false, "lightweight compact smoke reached an unexpected step");
    }
}

void MainWindow::AdvanceCompactSmoke()
{
    const auto require = [](bool condition, char const *message) {
        if (!condition)
        {
            std::fprintf(stderr, "Compact regression: %s\n", message);
            std::fflush(stderr);
            std::exit(EXIT_FAILURE);
        }
    };
    const auto snapshot = [&](uint32_t count) {
        JsonArray devices;
        for (uint32_t index = 0; index < count; ++index)
        {
            JsonObject device;
            device.Insert(L"id", JsonValue::CreateStringValue(to_hstring(index)));
            device.Insert(L"name", JsonValue::CreateStringValue(L"Device " + to_hstring(index)));
            device.Insert(L"kind", JsonValue::CreateStringValue(L"mouse"));
            device.Insert(L"source",
                          JsonValue::CreateStringValue(
                              index == 2
                                  ? L"Device 2 · Simulated source · A deliberately long protocol "
                                    L"and connection description for horizontal scrolling"
                                  : L"Simulated source"));
            device.Insert(L"state", JsonValue::CreateStringValue(L"Connected"));
            device.Insert(L"battery", BatteryFixture(40 + index));
            devices.Append(device);
        }
        JsonObject state;
        state.Insert(L"version", JsonValue::CreateNumberValue(1));
        state.Insert(L"devices", devices);
        state.Insert(L"selected", JsonValue::CreateStringValue(count > 2 ? L"2" : L"0"));
        state.Insert(L"demo", JsonValue::CreateBooleanValue(true));
        state.Insert(L"reduce_motion", JsonValue::CreateBooleanValue(true));
        ReceiveState(to_string(state.Stringify()));
    };
    const auto expand = [&] {
        return trayFlyoutContent.FindName(L"CompactExpandButton").as<Button>();
    };
    const auto toggle = [&] {
        Automation::Peers::ButtonAutomationPeer{expand()}
            .GetPattern(Automation::Peers::PatternInterface::Invoke)
            .as<Automation::Provider::IInvokeProvider>()
            .Invoke();
    };
    switch (++smokeTicks)
    {
    case 1: {
        require(trayFlyoutWindow && !AppWindow().IsVisible(),
                "compact startup activated the main window");
        snapshot(1);
        auto presenter = trayFlyoutWindow.AppWindow()
                             .Presenter()
                             .as<Microsoft::UI::Windowing::OverlappedPresenter>();
        require(!presenter.HasTitleBar() && !presenter.IsMaximizable() &&
                    !presenter.IsMinimizable() && !presenter.IsResizable() &&
                    trayFlyoutWindow.AppWindow().IsShownInSwitchers() == keepOpen,
                "compact retained normal window chrome");
        require(trayFlyoutDevices.Items().Size() == 1 &&
                    expand().Visibility() == Visibility::Collapsed &&
                    trayFlyoutContent.FindName(L"CompactHeader").as<UIElement>().Visibility() ==
                        Visibility::Collapsed &&
                    trayFlyoutContent.FindName(L"CompactContent").as<Grid>().RowSpacing() == 0,
                "single device retains unnecessary header space");
        HWND popup{};
        trayFlyoutWindow.as<IWindowNative>()->get_WindowHandle(&popup);
        require(trayFlyoutWindow.AppWindow().Size().Height < 240 * (GetDpiForWindow(popup) / 96.0),
                "collapsed panel reserves space for an expanded list");
        require(!trayFlyoutContent.FindName(L"RefreshButton") &&
                    !trayFlyoutContent.FindName(L"SettingsButton") &&
                    !trayFlyoutContent.FindName(L"AppTitleBar"),
                "compact contains a normal-window command");
        break;
    }
    case 2: {
        const auto size = trayFlyoutWindow.AppWindow().Size();
        const auto first = trayFlyoutDevices.Items().GetAt(0).as<FrameworkElement>();
        const auto body = first.FindName(L"CompactDeviceBody").as<FrameworkElement>();
        const auto before = body.TransformToVisual(first).TransformPoint({0, 0});
        SetCompactActiveDevice(L"0");
        trayFlyoutContent.UpdateLayout();
        const auto actions = first.FindName(L"CompactActionBar").as<FrameworkElement>();
        require(actions.Parent() == first && actions.Visibility() == Visibility::Visible,
                "first device actions did not expand inside the item");
        require(trayFlyoutWindow.AppWindow().Size().Height > size.Height &&
                    body.TransformToVisual(first).TransformPoint({0, 0}).Y > before.Y,
                "first device actions did not reserve space inside the window");
        SetCompactActiveDevice(L"");
        trayFlyoutContent.UpdateLayout();
        require(actions.Parent() == first && actions.Visibility() == Visibility::Collapsed &&
                    trayFlyoutWindow.AppWindow().Size() == size &&
                    body.TransformToVisual(first).TransformPoint({0, 0}) == before,
                "dismissed first device actions retain a header or reserved space");
        snapshot(5);
        require(trayFlyoutDevices.Items().Size() == 5 &&
                    expand().Visibility() == Visibility::Collapsed &&
                    trayFlyoutContent.FindName(L"CompactHeader").as<UIElement>().Visibility() ==
                        Visibility::Collapsed,
                "five devices should be visible without the summary header");
        snapshot(6);
        require(trayFlyoutDevices.Items().Size() == 5 &&
                    unbox_value<hstring>(
                        trayFlyoutDevices.Items().GetAt(0).as<FrameworkElement>().Tag()) == L"0" &&
                    unbox_value<hstring>(
                        trayFlyoutDevices.Items().GetAt(4).as<FrameworkElement>().Tag()) == L"4",
                "collapsed view does not preserve the first five devices in list order");
        require(expand().Visibility() == Visibility::Visible &&
                    trayFlyoutContent.FindName(L"CompactHeader").as<UIElement>().Visibility() ==
                        Visibility::Visible &&
                    Automation::AutomationProperties::GetName(expand()) == Text(L"ExpandDevices"),
                "multi-device expand control has no accessible name");
        require(trayFlyoutContent.FindName(L"CompactSummary").as<TextBlock>().Text() ==
                    Format(L"DeviceCount", {{L"count", L"6"}, {L"available", L"6"}}),
                "header is missing the recognized device/readings count");
        require(Grid::GetColumn(expand()) == 1, "expand arrow is not at the right of the header");
        toggle();
        break;
    }
    case 3: {
        require(compactExpanded && trayFlyoutDevices.Items().Size() == 6,
                "expand arrow did not reveal all devices");
        auto active = trayFlyoutDevices.Items().GetAt(2).as<FrameworkElement>();
        auto peer = trayFlyoutDevices.Items().GetAt(1).as<FrameworkElement>();
        const auto initialHeight = active.ActualHeight();
        SetCompactActiveDevice(L"2");
        trayFlyoutContent.UpdateLayout();
        require(active.ActualHeight() > initialHeight,
                "device toolbar did not expand inside its own item");
        require(
            active.FindName(L"CompactActionBar").as<UIElement>().Visibility() ==
                    Visibility::Visible &&
                std::wstring_view{active.FindName(L"CompactDeviceMetadata").as<TextBlock>().Text()}
                        .find(L"Simulated source") != std::wstring_view::npos &&
                unbox_value_or<bool>(trayFlyoutContent.FindName(L"CompactFocusBackdrop")
                                         .as<FrameworkElement>()
                                         .Tag(),
                                     false) &&
                !active.FindName(L"CompactRowBlur") && !peer.FindName(L"CompactRowBlur"),
            "selected device toolbar/metadata did not isolate the active row");
        require(
            peer.as<Grid>().CornerRadius().TopLeft == 8 &&
                trayFlyoutDevices.ContainerFromIndex(1).as<ListViewItem>().CornerRadius().TopLeft ==
                    8,
            "device card or native hover container has square corners");
        std::vector<DependencyObject> pending{trayFlyoutDevices.ContainerFromIndex(2)};
        Primitives::ListViewItemPresenter painter{nullptr};
        while (!pending.empty() && !painter)
        {
            const auto node = pending.back();
            pending.pop_back();
            painter = node.try_as<Primitives::ListViewItemPresenter>();
            for (int32_t index = 0;
                 !painter && index < Media::VisualTreeHelper::GetChildrenCount(node); ++index)
                pending.push_back(Media::VisualTreeHelper::GetChild(node, index));
        }
        require(painter && painter.CornerRadius().TopLeft == 8,
                "the presenter which paints hover still has square corners");
        require(!active.FindName(L"CompactCopyDevice"), "copy is still in the quick toolbar");
        const auto toolbar = active.FindName(L"CompactActionBar").as<Grid>();
        require(toolbar.Background() && toolbar.BorderThickness().Bottom == 0 &&
                    toolbar.CornerRadius().TopLeft == 8,
                "toolbar lost its rounded background or retained a bottom border");
        const auto hover = Media::VisualTreeHelper::GetChild(painter, 0).as<Border>();
        const auto hoverBounds = hover.TransformToVisual(active).TransformBounds(
            {0, 0, static_cast<float>(hover.ActualWidth()),
             static_cast<float>(hover.ActualHeight())});
        const auto toolbarBounds = toolbar.TransformToVisual(active).TransformBounds(
            {0, 0, static_cast<float>(toolbar.ActualWidth()),
             static_cast<float>(toolbar.ActualHeight())});
        require(std::abs(toolbarBounds.X - hoverBounds.X) < 0.75f &&
                    std::abs(toolbarBounds.Y - hoverBounds.Y) < 0.75f &&
                    std::abs(toolbarBounds.Width - hoverBounds.Width) < 0.75f,
                "toolbar edges do not align with the native hover background");
        const auto title = active.FindName(L"CompactDeviceMetadata").as<TextBlock>();
        require(title.TextWrapping() == TextWrapping::NoWrap && title.MaxLines() == 1 &&
                    std::wstring_view{title.Text()}.find(L"Device 2") == std::wstring_view::npos,
                "toolbar title wraps or repeats the device name");
        require(peer.as<Grid>().Background().as<Media::SolidColorBrush>().Color().A == 0 &&
                    !peer.FindName(L"CompactSelectionSurface"),
                "device card has a persistent background outside hover");
        const auto blur =
            Microsoft::UI::Xaml::Hosting::ElementCompositionPreview::GetElementChildVisual(
                trayFlyoutContent.FindName(L"CompactFocusBackdrop").as<UIElement>())
                .as<Microsoft::UI::Composition::SpriteVisual>();
        const auto captured = blur.Brush()
                                  .as<Microsoft::UI::Composition::CompositionEffectBrush>()
                                  .GetSourceParameter(L"Content")
                                  .as<Microsoft::UI::Composition::CompositionSurfaceBrush>()
                                  .Surface()
                                  .as<Microsoft::UI::Composition::CompositionVisualSurface>();
        const auto contentHost =
            Microsoft::UI::Xaml::Hosting::ElementCompositionPreview::GetElementVisual(
                trayFlyoutContent.FindName(L"CompactContentHost").as<UIElement>());
        require(captured.SourceVisual() ==
                        Microsoft::UI::Xaml::Hosting::ElementCompositionPreview::GetElementVisual(
                            trayFlyoutContent.FindName(L"CompactContent").as<UIElement>()) &&
                    static_cast<bool>(contentHost.Clip()) == (blur.Opacity() > 0),
                "focus blur and clear-content clipping disagree");
        if (const auto clip = contentHost.Clip())
        {
            contentHost.Clip(nullptr);
            RefreshTrayFlyout();
            require(contentHost.Clip() == clip,
                    "unchanged focus bounds failed to restore a released effects clip");
        }
        require(
            static_cast<bool>(blur.Clip()
                                  .as<Microsoft::UI::Composition::CompositionGeometricClip>()
                                  .Geometry()
                                  .try_as<Microsoft::UI::Composition::CompositionPathGeometry>()) &&
                compactFocusBounds.Width > 0 && compactFocusBounds.Height > 0,
            "continuous focus glass has no clear cutout around the active device");
        const auto compactMenu =
            active.FindName(L"CompactMoreDevice").as<Button>().Flyout().as<MenuFlyout>();
        const auto fullMenu = DeviceRows()
                                  .Children()
                                  .GetAt(2)
                                  .as<FrameworkElement>()
                                  .FindName(L"CardMore")
                                  .as<Button>()
                                  .Flyout()
                                  .as<MenuFlyout>();
        require(compactMenu.Items().Size() == fullMenu.Items().Size(),
                "full/compact actions diverged");
        require(
            compactMenu.Items().GetAt(compactMenu.Items().Size() - 1).as<MenuFlyoutItem>().Name() ==
                L"DeviceIgnoreMenu",
            "shared menu has no persistent ignore action");
        SetCompactActiveDevice(L"1");
        require(active.FindName(L"CompactActionBar").as<UIElement>().Visibility() ==
                    Visibility::Collapsed,
                "switching devices kept the previous toolbar open");
        SetCompactActiveDevice(L"");
        auto original = trayFlyoutDevices.Items().GetAt(2);
        auto state = JsonObject::Parse(latestState.Stringify());
        auto device = state.GetNamedArray(L"devices").GetObjectAt(2);
        auto battery = device.GetNamedObject(L"battery");
        battery.Insert(L"percent", JsonValue::CreateNumberValue(37));
        battery.Insert(L"display", JsonValue::CreateStringValue(L"37%"));
        device.Insert(L"battery", battery);
        ReceiveState(to_string(state.Stringify()));
        require(trayFlyoutDevices.Items().GetAt(2) == original &&
                    original.as<FrameworkElement>()
                            .FindName(L"CompactDevicePercent")
                            .as<TextBlock>()
                            .Text() == L"37%",
                "battery update rebuilt a row or failed to update its value");
        toggle();
        break;
    }
    case 4:
        require(!compactExpanded && trayFlyoutDevices.Items().Size() == 5,
                "collapse arrow did not restore the first five devices");
        toggle();
        ShowTrayFlyout();
        require(!trayFlyoutWindow && !AppWindow().IsVisible(),
                "second tray activation did not dismiss compact");
        break;
    case 5:
        ShowTrayFlyout();
        require(trayFlyoutWindow && compactExpanded && trayFlyoutDevices.Items().Size() == 6,
                "reopening forgot the expanded preference");
        toggle();
        CloseTrayFlyout();
        ShowTrayFlyout();
        require(!trayFlyoutWindow, "deactivation/click pair immediately reopened the flyout");
        break;
    case 6: {
        const RECT updated{-1200, 500, -1180, 524};
        require(
            ReceiveStatePacket(9, {reinterpret_cast<char const *>(&updated), sizeof(updated)}) &&
                hasAnchor && anchor.left == updated.left && anchor.top == updated.top,
            "reused frontend ignored a new tray anchor");
        require(!ReceiveStatePacket(9, "invalid") && anchor.left == updated.left,
                "malformed anchor changed placement state");
        hasAnchor = false;
        ShowTrayFlyout();
        snapshot(40);
        toggle();
        break;
    }
    case 7: {
        require(trayFlyoutDevices.Items().Size() == 40, "expanded list dropped devices");
        trayFlyoutContent.UpdateLayout();
        HWND popup{};
        trayFlyoutWindow.as<IWindowNative>()->get_WindowHandle(&popup);
        RECT bounds{};
        MONITORINFO monitor{};
        monitor.cbSize = sizeof(monitor);
        require(GetWindowRect(popup, &bounds) &&
                    GetMonitorInfoW(MonitorFromWindow(popup, MONITOR_DEFAULTTONEAREST), &monitor) &&
                    bounds.left >= monitor.rcWork.left && bounds.right <= monitor.rcWork.right &&
                    bounds.top >= monitor.rcWork.top && bounds.bottom <= monitor.rcWork.bottom &&
                    bounds.bottom - bounds.top >= monitor.rcWork.bottom - monitor.rcWork.top -
                                                      20 * (GetDpiForWindow(popup) / 96.0) &&
                    trayFlyoutDevices.ActualHeight() < 40 * 60,
                "many devices escaped the screen instead of scrolling");
        auto animated = JsonObject::Parse(latestState.Stringify());
        animated.Insert(L"reduce_motion", JsonValue::CreateBooleanValue(false));
        ReceiveState(to_string(animated.Stringify()));
        SetCompactActiveDevice(L"2");
        if (CompactAnimationsEnabled())
            require(static_cast<bool>(compactMotions.at(L"2").animation),
                    "toolbar did not start its height transition");
        const auto scroll = Automation::Peers::ListViewAutomationPeer{trayFlyoutDevices}
                                .GetPattern(Automation::Peers::PatternInterface::Scroll)
                                .as<Automation::Provider::IScrollProvider>();
        require(scroll.VerticallyScrollable(), "screen-height list has no vertical scrolling");
        scroll.SetScrollPercent(-1, 100);
        break;
    }
    case 8: {
        const auto scroll = Automation::Peers::ListViewAutomationPeer{trayFlyoutDevices}
                                .GetPattern(Automation::Peers::PatternInterface::Scroll)
                                .as<Automation::Provider::IScrollProvider>();
        require(scroll.VerticalScrollPercent() >= 99,
                "last devices cannot be reached by scrolling");
        require(compactActiveDevice.empty() &&
                    !unbox_value_or<bool>(trayFlyoutContent.FindName(L"CompactFocusBackdrop")
                                              .as<FrameworkElement>()
                                              .Tag(),
                                          true) &&
                    !Microsoft::UI::Xaml::Hosting::ElementCompositionPreview::GetElementVisual(
                         trayFlyoutContent.FindName(L"CompactContentHost").as<UIElement>())
                         .Clip(),
                "scrolling the active device out of view left a zero-area focus cutout");
        snapshot(1);
        auto state = JsonObject::Parse(latestState.Stringify());
        auto device = state.GetNamedArray(L"devices").GetObjectAt(0);
        JsonObject battery;
        battery.Insert(L"value_kind", JsonValue::CreateStringValue(L"unknown"));
        battery.Insert(L"display", JsonValue::CreateStringValue(Text(L"BatteryLow")));
        battery.Insert(L"fresh", JsonValue::CreateBooleanValue(true));
        battery.Insert(L"presence", JsonValue::CreateStringValue(L"present"));
        battery.Insert(L"power", JsonValue::CreateNullValue());
        battery.Insert(L"source_cache", JsonValue::CreateBooleanValue(false));
        battery.Insert(L"tone", JsonValue::CreateStringValue(L"unknown"));
        device.Insert(L"battery", battery);
        ReceiveState(to_string(state.Stringify()));
        auto row = trayFlyoutDevices.Items().GetAt(0).as<FrameworkElement>();
        require(compactExpanded && expand().Visibility() == Visibility::Collapsed &&
                    row.FindName(L"CompactDevicePercent").as<TextBlock>().Text() ==
                        Text(L"BatteryLow") &&
                    row.FindName(L"CompactDeviceProgress").as<UIElement>().Visibility() ==
                        Visibility::Collapsed &&
                    row.FindName(L"CompactChargingGlyph").as<UIElement>().Visibility() ==
                        Visibility::Collapsed,
                "unknown battery invented a percentage or charging state");
        break;
    }
    case 9: {
        snapshot(0);
        require(trayFlyoutDevices.Items().Size() == 0 &&
                    trayFlyoutContent.FindName(L"CompactEmptyState").as<UIElement>().Visibility() ==
                        Visibility::Visible,
                "empty state retained the previous device");
        auto restored = JsonObject::Parse(latestState.Stringify());
        JsonObject ignored;
        ignored.Insert(L"id", JsonValue::CreateStringValue(L"ignored-fixture"));
        ignored.Insert(L"name", JsonValue::CreateStringValue(L"Ignored fixture"));
        JsonArray ignoredList;
        ignoredList.Append(ignored);
        restored.Insert(L"ignored_devices", ignoredList);
        ReceiveState(to_string(restored.Stringify()));
        require(IgnoredDevicesSection().Visibility() == Visibility::Visible &&
                    IgnoredDeviceRows().Items().Size() == 1,
                "settings has no restore entry for a persisted ignored device");
        OpenFromTray(1);
        require(!trayFlyoutWindow && AppWindow().IsVisible() && settingsPage,
                "right-menu settings failed to open the full window");
        break;
    }
    case 10: {
        auto animated = JsonObject::Parse(latestState.Stringify());
        animated.Insert(L"reduce_motion", JsonValue::CreateBooleanValue(false));
        ReceiveState(to_string(animated.Stringify()));
        ShowTrayFlyout();
        require(trayFlyoutWindow && AppWindow().IsVisible() && settingsPage,
                "compact activation replaced an existing settings window");
        if (CompactAnimationsEnabled())
        {
            const auto target = compactWindowPosition;
            auto sample = DispatcherQueue().CreateTimer();
            sample.Interval(std::chrono::milliseconds(120));
            sample.IsRepeating(false);
            sample.Tick([weak = get_weak(), target, require](auto const &clock, auto const &) {
                clock.Stop();
                if (auto self = weak.get(); self && self->trayFlyoutWindow)
                {
                    require(self->compactWindowMotion && self->compactWindowMotion.IsRunning(),
                            "window entry has no native slide animation");
                    const auto moved = self->trayFlyoutWindow.AppWindow().Position();
                    require(moved.X != target.X || moved.Y != target.Y,
                            "entry did not move the native window between frames");
                }
            });
            sample.Start();
        }
        break;
    }
    case 11: {
        require(!compactRevealPending, "compact window never revealed");
        require(!compactWindowMotion || !compactWindowMotion.IsRunning(),
                "entry animation did not settle");
        const auto position = trayFlyoutWindow.AppWindow().Position();
        require(position.X == compactWindowPosition.X && position.Y == compactWindowPosition.Y,
                "entry settled outside the anchored position");
        const auto flyout = trayFlyoutWindow;
        CloseTrayFlyout();
        require(AppWindow().IsVisible(), "compact dismissal hid the existing main window");
        if (CompactAnimationsEnabled())
        {
            require(compactWindowMotion && compactWindowMotion.IsRunning(),
                    "window exit has no native slide animation");
            auto sample = DispatcherQueue().CreateTimer();
            sample.Interval(std::chrono::milliseconds(80));
            sample.IsRepeating(false);
            sample.Tick([flyout, position, require](auto const &clock, auto const &) {
                clock.Stop();
                const auto moved = flyout.AppWindow().Position();
                require(moved.X != position.X || moved.Y != position.Y,
                        "exit did not move the native window between frames");
            });
            sample.Start();
        }
        break;
    }
    case 12: {
        require(!compactWindowMotion || !compactWindowMotion.IsRunning(),
                "exit animation did not complete");
        snapshot(6);
        auto state = JsonObject::Parse(latestState.Stringify());
        state.Insert(L"compact_expanded", JsonValue::CreateBooleanValue(false));
        state.Insert(L"reduce_motion", JsonValue::CreateBooleanValue(false));
        ReceiveState(to_string(state.Stringify()));
        ShowTrayFlyout();
        require(!compactExpanded && trayFlyoutDevices.Items().Size() == 5,
                "host snapshot did not restore the saved collapsed preference");
        SetCompactActiveDevice(L"2");
        break;
    }
    case 13: {
        const auto row = trayFlyoutDevices.Items().GetAt(2).as<FrameworkElement>();
        const auto viewport = row.FindName(L"CompactMetadataViewport").as<ScrollViewer>();
        require(viewport.ScrollableWidth() > 0,
                "long metadata must remain available through native horizontal scrolling");
        viewport.ChangeView(
            box_value(viewport.ScrollableWidth()).as<Windows::Foundation::IReference<double>>(),
            nullptr, nullptr, true);
        break;
    }
    case 14: {
        const auto row = trayFlyoutDevices.Items().GetAt(2).as<FrameworkElement>();
        const auto viewport = row.FindName(L"CompactMetadataViewport").as<ScrollViewer>();
        require(std::abs(viewport.HorizontalOffset() - viewport.ScrollableWidth()) < 1,
                "the end of long metadata cannot be reached");
        SetCompactActiveDevice(L"1");
        require(row.FindName(L"CompactDeviceMetadata").as<TextBlock>().Translation().x == 0,
                "metadata moves independently of the user's scroll position");
        SetCompactActiveDevice(L"");
        break;
    }
    case 15:
        require(!Microsoft::UI::Xaml::Hosting::ElementCompositionPreview::GetElementVisual(
                     trayFlyoutContent.FindName(L"CompactContentHost").as<UIElement>())
                     .Clip(),
                "dismissing focus did not restore the original content");
        std::fputs("WinUI compact passed\n", stdout);
        std::fflush(stdout);
        if (keepOpen)
        {
            timer.Stop();
            snapshot(40);
            auto state = JsonObject::Parse(latestState.Stringify());
            state.Insert(L"reduce_motion", JsonValue::CreateBooleanValue(false));
            ReceiveState(to_string(state.Stringify()));
            break;
        }
        Close();
        break;
    default:
        require(false, "compact smoke reached an unexpected step");
        break;
    }
}
} // namespace winrt::PowerDockUI::implementation
