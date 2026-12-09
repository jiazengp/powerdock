#include "pch.h"
#include "Diagnostics.h"
#include "MainWindow.xaml.h"
#include <cstdio>
#include <iterator>
#include <winrt/Microsoft.UI.Xaml.Automation.Peers.h>
#include <winrt/Microsoft.UI.Xaml.Automation.Provider.h>
using namespace winrt;
using namespace Microsoft::UI::Xaml;
using namespace Microsoft::UI::Xaml::Controls;
using namespace Windows::Data::Json;
namespace winrt::PowerDockUI::implementation
{
namespace
{
constexpr ULONG_PTR SetDeviceTypeTag = 8;

struct DeviceTypeOption
{
    std::wstring_view kind;
    wchar_t const *label;
    wchar_t const *glyph;
};

constexpr std::array<DeviceTypeOption, 7> deviceTypes{
    DeviceTypeOption{L"auto", L"DeviceTypeAutomatic", L"\uE721"},
    DeviceTypeOption{L"mouse", L"DeviceKindMouse", L"\uE962"},
    DeviceTypeOption{L"keyboard", L"DeviceKindKeyboard", L"\uE765"},
    DeviceTypeOption{L"headset", L"DeviceKindHeadset", L"\uE7F6"},
    DeviceTypeOption{L"gamepad", L"DeviceKindGamepad", L"\uE7FC"},
    DeviceTypeOption{L"phone", L"DeviceKindPhone", L"\uE8EA"},
    DeviceTypeOption{L"other", L"DeviceTypeOther", L"\uE975"},
};

DeviceTypeOption const &TypeOption(std::wstring_view kind)
{
    for (auto const &option : deviceTypes)
    {
        if (option.kind == kind)
            return option;
    }
    return deviceTypes[std::size(deviceTypes) - 1];
}
} // namespace

hstring MainWindow::DeviceKindGlyph(std::wstring_view kind)
{
    return TypeOption(kind).glyph;
}

void MainWindow::RefreshDevice(hstring const &id)
{
    if (preview || !ParentAlive())
        return;
    auto bytes = to_string(id);
    COPYDATASTRUCT data{2, static_cast<DWORD>(bytes.size()), bytes.data()};
    DWORD_PTR result = 0;
    SendMessageTimeoutW(host, WM_COPYDATA, reinterpret_cast<WPARAM>(hwnd),
                        reinterpret_cast<LPARAM>(&data), SMTO_ABORTIFHUNG, 200, &result);
}
void MainWindow::ShowPage(bool settings)
{
    NavigatePage(settings ? 1 : 0);
}
void MainWindow::NavigatePage(int page)
{
    PowerDockTrace(L"page_navigated",
                   Windows::Data::Json::JsonObject::Parse(L"{\"page\":" + to_hstring(page) + L"}"));
    const bool changed = settingsPage != (page != 0);
    settingsPage = page != 0;
    BatteryPage().Visibility(settingsPage ? Visibility::Collapsed : Visibility::Visible);
    SettingsPage().Visibility(settingsPage ? Visibility::Visible : Visibility::Collapsed);
    RefreshWindowTitle();
    if (page == 2)
        SettingsPage().SelectedItem(AboutNav());
    else if (settingsPage && !SettingsPage().SelectedItem())
        SettingsPage().SelectedItem(GeneralNav());
    if (changed)
        AnimatePage(settingsPage ? SettingsPage().as<FrameworkElement>()
                                 : BatteryPage().as<FrameworkElement>(),
                    0);
    if (!placed)
        PlaceWindow();
    if (hasActivated)
    {
        if (settingsPage)
            SettingsPage().Focus(FocusState::Programmatic);
        else
            RefreshButton().Focus(FocusState::Programmatic);
    }
}
void MainWindow::SetDeviceReminder(hstring const &id, int threshold)
{
    if (preview || !ParentAlive())
        return;
    JsonObject operation;
    operation.Insert(L"operation", JsonValue::CreateStringValue(L"device_reminder_set"));
    operation.Insert(L"id", JsonValue::CreateStringValue(id));
    operation.Insert(L"threshold", threshold < 0 ? JsonValue::CreateNullValue()
                                                 : JsonValue::CreateNumberValue(threshold));
    auto bytes = to_string(operation.Stringify());
    COPYDATASTRUCT data{3, static_cast<DWORD>(bytes.size()), bytes.data()};
    DWORD_PTR result = 0;
    // Permit synchronous state replies while the host saves and acknowledges this change.
    SendMessageTimeoutW(host, WM_COPYDATA, reinterpret_cast<WPARAM>(hwnd),
                        reinterpret_cast<LPARAM>(&data), SMTO_ABORTIFHUNG, 1500, &result);
}
MenuFlyoutSubItem MainWindow::CreateReminderMenu(hstring const &id)
{
    MenuFlyoutSubItem menu;
    menu.Name(L"DeviceReminderMenu");
    menu.Text(Text(L"DeviceReminder"));
    menu.IsEnabled(!preview);
    FontIcon icon;
    icon.Glyph(L"\uE7F4");
    menu.Icon(icon);
    for (const int threshold : {-1, 0, 10, 20, 30})
    {
        RadioMenuFlyoutItem choice;
        choice.GroupName(L"DeviceReminder-" + id);
        choice.Tag(box_value(threshold));
        choice.Text(threshold < 0 ? Format(L"FollowGlobal", {{L"value", Text(L"DefaultReminder")}})
                    : threshold == 0
                        ? Text(L"Off")
                        : Format(L"BelowThreshold", {{L"value", to_hstring(threshold)}}));
        choice.Click([weak = get_weak(), id, threshold](auto const &, auto const &) {
            if (auto self = weak.get())
                self->SetDeviceReminder(id, threshold);
        });
        menu.Items().Append(choice);
    }
    MenuFlyoutItem note;
    note.Name(L"DeviceReminderNote");
    note.IsEnabled(false);
    note.Visibility(Visibility::Collapsed);
    menu.Items().Append(note);
    return menu;
}
void MainWindow::UpdateReminderMenu(FrameworkElement const &card, JsonObject const &device,
                                    int globalThreshold)
{
    const auto reminder = device.GetNamedObject(L"reminder", JsonObject{});
    const auto value = reminder.GetNamedValue(L"threshold", JsonValue::CreateNullValue());
    const int threshold =
        value.ValueType() == JsonValueType::Number ? static_cast<int>(value.GetNumber()) : -1;
    const int effective =
        static_cast<int>(reminder.GetNamedNumber(L"effective_threshold", globalThreshold));
    const auto note = reminder.GetNamedString(L"note", L"");
    const auto flyout = card.FindName(L"CardMore").as<Button>().Flyout().as<MenuFlyout>();
    for (auto const &item : flyout.Items())
    {
        auto menu = item.try_as<MenuFlyoutSubItem>();
        if (!menu || menu.Name() != L"DeviceReminderMenu")
            continue;
        menu.Text(Text(L"DeviceReminder") + L" · " +
                  (effective == 0 ? Text(L"Off") : to_hstring(effective) + L"%"));
        for (auto const &child : menu.Items())
        {
            if (auto choice = child.try_as<RadioMenuFlyoutItem>())
            {
                const int selected = unbox_value<int>(choice.Tag());
                choice.IsChecked(selected == threshold);
                if (selected < 0)
                    choice.Text(Format(
                        L"FollowGlobal",
                        {{L"value", globalThreshold == 0 ? Text(L"Off")
                                                         : to_hstring(globalThreshold) + L"%"}}));
            }
            else if (auto text = child.try_as<MenuFlyoutItem>())
            {
                text.Text(note);
                text.Visibility(note.empty() ? Visibility::Collapsed : Visibility::Visible);
            }
        }
    }
}

void MainWindow::SetDeviceType(hstring const &id, hstring const &token, hstring const &kind)
{
    if (preview)
        return;
    if (token.empty() || !ParentAlive())
    {
        ShowDeviceTypeResult(0);
        return;
    }

    JsonObject operation;
    operation.Insert(L"id", JsonValue::CreateStringValue(id));
    operation.Insert(L"token", JsonValue::CreateStringValue(token));
    operation.Insert(L"choice", JsonValue::CreateStringValue(kind));
    auto bytes = to_string(operation.Stringify());
    COPYDATASTRUCT data{SetDeviceTypeTag, static_cast<DWORD>(bytes.size()), bytes.data()};
    DWORD_PTR result = 0;
    // Permit the host to send the authoritative state while handling this request.
    const auto sent =
        SendMessageTimeoutW(host, WM_COPYDATA, reinterpret_cast<WPARAM>(hwnd),
                            reinterpret_cast<LPARAM>(&data), SMTO_ABORTIFHUNG, 1500, &result);
    ShowDeviceTypeResult(sent ? std::optional{result} : std::nullopt);
}

void MainWindow::ShowDeviceTypeResult(std::optional<DWORD_PTR> result)
{
    auto feedback = DeviceTypeFeedback();
    if (result == 1)
    {
        feedback.IsOpen(false);
        return;
    }
    auto severity = InfoBarSeverity::Warning;
    auto message = L"DeviceTypeUnavailable";
    if (!result)
    {
        severity = InfoBarSeverity::Informational;
        message = L"DeviceTypeUnconfirmed";
    }
    else if (*result == 2)
    {
        severity = InfoBarSeverity::Error;
        message = L"DeviceTypeSaveFailed";
    }
    const auto label = Text(message);
    // WinUI announces a changed message on opening the bar.
    if (feedback.IsOpen() && feedback.Message() != label)
        feedback.IsOpen(false);
    feedback.Tag(box_value(hstring{message}));
    feedback.Severity(severity);
    feedback.Message(label);
    feedback.IsOpen(true);
}

MenuFlyoutSubItem MainWindow::CreateDeviceTypeMenu(hstring const &id, MenuFlyout const &flyout,
                                                   Button const &more)
{
    MenuFlyoutSubItem menu;
    menu.Name(L"DeviceTypeMenu");
    FontIcon menuIcon;
    menuIcon.Glyph(DeviceKindGlyph(L"other"));
    menu.Icon(menuIcon);
    for (auto const &option : deviceTypes)
    {
        const hstring kind{option.kind};
        RadioMenuFlyoutItem choice;
        choice.GroupName(L"DeviceType-" + id);
        choice.Tag(box_value(kind));
        choice.Text(Text(option.label));
        FontIcon icon;
        icon.Glyph(option.glyph);
        choice.Icon(icon);
        choice.Click([weak = get_weak(), weakMore = make_weak(more), id, kind](auto const &sender,
                                                                               auto const &) {
            if (auto self = weak.get())
            {
                auto choice = sender.template as<RadioMenuFlyoutItem>();
                const bool keyboard = choice.FocusState() == FocusState::Keyboard;
                self->SetDeviceType(
                    id, unbox_value_or<hstring>(choice.CommandParameter(), hstring{}), kind);
                if (keyboard)
                {
                    self->DispatcherQueue().TryEnqueue([weakMore] {
                        if (auto more = weakMore.get(); more && more.IsLoaded())
                            more.Focus(FocusState::Keyboard);
                    });
                }
            }
        });
        menu.Items().Append(choice);
        if (option.kind == L"auto")
            menu.Items().Append(MenuFlyoutSeparator{});
    }
    MenuFlyoutItem scope;
    scope.Text(Text(L"DeviceTypeConnectionOnly"));
    scope.IsEnabled(false);
    scope.Visibility(Visibility::Collapsed);
    menu.Items().Append(scope);
    flyout.Opening([weak = get_weak(), weakMenu = make_weak(menu)](auto const &, auto const &) {
        if (auto self = weak.get())
        {
            if (auto menu = weakMenu.get())
            {
                if (auto device = menu.Tag().try_as<JsonObject>())
                    self->UpdateDeviceTypeMenu(menu, device, true);
            }
        }
    });
    return menu;
}

void MainWindow::UpdateDeviceTypeMenu(MenuFlyoutSubItem const &menu, JsonObject const &device,
                                      bool opening)
{
    menu.Tag(device);
    const auto settings = device.GetNamedObject(L"kind_settings", JsonObject{});
    const auto token = settings.GetNamedString(L"token", L"");
    const auto selected = settings.GetNamedString(L"choice", L"auto");
    const auto detected = device.GetNamedString(L"kind", L"other");
    const auto effective = device.GetNamedString(L"display_kind", detected);
    const bool connectionOnly = settings.GetNamedBoolean(L"connection_only", false);
    menu.IsEnabled(!preview && !token.empty());
    menu.Text(Format(L"DeviceTypeCurrent", {{L"kind", Text(TypeOption(effective).label)}}));
    Automation::AutomationProperties::SetHelpText(
        menu, connectionOnly ? Text(L"DeviceTypeConnectionOnly") : hstring{});
    for (auto const &item : menu.Items())
    {
        if (auto choice = item.try_as<RadioMenuFlyoutItem>())
        {
            const auto kind = unbox_value<hstring>(choice.Tag());
            choice.IsChecked(selected == kind);
            if (opening)
                choice.CommandParameter(box_value(token));
            if (kind == L"auto")
            {
                const auto detectedLabel = Text(detected == L"other" ? L"DeviceTypeUnrecognized"
                                                                     : TypeOption(detected).label);
                choice.Text(Format(L"DeviceTypeAutomatic", {{L"kind", detectedLabel}}));
            }
        }
        else if (auto scope = item.try_as<MenuFlyoutItem>())
        {
            scope.Visibility(connectionOnly ? Visibility::Visible : Visibility::Collapsed);
        }
    }
}

void MainWindow::SendCommand(WORD id)
{
    PowerDockTrace(L"command",
                   Windows::Data::Json::JsonObject::Parse(L"{\"id\":" + to_hstring(id) + L"}"));
    if (!preview && ParentAlive())
        PostMessageW(host, WM_COMMAND, id, reinterpret_cast<LPARAM>(hwnd));
}
} // namespace winrt::PowerDockUI::implementation
