#include "pch.h"
#include "CommandLine.h"
#include "Diagnostics.h"
#include "HostProtocol.h"
#include "MainWindow.xaml.h"
#include "SettingsCatalog.h"
#include <cstdio>
#include <winrt/Microsoft.UI.Xaml.Automation.Peers.h>
#include <winrt/Microsoft.UI.Xaml.Automation.Provider.h>
#if __has_include("MainWindow.g.cpp")
#include "MainWindow.g.cpp" // NOLINT(bugprone-suspicious-include): XAML code-behind
#endif
using namespace winrt;
using namespace Microsoft::UI::Xaml;
using namespace Microsoft::UI::Xaml::Controls;
using namespace Windows::Data::Json;

namespace winrt::PowerDockUI::implementation
{
namespace
{
IInspectable LookupResource(ResourceDictionary const &dictionary, hstring const &key)
{
    if (auto value = dictionary.TryLookup(box_value(key)))
        return value;
    for (auto const &merged : dictionary.MergedDictionaries())
        if (auto value = LookupResource(merged, key))
            return value;
    return nullptr;
}
} // namespace
MainWindow::MainWindow()
{
    const auto &commandLine = CommandLine::Current();
    host = commandLine.host;
    parentPid = commandLine.parentPid;
    anchor = commandLine.anchor;
    hasAnchor = commandLine.hasAnchor;
    preview = commandLine.preview;
    keepOpen = commandLine.keepOpen;
    settingsPage = commandLine.settingsPage;
    compactOnly = commandLine.compactOnly;
    menuOnly = commandLine.menuOnly || compactOnly;
    frameProbe = commandLine.frameProbe;
    smokeTest = commandLine.smokeTest;
    smokeNavigation = commandLine.smokeNavigation;
    smokeCharging = commandLine.smokeCharging;
    smokeCompact = commandLine.smokeCompact;
    lightweight = compactOnly && !smokeCompact;
    auto previewTheme = ElementTheme::Default;
    if (commandLine.theme == CommandLine::Theme::Light)
        previewTheme = ElementTheme::Light;
    else if (commandLine.theme == CommandLine::Theme::Dark)
        previewTheme = ElementTheme::Dark;
    if (!host)
        preview = true;
    smokeUpdates = preview && commandLine.smokeUpdates;
    InitializeResources();
    if (lightweight)
    {
        // shortcut: suppress the generated x:Class loader; split out a compact Window if this path
        // grows.
        _contentLoaded = true;
        InitializeCompactComponent(previewTheme);
    }
    else
        InitializeFullComponent(previewTheme);
    InitializeLifecycle();
}
void MainWindow::InitializeResources()
{
    resourceManager = Microsoft::Windows::ApplicationModel::Resources::ResourceManager{
        Microsoft::Windows::ApplicationModel::Resources::ResourceLoader::
            GetDefaultResourceFilePath()};
    resources = resourceManager.MainResourceMap().GetSubtree(L"Resources");
    resourceContext = resourceManager.CreateResourceContext();
    locale = (GetUserDefaultUILanguage() & 0x3ff) == 4 ? L"zh-CN" : L"en-US";
    resourceContext.QualifierValues().Insert(L"Language", locale);
}
void MainWindow::InitializeFullComponent(ElementTheme previewTheme)
{
    InitializeComponent();
    Window window = *this;
    window.as<IWindowNative>()->get_WindowHandle(&hwnd);
    AppWindow().TitleBar().PreferredTheme(
        Microsoft::UI::Windowing::TitleBarTheme::UseDefaultAppMode);
    // The override exists only for isolated preview verification; production follows Windows.
    if (preview && previewTheme != ElementTheme::Default)
    {
        Root().RequestedTheme(previewTheme);
        AppWindow().TitleBar().PreferredTheme(previewTheme == ElementTheme::Dark
                                                  ? Microsoft::UI::Windowing::TitleBarTheme::Dark
                                                  : Microsoft::UI::Windowing::TitleBarTheme::Light);
    }
    // Configure the existing presenter before extending XAML into the title bar.
    // Replacing it afterwards can restore non-client frame defaults.
    auto presenter = AppWindow().Presenter().as<Microsoft::UI::Windowing::OverlappedPresenter>();
    presenter.IsResizable(true);
    presenter.IsMinimizable(true);
    presenter.IsMaximizable(true);
    ExtendsContentIntoTitleBar(true);
    SetTitleBar(AppTitleBar());
    AppWindow().TitleBar().PreferredHeightOption(
        Microsoft::UI::Windowing::TitleBarHeightOption::Tall);
    ApplyLabels();
    // Keep the named pages alive and reuse them through native content transitions.
    const auto battery = BatteryPage();
    const auto general = GeneralPanel();
    while (PageLayout().Children().Size() > 1)
        PageLayout().Children().RemoveAt(PageLayout().Children().Size() - 1);
    while (SettingsContent().Children().Size() > 1)
        SettingsContent().Children().RemoveAt(SettingsContent().Children().Size() - 1);
    PageHost().Content(battery);
    SettingsBodyHost().Content(general);
    SettingsPage().SelectedItem(GeneralNav());
    Root().SizeChanged([weak = get_weak()](auto const &, auto const &) {
        if (auto self = weak.get(); self && !self->closed)
        {
            self->LayoutDevices();
            self->RefreshTitleBarLayout();
        }
    });
    Root().Loaded([weak = get_weak()](auto const &, auto const &) {
        if (auto self = weak.get())
            self->DispatcherQueue().TryEnqueue([weak] {
                if (auto current = weak.get(); current && !current->closed)
                {
                    current->ApplyFrameTheme();
                }
            });
    });
    DeviceRows().SizeChanged([weak = get_weak()](auto const &, auto const &) {
        if (auto self = weak.get(); self && !self->closed)
            self->LayoutDevices();
    });
    const auto style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (style | WS_EX_APPWINDOW) & ~WS_EX_TOOLWINDOW);
    // Fixed Win32 buffer; truncation is reported by the API contract.
    std::array<wchar_t, 32768> modulePath{};
    GetModuleFileNameW(nullptr, modulePath.data(), static_cast<DWORD>(modulePath.size()));
    const auto iconPath =
        std::filesystem::path{modulePath.data()}.parent_path() / L"Assets" / L"PowerDock.ico";
    AppWindow().SetTitleBarIcon(iconPath.wstring());
    AppWindow().SetTaskbarIcon(iconPath.wstring());
    frameReady = true;
    ApplyFrameTheme();
    PlaceWindow();
    ShowPage(settingsPage);
    updating = false;
    if (frameProbe && preview)
    {
        Button probe;
        probe.Name(L"FrameProbeToggle");
        probe.Content(box_value(L"系统描边：品红色"));
        probe.HorizontalAlignment(HorizontalAlignment::Right);
        probe.VerticalAlignment(VerticalAlignment::Top);
        probe.Margin({24, 0, 24, 0});
        Grid::SetRow(probe, 1);
        probe.Click([weak = get_weak()](Windows::Foundation::IInspectable const &sender,
                                        RoutedEventArgs const &) {
            if (auto self = weak.get())
            {
                self->frameMarker = !self->frameMarker;
                self->ApplyFrameTheme();
                sender.as<Button>().Content(
                    box_value(self->frameMarker ? L"系统描边：品红色" : L"系统描边：隐藏"));
            }
        });
        Root().Children().Append(probe);
        Title(L"PowerDock — frame diagnostic");
    }
    auto accelerator = [this](Windows::System::VirtualKey key,
                              Windows::System::VirtualKeyModifiers modifiers, auto action) {
        Input::KeyboardAccelerator value;
        value.Key(key);
        value.Modifiers(modifiers);
        value.Invoked([weak = get_weak(),
                       action](auto const &, Input::KeyboardAcceleratorInvokedEventArgs const &e) {
            if (auto self = weak.get())
            {
                action(*self);
                e.Handled(true);
            }
        });
        Root().KeyboardAccelerators().Append(value);
    };
    accelerator(Windows::System::VirtualKey::F5, Windows::System::VirtualKeyModifiers::None,
                [](auto &self) { self.SendCommand(HostProtocol::CommandRefresh); });
    accelerator(Windows::System::VirtualKey::F1, Windows::System::VirtualKeyModifiers::None,
                [](auto &self) { self.NavigatePage(2); });
    accelerator(static_cast<Windows::System::VirtualKey>(VK_OEM_COMMA),
                Windows::System::VirtualKeyModifiers::Control, [](auto &self) {
                    self.SettingsPage().SelectedItem(self.GeneralNav());
                    self.ShowPage(true);
                });
    Root().KeyDown([weak = get_weak()](auto const &, Input::KeyRoutedEventArgs const &e) {
        if (auto self = weak.get(); self && e.Key() == Windows::System::VirtualKey::Escape)
        {
            e.Handled(true);
            self->Close();
        }
    });
}
void MainWindow::InitializeCompactComponent(ElementTheme previewTheme)
{
    Root(Grid{});
    ResourceDictionary compactResources;
    Application::LoadComponent(compactResources,
                               Windows::Foundation::Uri{L"ms-appx:///CompactResources.xaml"},
                               Controls::Primitives::ComponentResourceLocation::Application);
    Root().Resources().MergedDictionaries().Append(compactResources);
    Content(Root());
    Window window = *this;
    window.as<IWindowNative>()->get_WindowHandle(&hwnd);
    AppWindow().TitleBar().PreferredTheme(
        Microsoft::UI::Windowing::TitleBarTheme::UseDefaultAppMode);
    AppWindow().IsShownInSwitchers(false);
    if (preview && previewTheme != ElementTheme::Default)
        Root().RequestedTheme(previewTheme);
    const auto style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (style | WS_EX_TOOLWINDOW) & ~WS_EX_APPWINDOW);
    Title(Text(L"AppName"));
    updating = false;
}
void MainWindow::InitializeLifecycle()
{
    SetWindowSubclass(hwnd, Subclass, 1, reinterpret_cast<DWORD_PTR>(this));
    Root().ActualThemeChanged([weak = get_weak()](auto const &, auto const &) {
        if (auto self = weak.get())
        {
            self->ApplyFrameTheme();
            self->RefreshTrayFlyout();
        }
    });
    Closed([weak = get_weak()](auto const &, auto const &) {
        if (auto self = weak.get())
        {
            if (self->overlayTransparencyTimer)
                self->overlayTransparencyTimer.Stop();
            if (self->diagnosticsFeedbackTimer)
                self->diagnosticsFeedbackTimer.Stop();
            if (self->overlayTransparencyPending)
            {
                self->overlayTransparencyPending = false;
                self->PatchPreference(L"overlay_transparency",
                                      JsonValue::CreateNumberValue(self->overlayTransparencyValue));
            }
            self->closed = true;
            if (self->timer)
                self->timer.Stop();
            if (self->host)
                PostMessageW(self->host, HostProtocol::UiClosedMessage,
                             reinterpret_cast<WPARAM>(self->hwnd), 0);
            Application::Current().Exit();
        }
    });
    timer = DispatcherTimer();
    UpdateTimerCadence();
    timer.Tick([weak = get_weak()](auto const &, auto const &) {
        if (auto self = weak.get(); self && !self->closed)
        {
            if (self->smokeUpdates)
            {
                self->AdvanceUpdateSmoke();
                return;
            }
            if (self->smokeCompact)
            {
                self->AdvanceCompactSmoke();
                return;
            }
            if (self->smokeCharging)
            {
                self->AdvanceChargingSmoke();
                return;
            }
            if (self->smokeNavigation)
            {
                self->AdvanceNavigationSmoke();
                return;
            }
            if (self->smokeTest && self->lightweight)
            {
                self->AdvanceLightweightSmoke();
                return;
            }
            if (self->smokeTest && ++self->smokeTicks >= 4)
            {
                std::fputs("WinUI startup passed\n", stdout);
                std::fflush(stdout);
                self->Close();
                return;
            }
            if (self->chargingFeedbackActive)
                self->RefreshChargingPresentation();
            if (self->host && !self->ParentAlive())
            {
                self->Close();
                return;
            }
        }
    });
    timer.Start();
    Activated([weak = get_weak()](auto const &, WindowActivatedEventArgs const &e) {
        if (auto self = weak.get();
            self && e.WindowActivationState() != WindowActivationState::Deactivated)
        {
            self->hasActivated = true;
            self->ApplyFrameTheme();
            if (self->host && self->ParentAlive())
                PostMessageW(self->host, HostProtocol::UiRegisterMessage,
                             reinterpret_cast<WPARAM>(self->hwnd), 0);
        }
    });
    if (host && ParentAlive())
        PostMessageW(host, HostProtocol::UiRegisterMessage, reinterpret_cast<WPARAM>(hwnd), 0);
}
IInspectable MainWindow::Resource(hstring const &key)
{
    return LookupResource(Root().Resources(), key);
}
void MainWindow::ApplyContentTheme(hstring const &theme)
{
    const auto requested = theme == L"light"  ? ElementTheme::Light
                           : theme == L"dark" ? ElementTheme::Dark
                                              : ElementTheme::Default;
    if (Root().RequestedTheme() != requested)
        Root().RequestedTheme(requested);
}
MainWindow::~MainWindow()
{
    if (hwnd)
        RemoveWindowSubclass(hwnd, Subclass, 1);
}
LRESULT CALLBACK MainWindow::Subclass(HWND window, UINT message, WPARAM wp, LPARAM lp, UINT_PTR,
                                      DWORD_PTR reference)
{
    // SetWindowSubclass owns this pointer for the lifetime of the window.
    auto self =
        reinterpret_cast<MainWindow *>( // NOLINT(performance-no-int-to-ptr): DWORD_PTR round-trip.
            reference);
    if (message == WM_NCDESTROY)
    {
        RemoveWindowSubclass(window, Subclass, 1);
        self->hwnd = nullptr;
        return DefSubclassProc(window, message, wp, lp);
    }
    if (self->closed && (message == WM_COPYDATA || message == HostProtocol::UiPageMessage))
        return FALSE;
    if ((message == WM_STYLECHANGED && static_cast<int>(wp) == GWL_STYLE) || message == WM_SIZE)
    {
        auto lifetime = self->get_strong();
        const auto result = DefSubclassProc(window, message, wp, lp);
        lifetime->ApplyFrameTheme();
        if (message == WM_SIZE && lifetime->frameReady && !lifetime->closed)
        {
            lifetime->LayoutDevices();
            lifetime->RefreshTitleBarLayout();
        }
        return result;
    }
    if (message == WM_COPYDATA && self->host && wp == reinterpret_cast<WPARAM>(self->host) &&
        self->ParentAlive())
    {
        // WM_COPYDATA guarantees LPARAM points at a COPYDATASTRUCT.
        // NOLINTNEXTLINE(performance-no-int-to-ptr): WM_COPYDATA contract.
        auto data = reinterpret_cast<COPYDATASTRUCT const *>(lp);
        if (data && data->lpData)
        {
            try
            {
                return self->ReceiveStatePacket(
                    data->dwData, {static_cast<char const *>(data->lpData), data->cbData});
            }
            catch (hresult_error const &error)
            {
                self->pendingState.clear();
                OutputDebugStringW(error.message().c_str());
                return FALSE;
            }
            catch (...)
            {
                // Win32 callbacks must not let an unknown exception unwind into user32.
                self->pendingState.clear();
                OutputDebugStringW(L"Rejected frontend state at the Win32 boundary.");
                return FALSE;
            }
        }
        return FALSE;
    }
    if (message == HostProtocol::UiPageMessage)
    {
        if (wp == 2)
            self->ShowTrayMenu();
        else if (wp == 3)
            self->ShowTrayFlyout();
        else
            self->OpenFromTray(wp == 0 ? 0 : 1);
        return 0;
    }
    if (message == WM_GETMINMAXINFO && lp)
    {
        const auto result = DefSubclassProc(window, message, wp, lp);
        // WM_GETMINMAXINFO guarantees LPARAM points at a MINMAXINFO.
        // NOLINTNEXTLINE(performance-no-int-to-ptr): WM_GETMINMAXINFO contract.
        auto info = reinterpret_cast<MINMAXINFO *>(lp);
        const double scale = GetDpiForWindow(window) / 96.0;
        info->ptMinTrackSize =
            POINT{static_cast<LONG>(360 * scale), static_cast<LONG>(400 * scale)};
        return result;
    }
    if (message == WM_SETTINGCHANGE || message == WM_THEMECHANGED || message == WM_SYSCOLORCHANGE)
        self->ApplyFrameTheme();
    return DefSubclassProc(window, message, wp, lp);
}
void MainWindow::RefreshClick(IInspectable const &, RoutedEventArgs const &)
{
    SendCommand(HostProtocol::CommandRefresh);
}
void MainWindow::SettingsClick(IInspectable const &, RoutedEventArgs const &)
{
    NavigatePage(1);
}
void MainWindow::BackClick(IInspectable const &, RoutedEventArgs const &)
{
    NavigatePage(0);
}

void MainWindow::TestNotificationClick(IInspectable const &, RoutedEventArgs const &)
{
    SendCommand(HostProtocol::CommandTestNotice);
}

void MainWindow::ThresholdChanged(IInspectable const &, SelectionChangedEventArgs const &)
{
    if (!updating)
    {
        int selected = ThresholdChoice().SelectedIndex();
        if (selected >= 0 &&
            static_cast<size_t>(selected) < SettingsCatalog::AlertThresholds.size())
            PatchSettings({{L"threshold", JsonValue::CreateNumberValue(
                                              SettingsCatalog::AlertThresholds[selected])}});
    }
}
void MainWindow::IntervalChanged(IInspectable const &, SelectionChangedEventArgs const &)
{
    if (!updating)
    {
        int selected = IntervalChoice().SelectedIndex();
        if (selected >= 0 && static_cast<size_t>(selected) < SettingsCatalog::PollIntervals.size())
            PatchSettings({{L"interval_secs", JsonValue::CreateNumberValue(
                                                  SettingsCatalog::PollIntervals[selected])}});
    }
}
void MainWindow::StartupChanged(IInspectable const &, RoutedEventArgs const &)
{
    if (!updating)
        PatchSettings({{L"startup", JsonValue::CreateBooleanValue(StartupSwitch().IsOn())}});
}
void MainWindow::SortClick(IInspectable const &sender, RoutedEventArgs const &)
{
    if (!updating)
    {
        const auto tag = unbox_value<hstring>(sender.as<RadioMenuFlyoutItem>().Tag());
        const auto &key =
            tag == L"battery" || tag == L"type" || tag == L"charging" ? L"sort_by" : L"sort_order";
        PatchSettings({{key, JsonValue::CreateStringValue(tag)}});
    }
}
bool MainWindow::PatchSettings(std::initializer_list<std::pair<std::wstring, IJsonValue>> values)
{
    if (updating || preview || !ParentAlive())
        return false;
    JsonObject operation;
    operation.Insert(L"operation", JsonValue::CreateStringValue(L"settings_set"));
    for (auto const &[name, value] : values)
        operation.Insert(name, value);
    return SendOperation(operation, HostProtocol::PreferencePatch, 200).value_or(0) == 1;
}
} // namespace winrt::PowerDockUI::implementation
