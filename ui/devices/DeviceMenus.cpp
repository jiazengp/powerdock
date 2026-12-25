#include "pch.h"
#include "DeviceState.h"
#include "MainWindow.xaml.h"
#include "SettingsCatalog.h"

using namespace winrt;
using namespace Microsoft::UI::Xaml;
using namespace Microsoft::UI::Xaml::Controls;
using namespace Windows::Data::Json;

namespace winrt::PowerDockUI::implementation
{
JsonObject MainWindow::FindDevice(hstring const &id) const
{
    if (latestState)
        for (auto const &item : latestState.GetNamedArray(L"devices", JsonArray{}))
            if (auto device = item.GetObject(); device.GetNamedString(L"id", L"") == id)
                return device;
    return nullptr;
}

void MainWindow::CopyDeviceStatus(hstring const &id)
{
    auto device = FindDevice(id);
    if (!device)
        return;
    const auto display = ReadDeviceDisplay(device);
    auto text = device.GetNamedString(L"name", Text(L"AppName")) + L"\r\n" + display.text;
    const auto state = device.GetNamedString(L"state", L"");
    if (!state.empty())
        text = text + L"\r\n" + state;
    using namespace Windows::ApplicationModel::DataTransfer;
    DataPackage package;
    package.SetText(text);
    try
    {
        Clipboard::SetContent(package);
    }
    catch (hresult_error const &error)
    {
        OutputDebugStringW(error.message().c_str());
    }
}

MenuFlyout MainWindow::CreateDeviceMenu(hstring const &id, Button const &more)
{
    MenuFlyout menu;
    menu.Placement(Controls::Primitives::FlyoutPlacementMode::BottomEdgeAlignedRight);
    const auto append = [&](wchar_t const *name, wchar_t const *key, wchar_t const *glyph,
                            auto action) {
        MenuFlyoutItem item;
        item.Name(name);
        item.Text(Text(key));
        FontIcon icon;
        icon.Glyph(glyph);
        item.Icon(icon);
        item.Click(std::move(action));
        menu.Items().Append(item);
    };
    append(L"DeviceRefreshMenu", L"RefreshDevice", L"\uE72C",
           [weak = get_weak(), id](auto const &, auto const &) {
               if (auto self = weak.get())
                   self->RefreshDevice(id);
           });
    append(L"DeviceCopyMenu", L"CopyDevice", L"\uE8C8",
           [weak = get_weak(), id](auto const &, auto const &) {
               if (auto self = weak.get())
                   self->CopyDeviceStatus(id);
           });
    menu.Items().Append(MenuFlyoutSeparator{});
    menu.Items().Append(CreateDeviceTypeMenu(id, more));
    menu.Items().Append(CreateReminderMenu(id));
    menu.Items().Append(MenuFlyoutSeparator{});
    append(L"DeviceIgnoreMenu", L"IgnoreDevice", L"\uE74D",
           [weak = get_weak(), origin = make_weak(more), id](auto const &, auto const &) {
               if (auto self = weak.get())
                   if (auto button = origin.get())
                       self->ConfirmIgnoreDevice(id, button);
           });
    menu.Opening([weak = get_weak(), origin = make_weak(more), id](auto const &, auto const &) {
        if (auto self = weak.get())
            if (auto button = origin.get())
                if (auto device = self->FindDevice(id))
                    self->UpdateDeviceActions(button, device);
    });
    return menu;
}

void MainWindow::UpdateDeviceActions(Button const &more, JsonObject const &device)
{
    const auto id = device.GetNamedString(L"id", L"");
    const auto language = unbox_value_or<hstring>(more.Tag(), hstring{});
    if (!more.Flyout() || language != locale)
    {
        more.Tag(box_value(locale));
        more.Flyout(CreateDeviceMenu(id, more));
    }
    ToolTipService::SetToolTip(more, box_value(Text(L"DeviceActions")));
    Automation::AutomationProperties::SetName(
        more, Format(L"DeviceMore", {{L"name", device.GetNamedString(L"name", Text(L"AppName"))}}));
    const auto menu = more.Flyout().as<MenuFlyout>();
    const auto identity = device.GetNamedObject(L"kind_settings", JsonObject{});
    for (auto const &item : menu.Items())
    {
        if (auto type = item.try_as<MenuFlyoutSubItem>(); type && type.Name() == L"DeviceTypeMenu")
            UpdateDeviceTypeMenu(type, device);
        if (auto action = item.try_as<MenuFlyoutItem>())
        {
            if (action.Name() == L"DeviceRefreshMenu")
                action.IsEnabled(!preview && device.GetNamedString(L"reader", L"none") != L"none");
            if (action.Name() == L"DeviceIgnoreMenu")
            {
                action.IsEnabled(!preview && identity.GetNamedBoolean(L"persistent", false) &&
                                 !identity.GetNamedString(L"token", L"").empty());
                Automation::AutomationProperties::SetHelpText(
                    action, action.IsEnabled() ? L"" : Text(L"IgnoreIdentityPending"));
            }
        }
    }
    UpdateReminderMenu(menu, device,
                       latestState ? static_cast<int>(latestState.GetNamedNumber(
                                         L"threshold", SettingsCatalog::DefaultThreshold))
                                   : static_cast<int>(SettingsCatalog::DefaultThreshold));
}
} // namespace winrt::PowerDockUI::implementation
