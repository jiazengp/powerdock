#include "pch.h"
#include "DeviceState.h"
#include "HostProtocol.h"
#include "MainWindow.xaml.h"
#include "SettingsCatalog.h"
#include <winrt/Microsoft.UI.Xaml.Media.Animation.h>
#include <winrt/Windows.UI.ViewManagement.h>
#include "Diagnostics.h"
#include <cmath>
#include <cwchar>
using namespace winrt;
using namespace Microsoft::UI::Xaml;
using namespace Microsoft::UI::Xaml::Controls;
using namespace Windows::Data::Json;
namespace winrt::PowerDockUI::implementation
{
namespace
{
Windows::Foundation::IAsyncOperation<hstring> ReadLicenseNoticesAsync()
{
    co_await resume_background();
    std::array<wchar_t, 32768> path{};
    GetModuleFileNameW(nullptr, path.data(), static_cast<DWORD>(path.size()));
    auto base = std::filesystem::path{path.data()}.parent_path().parent_path();
    std::string notices;
    for (auto const &name : {L"LICENSE", L"THIRD_PARTY_NOTICES.md"})
    {
        std::ifstream file(base / name, std::ios::binary);
        if (file)
        {
            std::string text(65536, '\0');
            file.read(text.data(), static_cast<std::streamsize>(text.size()));
            text.resize(static_cast<size_t>(file.gcount()));
            notices += to_string(hstring{name}) + "\n\n" + text + "\n\n";
        }
    }
    co_return to_hstring(notices);
}

hstring LocalLogTime(hstring const &timestamp)
{
    const std::wstring_view value{timestamp.c_str(), timestamp.size()};
    if (value.size() < 19 || value[4] != L'-' || value[7] != L'-' || value[10] != L'T' ||
        value[13] != L':' || value[16] != L':')
        return timestamp;
    const auto number = [&](size_t offset, size_t length, int &result) {
        int parsed = 0;
        for (size_t index = 0; index < length; ++index)
        {
            const wchar_t digit = value[offset + index];
            if (digit < L'0' || digit > L'9')
                return false;
            parsed = parsed * 10 + (digit - L'0');
        }
        result = parsed;
        return true;
    };
    int year{}, month{}, day{}, hour{}, minute{}, second{};
    if (!number(0, 4, year) || !number(5, 2, month) || !number(8, 2, day) || !number(11, 2, hour) ||
        !number(14, 2, minute) || !number(17, 2, second))
        return timestamp;
    SYSTEMTIME utc{static_cast<WORD>(year),
                   static_cast<WORD>(month),
                   0,
                   static_cast<WORD>(day),
                   static_cast<WORD>(hour),
                   static_cast<WORD>(minute),
                   static_cast<WORD>(second),
                   0};
    SYSTEMTIME local{};
    if (!SystemTimeToTzSpecificLocalTime(nullptr, &utc, &local))
        return timestamp;
    std::array<wchar_t, 6> text{};
    std::swprintf(text.data(), text.size(), L"%02u:%02u", local.wHour, local.wMinute);
    return hstring{text.data()};
}
std::wstring FormatRecentLogs(JsonArray const &logs)
{
    std::wstring text;
    for (auto index = logs.Size(); index > 0; --index)
    {
        auto const entry = logs.GetAt(index - 1);
        if (entry.ValueType() != JsonValueType::Object)
            continue;
        auto line = entry.GetObject();
        const auto level = line.GetNamedString(L"level", L"");
        const auto event = line.GetNamedString(L"event", L"");
        if (event.empty())
            continue;
        if (!text.empty())
            text.append(L"\n");
        text.append(LocalLogTime(line.GetNamedString(L"timestamp", L"")));
        if (!level.empty())
        {
            text.append(L"  ");
            text.append(level);
        }
        text.append(L"  ");
        text.append(event);
        const auto details = line.GetNamedString(L"details", L"");
        if (!details.empty())
        {
            text.append(L" · ");
            text.append(details);
        }
    }
    return text;
}
} // namespace
hstring MainWindow::Text(hstring const &key) const
{
    try
    {
        return resources.GetValue(key, resourceContext).ValueAsString();
    }
    catch (hresult_error const &)
    {
        return key;
    }
}
hstring MainWindow::Format(hstring const &key,
                           std::initializer_list<std::pair<std::wstring, hstring>> values) const
{
    const auto localized = Text(key);
    const std::wstring_view source{localized};
    std::wstring result;
    result.reserve(source.size());
    size_t offset = 0;
    // Scan only the MRT template; inserted names or diagnostics are literal text.
    while (offset < source.size())
    {
        const auto start = source.find(L"%{", offset);
        if (start == std::wstring_view::npos)
            break;
        const auto end = source.find(L'}', start + 2);
        if (end == std::wstring_view::npos)
            break;
        result.append(source.substr(offset, start - offset));
        const auto name = source.substr(start + 2, end - start - 2);
        const auto value = std::find_if(values.begin(), values.end(),
                                        [&](auto const &entry) { return entry.first == name; });
        if (value != values.end())
            result.append(value->second);
        else
            result.append(source.substr(start, end - start + 1));
        offset = end + 1;
    }
    result.append(source.substr(offset));
    return hstring{result};
}
void MainWindow::ApplyLabels()
{
    using Automation::AutomationProperties;
    std::function<void(IInspectable const &)> visit;
    visit = [&](IInspectable const &value) {
        auto element = value.try_as<FrameworkElement>();
        if (!element)
            return;
        auto tag = element.Tag().try_as<Windows::Foundation::IPropertyValue>();
        if (tag && tag.Type() == Windows::Foundation::PropertyType::String)
        {
            std::wstring key{tag.GetString()};
            if (key.starts_with(L"loc:"))
            {
                auto label = Text(hstring{key.substr(4)});
                if (auto text = element.try_as<TextBlock>())
                    text.Text(label);
                else if (auto menu = element.try_as<MenuFlyoutItem>())
                    menu.Text(label);
                else if (auto toggle = element.try_as<ToggleSwitch>())
                {
                    toggle.OnContent(box_value(hstring{}));
                    toggle.OffContent(box_value(hstring{}));
                }
                else if (auto number = element.try_as<NumberBox>())
                    number.Header(box_value(label));
                else if (auto expander = element.try_as<Expander>())
                {
                    TextBlock header;
                    header.Text(label);
                    header.TextWrapping(TextWrapping::Wrap);
                    expander.Header(header);
                }
                else if (auto content = element.try_as<ContentControl>())
                {
                    if (const auto contentText = content.Content().try_as<TextBlock>())
                        contentText.Text(label);
                    else if (!content.Content().try_as<FontIcon>())
                        content.Content(box_value(label));
                    if (element.try_as<Button>())
                        ToolTipService::SetToolTip(element, box_value(label));
                }
                AutomationProperties::SetName(element, label);
            }
        }
        if (auto panel = element.try_as<Panel>())
        {
            for (auto const &child : panel.Children())
                visit(child);
        }
        else if (auto border = element.try_as<Border>())
        {
            if (border.Child())
                visit(border.Child());
        }
        else if (auto nav = element.try_as<NavigationView>())
        {
            for (auto const &item : nav.MenuItems())
                visit(item);
            for (auto const &item : nav.FooterMenuItems())
                visit(item);
            visit(nav.Content());
        }
        else if (auto items = element.try_as<ItemsControl>())
        {
            for (auto const &item : items.Items())
                visit(item);
        }
        else if (auto content = element.try_as<ContentControl>())
            visit(content.Content());
        if (auto button = element.try_as<Button>(); button && button.Flyout())
        {
            if (auto flyout = button.Flyout().try_as<MenuFlyout>())
            {
                for (auto const &item : flyout.Items())
                    visit(item);
            }
        }
    };
    for (const auto &page :
         {BatteryPage().as<FrameworkElement>(), SettingsPage().as<FrameworkElement>(),
          GeneralPanel().as<FrameworkElement>(), NotificationsPanel().as<FrameworkElement>(),
          AboutPanel().as<FrameworkElement>()})
        if (!page.Parent())
            visit(page);
    visit(Root());
    if (auto feedback = DeviceTypeFeedback(); feedback.IsOpen())
        feedback.Message(Text(unbox_value<hstring>(feedback.Tag())));
    Root().Language(locale);
    RefreshWindowTitle();
    SortBattery().Text(Text(L"SortBattery"));
    SortType().Text(Text(L"SortType"));
    SortCharging().Text(Text(L"SortCharging"));
    SortAscending().Text(Text(L"Asc"));
    SortDescending().Text(Text(L"Desc"));
    for (uint32_t index = 1; index < SettingsCatalog::AlertThresholds.size(); ++index)
        ThresholdChoice().Items().GetAt(index).as<ComboBoxItem>().Content(box_value(Format(
            L"BelowThreshold", {{L"value", to_hstring(static_cast<uint32_t>(
                                               SettingsCatalog::AlertThresholds[index]))}})));
    for (uint32_t index = 0; index < SettingsCatalog::OverlayDurations.size(); ++index)
        OverlayDurationChoice().Items().GetAt(index).as<ComboBoxItem>().Content(box_value(Format(
            L"DurationSeconds", {{L"value", to_hstring(static_cast<uint32_t>(
                                                SettingsCatalog::OverlayDurations[index]))}})));
    // ComboBox caches its selection presenter when an item's Content changes.
    // Refresh it while ReceiveState's updating guard suppresses settings writes.
    for (auto const &combo : {LanguageChoice(), ThemeChoice(), IntervalChoice(), ThresholdChoice(),
                              NotificationStyleChoice(), OverlayPositionChoice(),
                              OverlayMonitorChoice(), OverlayDurationChoice()})
    {
        const auto selected = combo.SelectedIndex();
        combo.SelectedIndex(-1);
        combo.SelectedIndex(selected);
    }
    const auto describe = [this](FrameworkElement const &control, hstring const &key) {
        const auto text = Text(key);
        ToolTipService::SetToolTip(control, box_value(text));
        Automation::AutomationProperties::SetHelpText(control, text);
    };
    describe(StartupSwitch(), L"StartupDescription");
    describe(CompactFlyoutSwitch(), L"UseCompactFlyoutDescription");
    describe(BatteryPercentageSwitch(), L"ShowBatteryPercentageDescription");
    describe(MotionSwitch(), L"ReduceMotionDescription");
    describe(ThresholdChoice(), L"ReminderDescription");
    describe(AutoCheckSwitch(), L"AutoCheckDescription");
    describe(AutoDownloadSwitch(), L"AutoDownloadDescription");
    describe(SystemProxySwitch(), L"FollowSystemProxyDescription");
    describe(PreviewSwitch(), L"PreviewDescription");
    describe(NotificationStyleChoice(), L"NotificationFullscreenLimit");
    describe(OverlayTransparencySlider(), L"OverlayTransparencyHint");
    describe(NotificationAfterFullscreenSwitch(), L"NotificationAfterFullscreenHint");
    RefreshTitleBarLayout();
}
void MainWindow::UpdatePreferences(JsonObject const &data)
{
    auto diagnostics = data.GetNamedObject(L"diagnostics", JsonObject{});
    auto logErrorValue =
        diagnostics.GetNamedValue(L"initialization_error", JsonValue::CreateNullValue());
    const auto logError =
        logErrorValue.ValueType() == JsonValueType::String ? logErrorValue.GetString() : hstring{};
    const int dropped = static_cast<int>(diagnostics.GetNamedNumber(L"dropped_lines", 0));
    if (preview)
    {
        DiagnosticsStatusText().Text(Text(L"DiagnosticsPreview"));
        DiagnosticsStatusText().Visibility(Visibility::Visible);
    }
    else if (!diagnostics.GetNamedBoolean(L"active", false))
    {
        DiagnosticsStatusText().Text(Format(L"DiagnosticsUnavailable", {{L"error", logError}}));
        DiagnosticsStatusText().Visibility(Visibility::Visible);
    }
    else if (dropped > 0)
    {
        DiagnosticsStatusText().Text(
            Format(L"DiagnosticsReady", {{L"dropped", to_hstring(dropped)}}));
        DiagnosticsStatusText().Visibility(Visibility::Visible);
    }
    else
    {
        DiagnosticsStatusText().Text(hstring{});
        DiagnosticsStatusText().Visibility(Visibility::Collapsed);
    }
    const auto recent = FormatRecentLogs(data.GetNamedArray(L"recent_logs", JsonArray{}));
    RecentLogText().Text(recent);
    RecentLogCard().Visibility(recent.empty() ? Visibility::Collapsed : Visibility::Visible);
    CopyLogsButton().IsEnabled(!preview && !recent.empty());
    auto notice = data.GetNamedObject(L"notification_preferences", JsonObject{});
    auto noticeStyle = notice.GetNamedString(L"style", SettingsCatalog::DefaultNotificationStyle);
    NotificationStyleChoice().SelectedIndex(static_cast<int>(
        SettingsCatalog::TextIndexOr(SettingsCatalog::NotificationStyles,
                                     std::wstring_view{noticeStyle.c_str(), noticeStyle.size()},
                                     SettingsCatalog::DefaultNotificationStyle)));
    NotificationSoundSwitch().IsOn(
        notice.GetNamedBoolean(L"sound", SettingsCatalog::DefaultNotificationSound));
    NotificationAfterFullscreenSwitch().IsOn(notice.GetNamedBoolean(
        L"after_fullscreen", SettingsCatalog::DefaultNotificationAfterFullscreen));
    NotificationAfterFullscreenSwitch().IsEnabled(!preview && noticeStyle != L"windows");
    NotificationAfterFullscreenHint().Visibility(
        NotificationAfterFullscreenSwitch().IsOn() ? Visibility::Visible : Visibility::Collapsed);
    NotificationSoundSwitch().IsEnabled(!preview);
    OverlayPreferencesPanel().Visibility(noticeStyle == L"windows" ? Visibility::Collapsed
                                                                   : Visibility::Visible);
    const auto position =
        notice.GetNamedString(L"position", SettingsCatalog::DefaultOverlayPosition);
    OverlayPositionChoice().SelectedIndex(static_cast<int>(SettingsCatalog::TextIndexOr(
        SettingsCatalog::OverlayPositions, std::wstring_view{position.c_str(), position.size()},
        SettingsCatalog::DefaultOverlayPosition)));
    auto monitor = notice.GetNamedString(L"monitor", SettingsCatalog::DefaultOverlayMonitor);
    OverlayMonitorChoice().SelectedIndex(static_cast<int>(SettingsCatalog::TextIndexOr(
        SettingsCatalog::OverlayMonitors, std::wstring_view{monitor.c_str(), monitor.size()},
        SettingsCatalog::DefaultOverlayMonitor)));
    const auto duration = static_cast<unsigned long>(
        notice.GetNamedNumber(L"duration_secs", SettingsCatalog::DefaultDuration));
    OverlayDurationChoice().SelectedIndex(static_cast<int>(SettingsCatalog::IndexOr(
        SettingsCatalog::OverlayDurations, duration, SettingsCatalog::DefaultDuration)));
    OverlayDurationChoice().IsEnabled(!preview);
    OverlayPositionChoice().IsEnabled(!preview);
    OverlayMonitorChoice().IsEnabled(!preview);
    if (!overlayTransparencyPending)
        OverlayTransparencySlider().Value(std::clamp(
            notice.GetNamedNumber(L"transparency_percent", SettingsCatalog::DefaultTransparency),
            0., 100.));
    OverlayTransparencySlider().IsEnabled(!preview);

    auto language = data.GetNamedString(L"language", SettingsCatalog::DefaultLanguage);
    LanguageChoice().SelectedIndex(static_cast<int>(SettingsCatalog::TextIndexOr(
        SettingsCatalog::Languages, std::wstring_view{language.c_str(), language.size()},
        SettingsCatalog::DefaultLanguage)));
    auto theme = data.GetNamedString(L"theme", SettingsCatalog::DefaultTheme);
    ThemeChoice().SelectedIndex(static_cast<int>(SettingsCatalog::TextIndexOr(
        SettingsCatalog::Themes, std::wstring_view{theme.c_str(), theme.size()},
        SettingsCatalog::DefaultTheme)));
    if (!preview)
    {
        ApplyContentTheme(theme);
        const auto caption = theme == L"light" ? Microsoft::UI::Windowing::TitleBarTheme::Light
                             : theme == L"dark"
                                 ? Microsoft::UI::Windowing::TitleBarTheme::Dark
                                 : Microsoft::UI::Windowing::TitleBarTheme::UseDefaultAppMode;
        if (AppWindow().TitleBar().PreferredTheme() != caption)
            AppWindow().TitleBar().PreferredTheme(caption);
        ApplyFrameTheme();
    }
    BatteryPercentageSwitch().IsOn(data.GetNamedBoolean(
        L"show_battery_percentage", SettingsCatalog::DefaultShowBatteryPercentage));
    CompactFlyoutSwitch().IsOn(
        data.GetNamedBoolean(L"compact_enabled", SettingsCatalog::DefaultCompactEnabled));
    const bool reduceMotion =
        data.GetNamedBoolean(L"reduce_motion", SettingsCatalog::DefaultReduceMotion);
    MotionSwitch().IsOn(reduceMotion);
    if (!AnimationsEnabled(data))
        StopPageMotion();
    for (auto const &control : {LanguageChoice(), ThemeChoice(), IntervalChoice(),
                                ThresholdChoice(), NotificationStyleChoice()})
        control.IsEnabled(!preview);
    for (auto const &control :
         {StartupSwitch(), CompactFlyoutSwitch(), BatteryPercentageSwitch(), MotionSwitch(),
          AutoCheckSwitch(), AutoDownloadSwitch(), SystemProxySwitch(), PreviewSwitch()})
        control.IsEnabled(!preview);
    TestNoticeButton().IsEnabled(!preview);
    auto prefs = data.GetNamedObject(L"update_preferences", JsonObject{});
    AutoCheckSwitch().IsOn(
        prefs.GetNamedBoolean(L"auto_check", SettingsCatalog::DefaultUpdateAutoCheck));
    AutoDownloadSwitch().IsOn(
        prefs.GetNamedBoolean(L"auto_download", SettingsCatalog::DefaultUpdateAutoDownload));
    PreviewSwitch().IsOn(prefs.GetNamedBoolean(L"preview", SettingsCatalog::DefaultUpdatePreview));
    SystemProxySwitch().IsOn(prefs.GetNamedBoolean(
        L"follow_system_proxy", SettingsCatalog::DefaultUpdateFollowSystemProxy));
    VersionText().Text(Format(
        L"Version", {{L"version", data.GetNamedString(L"application_version", L"development")}}));
    HIGHCONTRASTW contrast{};
    contrast.cbSize = static_cast<DWORD>(sizeof(contrast));
    SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof(contrast), &contrast, 0);
    const bool highContrast = (contrast.dwFlags & HCF_HIGHCONTRASTON) != 0;
    double textScale = 1;
    try
    {
        textScale = Windows::UI::ViewManagement::UISettings{}.TextScaleFactor();
    }
    catch (hresult_error const &)
    {
        // UISettings is optional; fall back to the default scale.
        static_cast<void>(0);
    }
    const bool customTextScale = std::abs(textScale - 1.0) > 0.005;
    AccessibilityStatus().Text(
        Format(L"SystemAccessibility",
               {{L"contrast", Text(highContrast ? L"On" : L"Off")},
                {L"scale", to_hstring(static_cast<int64_t>(std::lround(textScale * 100)))}}));
    AccessibilityStatus().Visibility(highContrast || customTextScale ? Visibility::Visible
                                                                     : Visibility::Collapsed);
    auto update = data.GetNamedObject(L"updates", JsonObject{});
    auto state = update.GetNamedString(L"state", preview ? L"demo" : L"idle");
    hstring key = L"UpdateIdle";
    for (auto const &[value, label] : std::initializer_list<std::pair<hstring, hstring>>{
             {L"checking", L"UpdateChecking"},
             {L"applying", L"UpdateApplying"},
             {L"downloading", L"UpdateDownloading"},
             {L"available", L"UpdateAvailable"},
             {L"ready", L"UpdateReady"},
             {L"current", L"UpdateCurrent"},
             {L"waiting_stable", L"UpdateWaitingStable"},
             {L"legacy", L"UpdateLegacy"},
             {L"no_feed", L"UpdateNoFeed"},
             {L"source_unavailable", L"UpdateSourceUnavailable"},
             {L"windows_connection_error", L"UpdateWindowsConnectionError"},
             {L"error", L"UpdateError"},
             {L"timeout", L"UpdateTimeout"},
             {L"demo", L"UpdateDemo"}})
        if (state == value)
        {
            key = label;
            break;
        }
    auto version = update.GetNamedValue(L"version", JsonValue::CreateNullValue());
    UpdateStatusText().Text(Format(
        key,
        {{L"version", version.ValueType() == JsonValueType::String ? version.GetString() : L""}}));
    const bool busy = state == L"checking" || state == L"downloading" || state == L"applying";
    const bool managed = update.GetNamedBoolean(L"managed", false);
    const bool showStatus = state != L"idle";
    UpdateStatusText().Visibility(showStatus ? Visibility::Visible : Visibility::Collapsed);
    const bool showCheck = !preview && managed && !busy && state != L"ready" &&
                           state != L"available" && state != L"legacy";
    CheckUpdateButton().Visibility(showCheck ? Visibility::Visible : Visibility::Collapsed);
    CheckUpdateButton().IsEnabled(showCheck);
    DownloadUpdateButton().Visibility(state == L"available" ? Visibility::Visible
                                                            : Visibility::Collapsed);
    RestartUpdateButton().Visibility(state == L"ready" ? Visibility::Visible
                                                       : Visibility::Collapsed);
    UpdateActions().Visibility(showCheck || state == L"available" || state == L"ready"
                                   ? Visibility::Visible
                                   : Visibility::Collapsed);
    UpdateBuildLink().Visibility(state == L"legacy" ? Visibility::Visible : Visibility::Collapsed);
    auto progress = update.GetNamedValue(L"progress", JsonValue::CreateNullValue());
    const bool known = progress.ValueType() == JsonValueType::Number;
    const bool animations = AnimationsEnabled(latestState);
    UpdateProgress().Visibility(busy && (known || animations) ? Visibility::Visible
                                                              : Visibility::Collapsed);
    UpdateProgressText().Visibility(busy && known ? Visibility::Visible : Visibility::Collapsed);
    UpdateProgressText().Text(known ? to_hstring(static_cast<int64_t>(progress.GetNumber())) + L"%"
                                    : hstring{});
    UpdateProgress().IsIndeterminate(busy && !known && animations);
    if (known)
        UpdateProgress().Value(progress.GetNumber());
    Automation::AutomationProperties::SetName(UpdateProgress(), Text(L"Updates"));
    auto notes = update.GetNamedString(L"notes", L"");
    ReleaseNotesText().Text(notes);
    NotesExpander().Visibility(notes.empty() ? Visibility::Collapsed : Visibility::Visible);
    auto details = update.GetNamedString(L"details", L"");
    UpdateDetailsText().Text(details);
    DetailsExpander().Visibility(details.empty() ? Visibility::Collapsed : Visibility::Visible);
    const bool showUpdateCard = showStatus || showCheck || state == L"available" ||
                                state == L"ready" || state == L"legacy" || !notes.empty() ||
                                !details.empty();
    UpdateCard().Visibility(showUpdateCard ? Visibility::Visible : Visibility::Collapsed);
}
bool MainWindow::PatchPreference(hstring const &name, IJsonValue const &value)
{
    if (updating || preview || !ParentAlive())
        return false;
    JsonObject trace;
    trace.Insert(L"preference", JsonValue::CreateStringValue(name));
    trace.Insert(L"value", value);
    PowerDockTrace(L"preference_changed", trace);
    JsonObject operation;
    operation.Insert(L"operation", JsonValue::CreateStringValue(L"general_set"));
    operation.Insert(name, value);
    return SendOperation(operation, HostProtocol::PreferencePatch, 200).value_or(0) == 1;
}
void MainWindow::OverlayTransparencyChanged(
    IInspectable const &, Controls::Primitives::RangeBaseValueChangedEventArgs const &)
{
    const auto value = static_cast<int>(std::round(OverlayTransparencySlider().Value()));
    OverlayTransparencyValue().Text(to_hstring(value) + L"%");
    if (updating || preview)
        return;
    overlayTransparencyValue = value;
    overlayTransparencyPending = true;
    if (!overlayTransparencyTimer)
    {
        overlayTransparencyTimer = DispatcherTimer{};
        overlayTransparencyTimer.Interval(std::chrono::milliseconds(350));
        overlayTransparencyTimer.Tick([weak = get_weak()](auto const &, auto const &) {
            if (auto self = weak.get())
            {
                self->overlayTransparencyTimer.Stop();
                if (self->closed || !self->overlayTransparencyPending)
                    return;
                self->overlayTransparencyPending = false;
                self->PatchPreference(L"overlay_transparency",
                                      JsonValue::CreateNumberValue(self->overlayTransparencyValue));
            }
        });
    }
    // Debounce slider movement to avoid settings writes for every pointer event.
    overlayTransparencyTimer.Stop();
    overlayTransparencyTimer.Start();
}
void MainWindow::GeneralChanged(IInspectable const &sender, SelectionChangedEventArgs const &)
{
    if (updating)
        return;
    const auto patchText = [this](ComboBox const &choice, auto const &values, wchar_t const *key) {
        const auto index = choice.SelectedIndex();
        if (index >= 0 && static_cast<size_t>(index) < values.size())
            PatchPreference(key, JsonValue::CreateStringValue(values[index]));
    };
    const auto patchNumber = [this](ComboBox const &choice, auto const &values,
                                    wchar_t const *key) {
        const auto index = choice.SelectedIndex();
        if (index >= 0 && static_cast<size_t>(index) < values.size())
            PatchPreference(key, JsonValue::CreateNumberValue(values[index]));
    };
    if (sender == NotificationStyleChoice())
        patchText(NotificationStyleChoice(), SettingsCatalog::NotificationStyles,
                  L"notification_style");
    else if (sender == OverlayDurationChoice())
        patchNumber(OverlayDurationChoice(), SettingsCatalog::OverlayDurations,
                    L"overlay_duration");
    else if (sender == OverlayPositionChoice())
        patchText(OverlayPositionChoice(), SettingsCatalog::OverlayPositions, L"overlay_position");
    else if (sender == OverlayMonitorChoice())
        patchText(OverlayMonitorChoice(), SettingsCatalog::OverlayMonitors, L"overlay_monitor");
    else if (sender == LanguageChoice())
        patchText(LanguageChoice(), SettingsCatalog::Languages, L"language");
    else if (sender == ThemeChoice())
        patchText(ThemeChoice(), SettingsCatalog::Themes, L"theme");
}
void MainWindow::PreferenceToggled(IInspectable const &sender, RoutedEventArgs const &)
{
    if (updating)
        return;
    if (sender == NotificationSoundSwitch())
    {
        PatchPreference(L"notification_sound",
                        JsonValue::CreateBooleanValue(NotificationSoundSwitch().IsOn()));
        return;
    }
    if (sender == NotificationAfterFullscreenSwitch())
    {
        NotificationAfterFullscreenHint().Visibility(NotificationAfterFullscreenSwitch().IsOn()
                                                         ? Visibility::Visible
                                                         : Visibility::Collapsed);
        PatchPreference(L"notification_after_fullscreen",
                        JsonValue::CreateBooleanValue(NotificationAfterFullscreenSwitch().IsOn()));
        return;
    }

    auto control = sender.as<ToggleSwitch>();
    hstring key;
    if (control == MotionSwitch())
        key = L"reduce_motion";
    else if (control == BatteryPercentageSwitch())
        key = L"show_battery_percentage";
    else if (control == CompactFlyoutSwitch())
        key = L"compact_enabled";
    else if (control == AutoCheckSwitch())
        key = L"auto_check";
    else if (control == AutoDownloadSwitch())
        key = L"auto_download";
    else if (control == SystemProxySwitch())
        key = L"follow_system_proxy";
    else if (control == PreviewSwitch())
        key = L"preview_updates";
    else
        return;
    PatchPreference(key, JsonValue::CreateBooleanValue(control.IsOn()));
}
void MainWindow::OpenLogsClick(IInspectable const &, RoutedEventArgs const &)
{
    SendCommand(HostProtocol::CommandDiagnosticsLogs);
}
void MainWindow::ExportDiagnosticsClick(IInspectable const &, RoutedEventArgs const &)
{
    SendCommand(HostProtocol::CommandDiagnosticsExport);
}
void MainWindow::RefreshWindowTitle()
{
    const auto label = Text(settingsPage ? L"Settings" : L"AppName");
    Title(label);
    AppTitleBar().Title(settingsPage ? label : L"");
    // The compact localized button uses the public LeftHeader slot.
    AppTitleBar().IsBackButtonVisible(false);
    BackButton().Visibility(settingsPage ? Visibility::Visible : Visibility::Collapsed);
    Automation::AutomationProperties::SetName(BackButton(), Text(L"Back"));
    ToolTipService::SetToolTip(BackButton(), box_value(Text(L"Back")));
    Automation::AutomationProperties::SetName(AppTitleBar(), label);
    RefreshTitleBarLayout();
}
void MainWindow::StopPageMotion()
{
    PageHost().ContentTransitions(nullptr);
    SettingsBodyHost().ContentTransitions(nullptr);
}
void MainWindow::SetPageContent(ContentControl const &targetHost, FrameworkElement const &page,
                                float direction)
{
    if (targetHost.Content() == page)
        return;
    using namespace Microsoft::UI::Xaml::Media::Animation;
    TransitionCollection transitions;
    if (!updating && hasActivated && targetHost.IsLoaded() && AnimationsEnabled(latestState))
    {
        ContentThemeTransition transition;
        transition.HorizontalOffset(direction * 12);
        transition.VerticalOffset(direction == 0 ? 8 : 0);
        transitions.Append(transition);
    }
    targetHost.ContentTransitions(transitions);
    targetHost.Content(page);
}
void MainWindow::SettingsNavigationChanged(NavigationView const &sender,
                                           NavigationViewSelectionChangedEventArgs const &)
{
    auto item = sender.SelectedItem();
    const int next = item == GeneralNav() ? 0 : item == NotificationsNav() ? 1 : 2;
    const int previous = selectedSettingsTab;
    selectedSettingsTab = next;
    if (previous != next)
        PowerDockTrace(L"settings_tab", JsonObject::Parse(L"{\"tab\":" + to_hstring(next) + L"}"));
    GeneralPanel().Visibility(next == 0 ? Visibility::Visible : Visibility::Collapsed);
    NotificationsPanel().Visibility(next == 1 ? Visibility::Visible : Visibility::Collapsed);
    AboutPanel().Visibility(next == 2 ? Visibility::Visible : Visibility::Collapsed);
    if (previous != next)
    {
        SettingsScroll().ChangeView(
            nullptr, box_value(0.0).as<Windows::Foundation::IReference<double>>(), nullptr, true);
        SetPageContent(SettingsBodyHost(),
                       next == 0   ? GeneralPanel().as<FrameworkElement>()
                       : next == 1 ? NotificationsPanel().as<FrameworkElement>()
                                   : AboutPanel().as<FrameworkElement>(),
                       next > previous ? 1.0f : -1.0f);
    }
}

void MainWindow::CheckUpdatesClick(IInspectable const &, RoutedEventArgs const &)
{
    SendCommand(HostProtocol::CommandUpdateCheck);
}
void MainWindow::DownloadUpdatesClick(IInspectable const &, RoutedEventArgs const &)
{
    SendCommand(HostProtocol::CommandUpdateDownload);
}
void MainWindow::ApplyUpdatesClick(IInspectable const &, RoutedEventArgs const &)
{
    SendCommand(HostProtocol::CommandUpdateApply);
}
fire_and_forget MainWindow::LicensesClick(IInspectable const &, RoutedEventArgs const &)
{
    auto lifetime = get_strong();
    try
    {
        const auto notices = co_await ReadLicenseNoticesAsync();
        if (closed)
            co_return;
        TextBlock text;
        text.Text(notices.empty()
                      ? hstring{L"License files are unavailable in this development layout."}
                      : notices);
        text.TextWrapping(TextWrapping::Wrap);
        text.IsTextSelectionEnabled(true);
        ScrollViewer scroll;
        scroll.Content(text);
        scroll.MaxHeight(400);
        scroll.MaxWidth(560);
        ContentDialog dialog;
        dialog.XamlRoot(Root().XamlRoot());
        dialog.RequestedTheme(Root().ActualTheme());
        dialog.Title(box_value(Text(L"LicenseTitle")));
        dialog.CloseButtonText(Text(L"Dismiss"));
        dialog.Content(scroll);
        co_await dialog.ShowAsync();
    }
    catch (hresult_error const &error)
    {
        OutputDebugStringW(error.message().c_str());
    }
    catch (std::exception const &error)
    {
        OutputDebugStringA(error.what());
    }
}
void MainWindow::CopyDiagnosticsClick(IInspectable const &, RoutedEventArgs const &)
{
    if (!latestState)
        return;
    // Use the already-redacted recent records; never gather device paths or history.
    const auto text = FormatRecentLogs(latestState.GetNamedArray(L"recent_logs", JsonArray{}));
    if (text.empty())
        return;
    using namespace Windows::ApplicationModel::DataTransfer;
    DataPackage package;
    package.SetText(text);
    try
    {
        Clipboard::SetContent(package);
    }
    catch (hresult_error const &)
    {
        return;
    }
    DiagnosticsFeedbackText().Text(Text(L"Copied"));
    DiagnosticsFeedbackText().Visibility(Visibility::Visible);
    if (!diagnosticsFeedbackTimer)
    {
        diagnosticsFeedbackTimer = DispatcherTimer{};
        diagnosticsFeedbackTimer.Interval(std::chrono::seconds(2));
        diagnosticsFeedbackTimer.Tick([weak = get_weak()](auto const &, auto const &) {
            if (auto self = weak.get())
            {
                self->DiagnosticsFeedbackText().Visibility(Visibility::Collapsed);
                self->diagnosticsFeedbackTimer.Stop();
            }
        });
    }
    diagnosticsFeedbackTimer.Stop();
    diagnosticsFeedbackTimer.Start();
}
} // namespace winrt::PowerDockUI::implementation
