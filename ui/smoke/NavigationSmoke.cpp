#include "pch.h"
#include "Diagnostics.h"
#include "DeviceState.h"
#include "MainWindow.xaml.h"
#include <cstdio>
#include <winrt/Microsoft.UI.Xaml.Automation.Peers.h>
#include <winrt/Microsoft.UI.Xaml.Automation.Provider.h>
using namespace winrt;
using namespace Microsoft::UI::Xaml;
using namespace Microsoft::UI::Xaml::Controls;
using namespace Windows::Data::Json;
namespace winrt::PowerDockUI::implementation
{
void MainWindow::AdvanceNavigationSmoke()
{
    auto self = this;
    const auto require = [](bool condition, char const *message) {
        if (!condition)
        {
            std::fprintf(stderr, "Navigation regression: %s\n", message);
            std::fflush(stderr);
            std::exit(EXIT_FAILURE);
        }
    };
    const auto settingsVisible = [&] {
        return self->SettingsPage().Visibility() == Visibility::Visible &&
               self->BatteryPage().Visibility() == Visibility::Collapsed &&
               self->Title() == self->Text(L"Settings");
    };
    std::fprintf(stdout, "Navigation step %d\n", self->smokeTicks + 1);
    std::fflush(stdout);
    switch (++self->smokeTicks)
    {
    case 1:
        self->OpenFromTray(1);
        break;
    case 2:
        require(settingsVisible(), "cold menu did not open settings");
        self->ShowTrayMenu();
        break;
    case 3:
        self->OpenFromTray(1);
        break;
    case 4:
        require(settingsVisible(), "warm menu did not preserve settings");
        self->SettingsPage().SelectedItem(self->NotificationsNav());
        break;
    case 5: {
        require(self->NotificationsPanel().Visibility() == Visibility::Visible, "notification tab");
        const auto initialSize = self->AppWindow().Size();
        self->SettingsPage().SelectedItem(self->GeneralNav());
        const auto general = self->GeneralPanel();
        const auto scale = GetDpiForWindow(hwnd) / 96.0;
        self->AppWindow().Resize({static_cast<int32_t>(360 * scale), initialSize.Height});
        self->Root().UpdateLayout();
        const auto label = self->LanguageRow().Children().GetAt(0).as<FrameworkElement>();
        const auto choice = self->LanguageChoice();
        const auto choiceBounds =
            choice.TransformToVisual(self->LanguageRow()).TransformPoint({0, 0});
        const auto labelBounds =
            label.TransformToVisual(self->LanguageRow()).TransformPoint({0, 0});
        require(choiceBounds.Y >= labelBounds.Y + label.ActualHeight() &&
                    choiceBounds.X + choice.ActualWidth() <= self->LanguageRow().ActualWidth() + 1,
                "narrow settings overlap their labels or clip the selector");
        require(self->DiagnosticsActions().ColumnDefinitions().Size() == 3,
                "diagnostics actions must stay on one row");
        require(self->DiagnosticsActions().HorizontalAlignment() == HorizontalAlignment::Right,
                "diagnostics actions must stay aligned to the lower-right edge");
        self->AppWindow().Resize({static_cast<int32_t>(1200 * scale), initialSize.Height});
        self->Root().UpdateLayout();
        const auto wideContentLeft = self->SettingsContent()
                                         .TransformToVisual(self->SettingsScroll())
                                         .TransformPoint({0, 0})
                                         .X;
        require(wideContentLeft >= -1 && wideContentLeft <= 1 &&
                    self->SettingsContent().ActualWidth() <= 721,
                "wide settings content must stay left aligned");
        self->SettingsPage().SelectedItem(self->AboutNav());
        self->SettingsPage().SelectedItem(self->GeneralNav());
        require(self->GeneralPanel() == general && self->SettingsBodyHost().Content() == general &&
                    self->PageHost().Content() == self->SettingsPage(),
                "rapid navigation recreated a page or retained the wrong content");
        self->AppWindow().Resize(initialSize);
        self->SettingsPage().SelectedItem(self->AboutNav());
        self->Root().UpdateLayout();
        const auto collapsedDiagnosticsWidth = self->DiagnosticsExpander().ActualWidth();
        const auto previousLogs = self->RecentLogText().Text();
        const auto previousLogVisibility = self->RecentLogCard().Visibility();
        const auto diagnosticsWasExpanded = self->DiagnosticsExpander().IsExpanded();
        self->RecentLogText().Text(
            L"WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW"
            L"WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW");
        self->RecentLogCard().Visibility(Visibility::Visible);
        self->DiagnosticsExpander().IsExpanded(true);
        self->Root().UpdateLayout();
        const auto expandedDiagnosticsWidth = self->DiagnosticsExpander().ActualWidth();
        require(expandedDiagnosticsWidth >= collapsedDiagnosticsWidth - 1 &&
                    expandedDiagnosticsWidth <= collapsedDiagnosticsWidth + 1 &&
                    expandedDiagnosticsWidth <= self->SettingsContent().ActualWidth() + 1,
                "diagnostics content changed the settings column width");
        self->AppWindow().Resize({static_cast<int32_t>(360 * scale), initialSize.Height});
        self->Root().UpdateLayout();
        const auto actionsWidth = self->DiagnosticsActions().ActualWidth();
        require(actionsWidth <= self->DiagnosticsExpander().ActualWidth() + 1,
                "narrow diagnostics actions exceed the settings column");
        for (const auto &child : self->DiagnosticsActions().Children())
        {
            const auto button = child.as<FrameworkElement>();
            const auto bounds =
                button.TransformToVisual(self->DiagnosticsActions()).TransformPoint({0, 0});
            require(bounds.X >= -1 && bounds.X + button.ActualWidth() <= actionsWidth + 1,
                    "a diagnostics action is clipped outside its row");
        }
        self->AppWindow().Resize(initialSize);
        self->Root().UpdateLayout();
        self->DiagnosticsExpander().IsExpanded(diagnosticsWasExpanded);
        self->RecentLogText().Text(previousLogs);
        self->RecentLogCard().Visibility(previousLogVisibility);
        self->SettingsPage().SelectedItem(self->NotificationsNav());
        require(unbox_value<hstring>(ToolTipService::GetToolTip(self->StartupSwitch())) ==
                    self->Text(L"StartupDescription"),
                "startup explanation missing from tooltip");
        require(Automation::AutomationProperties::GetHelpText(self->MotionSwitch()) ==
                    self->Text(L"ReduceMotionDescription"),
                "reduce-motion explanation missing from help text");
        require(Automation::AutomationProperties::GetHelpText(self->BatteryPercentageSwitch()) ==
                    self->Text(L"ShowBatteryPercentageDescription"),
                "battery icon percentage explanation missing from help text");
        require(unbox_value<hstring>(ToolTipService::GetToolTip(self->ThresholdChoice())) ==
                    self->Text(L"ReminderDescription"),
                "default reminder explanation missing from tooltip");
        const auto original =
            self->latestState ? self->latestState : Windows::Data::Json::JsonObject{};
        auto state = Windows::Data::Json::JsonObject::Parse(original.Stringify());
        auto notice = Windows::Data::Json::JsonObject::Parse(
            L"{\"style\":\"overlay\",\"position\":\"bottom_left\",\"duration_secs\":10,\"monitor\":"
            L"\"primary\",\"transparency_percent\":45}");
        state.Insert(L"notification_preferences", notice);
        self->updating = true;
        self->UpdatePreferences(state);
        require(!self->BatteryPercentageSwitch().IsOn(),
                "battery icon percentage did not default to off");
        state.Insert(L"show_battery_percentage", JsonValue::CreateBooleanValue(true));
        self->UpdatePreferences(state);
        require(self->BatteryPercentageSwitch().IsOn(),
                "battery icon percentage did not reach the settings switch");
        require(self->CompactFlyoutSwitch().IsOn(), "compact tray flyout must default to on");
        for (const bool enabled : {false, true})
        {
            state.Insert(L"compact_enabled", JsonValue::CreateBooleanValue(enabled));
            self->UpdatePreferences(state);
            require(self->CompactFlyoutSwitch().IsOn() == enabled &&
                        !self->CompactFlyoutSwitch().IsEnabled(),
                    "compact tray preference did not reach the preview settings switch");
        }
        require(self->OverlayPreferencesPanel().Visibility() == Visibility::Visible,
                "overlay configuration hidden");
        self->Root().UpdateLayout();
        const auto fieldLeft = self->OverlayTransparencyField()
                                   .TransformToVisual(self->OverlayTransparencyRow())
                                   .TransformPoint({0, 0})
                                   .X;
        const auto sliderLeft = self->OverlayTransparencySlider()
                                    .TransformToVisual(self->OverlayTransparencyField())
                                    .TransformPoint({0, 0})
                                    .X;
        const auto selectorLeft = self->OverlayPositionChoice()
                                      .TransformToVisual(self->OverlayPositionRow())
                                      .TransformPoint({0, 0})
                                      .X;
        require(fieldLeft >= selectorLeft - 1 && fieldLeft <= selectorLeft + 1 && sliderLeft <= 1,
                "overlay transparency slider is not aligned with the settings column");
        require(self->OverlayPositionChoice().SelectedIndex() == 3 &&
                    self->OverlayMonitorChoice().SelectedIndex() == 1 &&
                    self->OverlayDurationChoice().SelectedIndex() == 2,
                "overlay configuration values");
        require(self->OverlayTransparencySlider().Value() == 45 &&
                    self->OverlayTransparencyValue().Text() == L"45%",
                "background transparency setting/label");
        require(self->NotificationAfterFullscreenHint().Visibility() == Visibility::Visible,
                "enabled fullscreen reminder hint missing");
        notice.Insert(L"after_fullscreen",
                      Windows::Data::Json::JsonValue::CreateBooleanValue(false));
        self->UpdatePreferences(state);
        require(self->NotificationAfterFullscreenHint().Visibility() == Visibility::Collapsed,
                "disabled fullscreen reminder kept its hint");
        notice.Insert(L"after_fullscreen",
                      Windows::Data::Json::JsonValue::CreateBooleanValue(true));
        self->UpdatePreferences(state);
        notice.Insert(L"style", Windows::Data::Json::JsonValue::CreateStringValue(L"windows"));
        self->UpdatePreferences(state);
        require(self->OverlayPreferencesPanel().Visibility() == Visibility::Collapsed,
                "Windows notifications retained overlay controls");
        auto idle = JsonObject::Parse(original.Stringify());
        idle.Insert(L"updates", JsonObject::Parse(L"{\"state\":\"idle\",\"managed\":false}"));
        idle.Insert(L"update_preferences", JsonObject{});
        self->UpdatePreferences(idle);
        require(self->UpdateCard().Visibility() == Visibility::Collapsed,
                "empty update card remained visible");
        require(self->SystemProxySwitch().IsOn(), "system proxy did not default to on");
        idle.Insert(L"update_preferences", JsonObject::Parse(L"{\"follow_system_proxy\":false}"));
        idle.Insert(L"updates", JsonObject::Parse(
                                    L"{\"state\":\"windows_connection_error\",\"managed\":false}"));
        self->UpdatePreferences(idle);
        require(self->UpdateCard().Visibility() == Visibility::Visible,
                "update status did not reveal its card");
        require(!self->SystemProxySwitch().IsOn(), "system proxy opt-out did not reach settings");
        require(self->UpdateStatusText().Text() == self->Text(L"UpdateWindowsConnectionError"),
                "Windows connection error was not localized");
        self->UpdatePreferences(original);
        self->updating = false;
        self->SettingsPage().SelectedItem(self->AboutNav());
        break;
    }
    case 6: {
        require(self->AboutPanel().Visibility() == Visibility::Visible, "about tab");
        require(self->AutoCheckRow().Visibility() == Visibility::Visible,
                "update options must stay visible");
        auto original = JsonObject::Parse(self->latestState ? self->latestState.Stringify()
                                                            : L"{\"version\":1}");
        std::string packet = R"({"version":1,"packet_fixture":")";
        packet.resize(32767, 'x');
        packet += "\xE7\x94\xB5";
        packet += R"("})";
        const std::string_view bytes{packet};
        require(!self->ReceiveStatePacket(7, bytes.substr(32768)),
                "state accepted a final packet without a start");
        require(self->ReceiveStatePacket(5, bytes.substr(0, 32768)),
                "state rejected the first packet");
        require(!self->latestState || !self->latestState.HasKey(L"packet_fixture"),
                "partial state leaked into presentation");
        require(self->ReceiveStatePacket(7, bytes.substr(32768)),
                "state rejected the final packet");
        auto text = self->latestState.GetNamedString(L"packet_fixture");
        require(std::wstring_view{text}.ends_with(L"\u7535"),
                "UTF-8 character split across packets was lost");
        require(self->ReceiveStatePacket(5, bytes.substr(0, 32768)),
                "state rejected an interrupted packet");
        require(self->ReceiveStatePacket(1, R"({"version":1})"),
                "single packet did not replace incomplete state");
        require(!self->ReceiveStatePacket(7, bytes.substr(32768)),
                "interrupted fragments were retained");
        original.Insert(L"locale", JsonValue::CreateStringValue(self->locale));
        auto state = JsonObject::Parse(
            L"{\"version\":1,\"devices\":[{\"id\":\"i18n-mouse\",\"name\":\"Mouse "
            L"%{percent}\",\"kind\":\"mouse\",\"battery\":{\"value_kind\":\"reported_percent\","
            L"\"percent\":15,\"display\":\"15%\",\"fresh\":true,\"presence\":\"present\","
            L"\"power\":\"Battery\",\"source_cache\":false,\"tone\":\"normal\"}}]}");
        const auto devices = state.GetNamedArray(L"devices");
        const auto first = devices.GetAt(0).GetObject();
        first.Insert(L"display_kind", JsonValue::CreateStringValue(L"headset"));
        first.Insert(L"kind_settings",
                     JsonObject::Parse(L"{\"choice\":\"headset\",\"token\":\"1\"}"));
        devices.Append(JsonObject::Parse(
            LR"({"id":"same-name-peer","name":"Mouse %{percent}","kind":"other","battery":{"value_kind":"reported_percent","percent":30,"display":"30%","fresh":true,"presence":"present","power":"Battery","source_cache":false,"tone":"normal"},"kind_settings":{"choice":"auto","token":"2","connection_only":true}})"));
        state.Insert(L"read_budget", JsonObject::Parse(L"{\"budget_deferred\":2}"));
        for (auto const &language : {L"en-US", L"zh-CN", L"en-US"})
        {
            const bool english = std::wstring_view{language} == L"en-US";
            state.Insert(L"locale", JsonValue::CreateStringValue(language));
            state.Insert(L"language", JsonValue::CreateStringValue(language));
            self->ReceiveState(to_string(state.Stringify()));
            require(std::wstring_view{self->FleetSummary().Text()}.find(self->Format(
                        L"BudgetDeferredCount", {{L"count", L"2"}})) != std::wstring_view::npos,
                    "deferred candidate summary missing or not localized");
            require(self->Title() == (english ? L"Settings" : L"设置"),
                    "localized native settings title");
            require(self->Root().Language() == language, "XAML language qualifier");
            require(self->LanguageChoice().SelectedIndex() == (english ? 2 : 1),
                    "language selection drift");
            require(self->Text(L"NotificationOverlay") ==
                        (english ? L"NVIDIA-style popup" : L"NVIDIA 风格弹窗"),
                    "NVIDIA popup style localization");
            require(
                self->BatteryPercentageLabel().Text() == self->Text(L"ShowBatteryPercentage") &&
                    Automation::AutomationProperties::GetName(self->BatteryPercentageSwitch()) ==
                        self->Text(L"ShowBatteryPercentage"),
                "battery icon percentage switch localization");
            require(self->AboutPanel().Visibility() == Visibility::Visible,
                    "language change reset settings tab");
            require(self->Format(L"NotificationBody",
                                 {{L"name", L"Mouse %{percent}"}, {L"percent", L"15"}}) ==
                        (english ? L"Mouse %{percent} is at 15%. Charge it soon."
                                 : L"Mouse %{percent} 电量 15%，请充电。"),
                    "interpolation modified literal device name");
            require(Automation::AutomationProperties::GetName(self->SettingsButton()) ==
                        self->Text(L"Settings"),
                    "language change retained old accessible name");
            require(unbox_value<hstring>(ToolTipService::GetToolTip(self->BackButton())) ==
                        self->Text(L"Back"),
                    "language change retained old tooltip");
            require(unbox_value<hstring>(
                        self->ThresholdChoice().Items().GetAt(2).as<ComboBoxItem>().Content()) ==
                        self->Format(L"BelowThreshold", {{L"value", L"20"}}),
                    "localized threshold choice");
            require(
                unbox_value<hstring>(
                    self->OverlayDurationChoice().Items().GetAt(2).as<ComboBoxItem>().Content()) ==
                    self->Format(L"DurationSeconds", {{L"value", L"10"}}),
                "localized duration choice");
            auto card = self->DeviceRows().Children().GetAt(0).as<FrameworkElement>();
            auto more = card.FindName(L"CardMore").as<Button>();
            require(card.FindName(L"CardName").as<TextBlock>().Text() == L"Mouse %{percent}",
                    "language change modified device name");
            const auto actions = more.Flyout().as<MenuFlyout>().Items();
            require(actions.GetAt(0).as<MenuFlyoutItem>().Text() == self->Text(L"RefreshDevice"),
                    "language change retained old device menu");
            const auto types = actions.GetAt(3).as<MenuFlyoutSubItem>();
            require(types.Text() == self->Format(L"DeviceTypeCurrent",
                                                 {{L"kind", self->Text(L"DeviceKindHeadset")}}),
                    "device type menu did not show the localized effective kind");
            const auto automatic = types.Items().GetAt(0).as<RadioMenuFlyoutItem>();
            const auto headset = types.Items().GetAt(4).as<RadioMenuFlyoutItem>();
            require(automatic.Text() == self->Format(L"DeviceTypeAutomatic",
                                                     {{L"kind", self->Text(L"DeviceKindMouse")}}) &&
                        !automatic.IsChecked() && headset.IsChecked(),
                    "detected and selected device types were mixed");
            require(headset.Icon().as<FontIcon>().Glyph() ==
                            card.FindName(L"CardGlyph").as<FontIcon>().Glyph() &&
                        headset.Text() == self->Text(L"DeviceKindHeadset"),
                    "selection did not use the matching headset icon and label");
            const auto peer = self->DeviceRows().Children().GetAt(1).as<FrameworkElement>();
            const auto peerTypes = peer.FindName(L"CardMore")
                                       .as<Button>()
                                       .Flyout()
                                       .as<MenuFlyout>()
                                       .Items()
                                       .GetAt(3)
                                       .as<MenuFlyoutSubItem>();
            const auto peerAutomatic = peerTypes.Items().GetAt(0).as<RadioMenuFlyoutItem>();
            require(peerAutomatic.IsChecked() && headset.IsChecked() &&
                        peerAutomatic.GroupName() != headset.GroupName(),
                    "same-name devices shared a device type selection");
            require(Automation::AutomationProperties::GetHelpText(peerTypes) ==
                        self->Text(L"DeviceTypeConnectionOnly"),
                    "connection-only device types need a localized scope description");
        }
        first.Insert(L"display_kind", JsonValue::CreateStringValue(L"mouse"));
        first.Insert(L"kind_settings", JsonObject::Parse(L"{\"choice\":\"auto\",\"token\":\"1\"}"));
        self->ReceiveState(to_string(state.Stringify()));
        const auto restored = self->DeviceRows().Children().GetAt(0).as<FrameworkElement>();
        const auto restoredType = restored.FindName(L"CardMore")
                                      .as<Button>()
                                      .Flyout()
                                      .as<MenuFlyout>()
                                      .Items()
                                      .GetAt(3)
                                      .as<MenuFlyoutSubItem>();
        require(restoredType.Items().GetAt(0).as<RadioMenuFlyoutItem>().IsChecked() &&
                    restored.FindName(L"CardGlyph").as<FontIcon>().Glyph() ==
                        self->DeviceKindGlyph(L"mouse"),
                "restoring automatic did not update the existing card");
        self->ShowDeviceTypeResult(std::nullopt);
        const auto feedback = self->DeviceTypeFeedback();
        require(feedback.IsOpen() && feedback.Severity() == InfoBarSeverity::Informational &&
                    feedback.Message() == self->Text(L"DeviceTypeUnconfirmed"),
                "an unconfirmed change needs visible feedback outside the card list");
        self->ReceiveState(to_string(state.Stringify()));
        require(feedback.IsOpen(), "a battery snapshot dismissed device type feedback");
        state.Insert(L"locale", JsonValue::CreateStringValue(L"zh-CN"));
        self->ReceiveState(to_string(state.Stringify()));
        require(feedback.IsOpen() && feedback.Message() == self->Text(L"DeviceTypeUnconfirmed"),
                "the open device type feedback retained the old language");
        self->ShowDeviceTypeResult(2);
        require(feedback.Severity() == InfoBarSeverity::Error &&
                    feedback.Message() == self->Text(L"DeviceTypeSaveFailed"),
                "an acknowledged save failure needs its own message");
        self->ShowDeviceTypeResult(0);
        require(feedback.Message() == self->Text(L"DeviceTypeUnavailable"),
                "an unavailable device needs its own message");
        self->ShowDeviceTypeResult(1);
        require(!feedback.IsOpen(), "a successful selection kept the old feedback open");
        self->ReceiveState(to_string(original.Stringify()));
        self->OpenFromTray(0);
        break;
    }
    case 7:
        require(self->BatteryPage().Visibility() == Visibility::Visible, "return to overview");
        self->Root().UpdateLayout();
        for (auto const &button :
             {self->RefreshButton(), self->SortButton(), self->SettingsButton()})
        {
            const auto icon = button.Content().as<FontIcon>();
            const auto padding = button.Padding();
            const auto border = button.BorderThickness();
            const auto contentHeight =
                button.ActualHeight() - padding.Top - padding.Bottom - border.Top - border.Bottom;
            require(icon.DesiredSize().Height <= contentHeight + .5,
                    "header icon exceeds content height");
            require(icon.ActualHeight() >= icon.DesiredSize().Height - .5,
                    "header icon vertically clipped");
            require(!icon.IsTextScaleFactorEnabled(), "fixed header icon scales beyond its button");
        }
        require(Automation::AutomationProperties::GetName(self->SettingsButton()) ==
                    self->Text(L"Settings"),
                "settings button localization");
        Automation::Peers::ButtonAutomationPeer{self->SettingsButton()}
            .GetPattern(Automation::Peers::PatternInterface::Invoke)
            .as<Automation::Provider::IInvokeProvider>()
            .Invoke();
        break;
    case 8:
        require(settingsVisible(), "header settings button did not open settings");
        require(self->BackButton().Visibility() == Visibility::Visible,
                "settings has no title-bar back button");
        self->Root().UpdateLayout();
        require(self->BackButton().TransformToVisual(self->Root()).TransformPoint({0, 0}).X >= 16,
                "title-bar back ignores content alignment inset");
        require(Automation::AutomationProperties::GetName(self->BackButton()) ==
                    self->Text(L"Back"),
                "back button localization");
        Automation::Peers::ButtonAutomationPeer{self->BackButton()}
            .GetPattern(Automation::Peers::PatternInterface::Invoke)
            .as<Automation::Provider::IInvokeProvider>()
            .Invoke();
        break;
    case 9:
        require(self->BatteryPage().Visibility() == Visibility::Visible,
                "title-bar back did not return to overview");
        require(self->BackButton().Visibility() == Visibility::Collapsed &&
                    self->AppTitleBar().Title().empty(),
                "overview retained settings title/back button");
        self->menuOnly = true;
        self->AppWindow().Hide();
        self->ShowTrayMenu();
        break;
    case 10:
        std::fputs("WinUI navigation passed\n", stdout);
        std::fflush(stdout);
        self->CloseTrayMenu();
        break;
    case 11:
    case 12:
        // Deliberately idle steps: the tray menu needs a few ticks to close.
        break;
    case 13:
        require(false, "dismissed menu left frontend running");
        break;
    default:
        require(false, "navigation smoke reached an unexpected step");
        break;
    }
    return;
}
void MainWindow::AdvanceUpdateSmoke()
{
    const auto require = [](bool condition, char const *message) {
        if (!condition)
        {
            std::fprintf(stderr, "Update card regression: %s\n", message);
            std::fflush(stderr);
            std::exit(EXIT_FAILURE);
        }
    };
    const auto initialLocale = locale;
    const auto initialSize = AppWindow().Size();
    auto state = JsonObject::Parse(
        LR"({"version":1,"application_version":"0.3.0","demo":true,"devices":[]})");
    auto update = JsonObject::Parse(LR"({"managed":true,"version":"0.4.0","notes":""})");
    const auto show = [&](hstring const &name, IJsonValue const &progress) {
        update.Insert(L"state", JsonValue::CreateStringValue(name));
        update.Insert(L"progress", progress);
        state.Insert(L"updates", update);
        ReceiveState(to_string(state.Stringify()));
        Root().UpdateLayout();
    };
    NavigatePage(2);
    for (auto const &language : {L"zh-CN", L"en-US"})
    {
        state.Insert(L"locale", JsonValue::CreateStringValue(language));
        for (bool reduceMotion : {false, true})
        {
            state.Insert(L"reduce_motion", JsonValue::CreateBooleanValue(reduceMotion));
            show(L"checking", JsonValue::CreateNullValue());
            require(UpdateProgress().IsIndeterminate() == AnimationsEnabled(latestState) &&
                        (UpdateProgress().Visibility() == Visibility::Visible) ==
                            AnimationsEnabled(latestState) &&
                        UpdateProgressText().Visibility() == Visibility::Collapsed,
                    "checking must respect motion settings without inventing a percentage");
            for (int percent : {0, 42, 100})
            {
                show(L"downloading", JsonValue::CreateNumberValue(percent));
                require(UpdateCard().Visibility() == Visibility::Visible &&
                            UpdateProgress().Visibility() == Visibility::Visible &&
                            !UpdateProgress().IsIndeterminate() &&
                            UpdateProgress().Value() == percent &&
                            UpdateProgressText().Visibility() == Visibility::Visible &&
                            UpdateProgressText().Text() == to_hstring(percent) + L"%",
                        "known download progress must stay visible, including reduced motion");
                require(
                    UpdateProgress().TransformToVisual(UpdateCard()).TransformPoint({0, 0}).Y <=
                            2 &&
                        UpdateTitleText().TransformToVisual(UpdateCard()).TransformPoint({0, 0}).Y >
                            UpdateProgress().ActualHeight(),
                    "progress must sit above the card content");
            }
            update.Insert(L"notes",
                          JsonValue::CreateStringValue(L"Update card layout.\n更新卡片排版。"));
            show(L"available", JsonValue::CreateNullValue());
            require(DownloadUpdateButton().Visibility() == Visibility::Visible &&
                        RestartUpdateButton().Visibility() == Visibility::Collapsed &&
                        UpdateProgress().Visibility() == Visibility::Collapsed &&
                        UpdateProgressText().Visibility() == Visibility::Collapsed &&
                        NotesExpander().Visibility() == Visibility::Visible &&
                        !ReleaseNotesText().Text().empty(),
                    "available update must offer a download and manual release notes");
            show(L"ready", JsonValue::CreateNumberValue(100));
            require(RestartUpdateButton().Visibility() == Visibility::Visible &&
                        DownloadUpdateButton().Visibility() == Visibility::Collapsed &&
                        UpdateProgress().Visibility() == Visibility::Collapsed &&
                        UpdateProgressText().Visibility() == Visibility::Collapsed,
                    "ready update must replace download with restart and hide progress");
            update.Insert(L"notes", JsonValue::CreateStringValue(L""));
            update.Insert(L"details", JsonValue::CreateStringValue(L"Mock connection failure"));
            show(L"windows_connection_error", JsonValue::CreateNullValue());
            require(UpdateStatusText().Text() == Text(L"UpdateWindowsConnectionError") &&
                        DetailsExpander().Visibility() == Visibility::Visible &&
                        NotesExpander().Visibility() == Visibility::Collapsed &&
                        UpdateProgress().Visibility() == Visibility::Collapsed,
                    "connection error must expose localized status and technical details");
            update.Insert(L"details", JsonValue::CreateStringValue(L""));
            show(L"current", JsonValue::CreateNullValue());
            require(UpdateStatusText().Text() == Text(L"UpdateCurrent") &&
                        DetailsExpander().Visibility() == Visibility::Collapsed,
                    "successful check must clear stale error details");
        }
    }
    const auto scale = GetDpiForWindow(hwnd) / 96.0;
    AppWindow().Resize({static_cast<int32_t>(360 * scale), initialSize.Height});
    show(L"downloading", JsonValue::CreateNumberValue(42));
    require(UpdateTitleText().TextAlignment() == TextAlignment::Left &&
                UpdateStatusText().TextAlignment() == TextAlignment::Left &&
                ReleaseNotesText().TextAlignment() == TextAlignment::Left &&
                UpdateDetailsText().TextAlignment() == TextAlignment::Left &&
                NotesExpander().HorizontalContentAlignment() == HorizontalAlignment::Stretch,
            "card text must remain left aligned");
    require(UpdateTitleText().ActualWidth() >= UpdateTitleText().DesiredSize().Width - 1 &&
                UpdateProgressText().TransformToVisual(UpdateCard()).TransformPoint({0, 0}).X +
                        UpdateProgressText().ActualWidth() <=
                    UpdateCard().ActualWidth() &&
                UpdateStatusText().ActualHeight() >= UpdateStatusText().DesiredSize().Height - 1,
            "narrow window clips the update title, percentage, or wrapped status");
    AppWindow().Resize(initialSize);
    state.Insert(L"locale", JsonValue::CreateStringValue(initialLocale));
    state.Insert(L"reduce_motion", JsonValue::CreateBooleanValue(false));
    update.Insert(L"notes",
                  JsonValue::CreateStringValue(
                      L"Update card layout and download progress.\n更新卡片排版与下载进度展示。"));
    show(L"downloading", JsonValue::CreateNumberValue(42));
    NotesExpander().IsExpanded(true);
    timer.Stop();
    std::fputs("WinUI updates passed\n", stdout);
    std::fflush(stdout);
    if (!keepOpen)
        Close();
}
} // namespace winrt::PowerDockUI::implementation
