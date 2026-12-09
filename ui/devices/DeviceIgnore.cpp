#include "pch.h"
#include "HostProtocol.h"
#include "MainWindow.xaml.h"
#include "RowSync.h"

using namespace winrt;
using namespace Microsoft::UI::Xaml;
using namespace Microsoft::UI::Xaml::Controls;
using namespace Windows::Data::Json;

namespace winrt::PowerDockUI::implementation
{
bool MainWindow::SetDeviceIgnored(hstring const &id, hstring const &token, bool ignored)
{
    if (preview || !ParentAlive())
        return false;
    JsonObject operation;
    operation.Insert(L"id", JsonValue::CreateStringValue(id));
    operation.Insert(L"token", JsonValue::CreateStringValue(token));
    operation.Insert(L"ignored", JsonValue::CreateBooleanValue(ignored));
    auto bytes = to_string(operation.Stringify());
    COPYDATASTRUCT packet{HostProtocol::IgnoreDevice, static_cast<DWORD>(bytes.size()),
                          bytes.data()};
    DWORD_PTR result{};
    const auto sent =
        SendMessageTimeoutW(host, WM_COPYDATA, reinterpret_cast<WPARAM>(hwnd),
                            reinterpret_cast<LPARAM>(&packet), SMTO_ABORTIFHUNG, 1500, &result);
    return sent && result == 1;
}

winrt::fire_and_forget MainWindow::ConfirmIgnoreDevice(hstring id, FrameworkElement origin)
{
    auto lifetime = get_strong();
    bool inCompact = false;
    try
    {
        auto device = FindDevice(id);
        if (preview || !device || !origin.XamlRoot())
            co_return;
        const auto identity = device.GetNamedObject(L"kind_settings", JsonObject{});
        const auto token = identity.GetNamedString(L"token", L"");
        inCompact = trayFlyoutContent && origin.XamlRoot() == trayFlyoutContent.XamlRoot();
        if (inCompact)
        {
            compactDialogOpen = true;
            PlaceTrayFlyout();
        }
        ContentDialog dialog;
        dialog.XamlRoot(origin.XamlRoot());
        dialog.Title(box_value(Format(
            L"IgnoreDeviceTitle", {{L"name", device.GetNamedString(L"name", Text(L"AppName"))}})));
        dialog.Content(box_value(Text(L"IgnoreDeviceDescription")));
        dialog.PrimaryButtonText(Text(L"IgnoreDevice"));
        dialog.CloseButtonText(Text(L"Cancel"));
        dialog.DefaultButton(ContentDialogButton::Close);
        if (co_await dialog.ShowAsync() == ContentDialogResult::Primary && !closed)
        {
            if (!SetDeviceIgnored(id, token, true) && origin.XamlRoot())
            {
                ContentDialog error;
                error.XamlRoot(origin.XamlRoot());
                error.Title(box_value(Text(L"IgnoreSaveFailed")));
                error.CloseButtonText(Text(L"Close"));
                co_await error.ShowAsync();
            }
        }
    }
    catch (hresult_error const &error)
    {
        OutputDebugStringW(error.message().c_str());
    }
    catch (std::exception const &error)
    {
        OutputDebugStringA(error.what());
    }
    if (inCompact && !closed)
    {
        compactDialogOpen = false;
        PlaceTrayFlyout();
    }
}

winrt::fire_and_forget MainWindow::RestoreIgnoredDevice(hstring id, FrameworkElement origin)
{
    auto lifetime = get_strong();
    try
    {
        if (preview || closed || !origin.XamlRoot() || SetDeviceIgnored(id, L"", false))
            co_return;
        ContentDialog error;
        error.XamlRoot(origin.XamlRoot());
        error.Title(box_value(Text(L"IgnoreSaveFailed")));
        error.CloseButtonText(Text(L"Close"));
        co_await error.ShowAsync();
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

void MainWindow::UpdateIgnoredDevices()
{
    const auto devices =
        latestState ? latestState.GetNamedArray(L"ignored_devices", JsonArray{}) : JsonArray{};
    IgnoredDevicesSection().Visibility(devices.Size() ? Visibility::Visible
                                                      : Visibility::Collapsed);
    std::vector<JsonObject> visibleDevices;
    visibleDevices.reserve(devices.Size());
    for (auto const &item : devices)
        visibleDevices.push_back(item.GetObject());
    auto rowTemplate =
        Root().Resources().Lookup(box_value(L"IgnoredDeviceTemplate")).as<DataTemplate>();
    SyncRows(
        IgnoredDeviceRows().Items(), visibleDevices,
        [](JsonObject const &device) { return device.GetNamedString(L"id", L""); },
        [&](JsonObject const &device) {
            const auto id = device.GetNamedString(L"id", L"");
            auto row = rowTemplate.LoadContent().as<FrameworkElement>();
            row.FindName(L"RestoreDeviceButton")
                .as<Button>()
                .Click(
                    [weak = get_weak(), origin = make_weak(row), id](auto const &, auto const &) {
                        if (auto self = weak.get())
                            if (auto element = origin.get())
                                self->RestoreIgnoredDevice(id, element);
                    });
            return row;
        },
        [&](FrameworkElement const &row, JsonObject const &device) {
            const auto name = device.GetNamedString(L"name", Text(L"AppName"));
            row.FindName(L"IgnoredDeviceName").as<TextBlock>().Text(name);
            auto restore = row.FindName(L"RestoreDeviceButton").as<Button>();
            restore.Content(box_value(Text(L"RestoreDevice")));
            restore.IsEnabled(!preview);
            Automation::AutomationProperties::SetName(
                restore, Format(L"RestoreDeviceName", {{L"name", name}}));
        });
}
} // namespace winrt::PowerDockUI::implementation
