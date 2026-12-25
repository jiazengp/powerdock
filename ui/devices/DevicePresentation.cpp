#include "pch.h"
#include "Diagnostics.h"
#include "DeviceState.h"
#include "HostProtocol.h"
#include "MainWindow.xaml.h"
#include "RowSync.h"
#include "SettingsCatalog.h"
#include <cstdio>
#include <cstring>
#include <winrt/Microsoft.UI.Xaml.Automation.Peers.h>
#include <winrt/Microsoft.UI.Xaml.Automation.Provider.h>
#include <winrt/Microsoft.UI.Xaml.Media.Animation.h>
using namespace winrt;
using namespace Microsoft::UI::Xaml;
using namespace Microsoft::UI::Xaml::Controls;
using namespace Windows::Data::Json;
namespace winrt::PowerDockUI::implementation
{
void MainWindow::SetCardTransitions(FrameworkElement const &card, bool entering)
{
    using namespace Microsoft::UI::Xaml::Media::Animation;
    const auto current = card.Transitions();
    if (!AnimationsEnabled(latestState))
    {
        if (current && current.Size())
            card.Transitions(nullptr);
        return;
    }
    if (!entering && current && current.Size() == 1 &&
        current.GetAt(0).try_as<RepositionThemeTransition>())
        return;
    TransitionCollection transitions;
    transitions.Append(RepositionThemeTransition{});
    if (entering)
    {
        EntranceThemeTransition entrance;
        entrance.IsStaggeringEnabled(false);
        transitions.Append(entrance);
    }
    card.Transitions(transitions);
}

bool MainWindow::ReceiveStatePacket(ULONG_PTR tag, std::string_view bytes)
{
    constexpr size_t packetBytes = HostProtocol::SnapshotPacketBytes;
    constexpr size_t snapshotBytes = HostProtocol::SnapshotBytes;
    if (tag == HostProtocol::TrayAnchor)
    {
        // The same-machine host sends the four little-endian LONGs of a Win32 RECT.
        if (bytes.size() != sizeof(RECT))
            return false;
        RECT incoming{};
        std::memcpy(&incoming, bytes.data(), sizeof(incoming));
        if (incoming.right <= incoming.left || incoming.bottom <= incoming.top)
            return false;
        anchor = incoming;
        hasAnchor = true;
        return true;
    }
    if (bytes.empty() || bytes.size() > packetBytes)
    {
        pendingState.clear();
        return false;
    }
    if (tag == HostProtocol::StateSingle)
    {
        pendingState.clear();
        ReceiveState(bytes);
        return true;
    }
    if (tag == HostProtocol::StateStart)
    {
        pendingState.assign(bytes);
        return true;
    }
    if ((tag != HostProtocol::StateMore && tag != HostProtocol::StateEnd) || pendingState.empty() ||
        pendingState.size() + bytes.size() > snapshotBytes)
    {
        pendingState.clear();
        return false;
    }
    // A packet can split a multibyte UTF-8 character. Decode only the full snapshot.
    pendingState.append(bytes);
    if (tag == HostProtocol::StateEnd)
    {
        std::string complete;
        complete.swap(pendingState);
        ReceiveState(complete);
    }
    return true;
}

void MainWindow::ReceiveState(std::string_view bytes)
{
    if (!bytes.empty() && bytes.back() == '\0')
        bytes.remove_suffix(1);
    auto data = JsonObject::Parse(to_hstring(bytes));
    if (data.GetNamedNumber(L"version", 0) != 1)
        return;
    if (lightweight)
    {
        latestState = data;
        compactExpanded = data.GetNamedBoolean(L"compact_expanded", compactExpanded);
        const auto incomingLocale = data.GetNamedString(L"locale", locale);
        if (locale != incomingLocale)
        {
            locale = incomingLocale;
            resourceContext = resourceManager.CreateResourceContext();
            resourceContext.QualifierValues().Insert(L"Language", locale);
        }
        if (!preview)
            ApplyContentTheme(data.GetNamedString(L"theme", SettingsCatalog::DefaultTheme));
        RefreshTrayFlyout();
        return;
    }
    updating = true;
    struct UpdateScope
    {
        bool &flag;
        ~UpdateScope()
        {
            flag = false;
        }
    } scope{updating};
    const bool firstSnapshot = !latestState;
    latestState = data;
    compactExpanded = data.GetNamedBoolean(L"compact_expanded", compactExpanded);
    const auto incomingLocale = data.GetNamedString(L"locale", locale);
    const bool localeChanged = locale != incomingLocale;
    if (localeChanged)
    {
        locale = incomingLocale;
        resourceContext = resourceManager.CreateResourceContext();
        resourceContext.QualifierValues().Insert(L"Language", locale);
        ApplyLabels();
    }
    UpdatePreferences(data);
    RefreshWindowTitle();
    auto devices = data.GetNamedArray(L"devices", JsonArray{});
    // Locale changes rebuild localized menus; topology/order changes retain
    // existing card objects, focus and charging feedback for unaffected ids.
    if (localeChanged)
        for (uint32_t i = DeviceRows().Children().Size(); i > 0; --i)
            DeviceRows().Children().RemoveAt(i - 1);
    std::vector<JsonObject> visibleDevices;
    visibleDevices.reserve(devices.Size());
    uint32_t availableCount = 0;
    for (auto const &item : devices)
    {
        auto device = item.GetObject();
        if (DeviceHasFreshReading(device))
            ++availableCount;
        visibleDevices.push_back(device);
    }
    auto cardTemplate = Resource(L"DeviceCardTemplate").as<DataTemplate>();
    for (const auto &item : DeviceRows().Children())
        SetCardTransitions(item.as<FrameworkElement>(), false);
    SyncRows(
        DeviceRows().Children(), visibleDevices,
        [](JsonObject const &device) { return device.GetNamedString(L"id"); },
        [&](JsonObject const &) {
            auto card = cardTemplate.LoadContent().as<FrameworkElement>();
            SetCardTransitions(card,
                               !firstSnapshot && !localeChanged && hasActivated && !settingsPage);
            return card;
        },
        [&](FrameworkElement const &card, JsonObject const &device) {
            UpdateDeviceCard(card, device);
        });
    RefreshChargingPresentation();
    LayoutDevices();
    const auto budget = data.GetNamedObject(L"read_budget", JsonObject{});
    const auto deferred = static_cast<uint32_t>(budget.GetNamedNumber(L"budget_deferred", 0));
    const bool busy = data.GetNamedBoolean(L"busy", false);
    hstring summary;
    bool showSummary = true;
    if (busy)
        summary = Text(L"Refreshing");
    else if (devices.Size() == 0 || (devices.Size() == 1 && deferred == 0))
        showSummary = false;
    else
    {
        summary = Format(
            devices.Size() == 1 && availableCount == 1 ? L"DeviceCountOne" : L"DeviceCount",
            {{L"count", to_hstring(devices.Size())}, {L"available", to_hstring(availableCount)}});
        if (deferred)
            summary = summary + L" · " +
                      Format(L"BudgetDeferredCount", {{L"count", to_hstring(deferred)}});
    }
    FleetSummary().Text(summary);
    FleetSummary().Visibility(showSummary ? Visibility::Visible : Visibility::Collapsed);
    EmptyState().Visibility(devices.Size() == 0 ? Visibility::Visible : Visibility::Collapsed);
    const bool demo = data.GetNamedBoolean(L"demo", false);
    const auto detail = demo ? Text(L"PreviewMode") : data.GetNamedString(L"detail", L"");
    DetailText().Text(detail);
    DetailText().Visibility((devices.Size() > 0 || demo) && !detail.empty() &&
                                    (demo || data.GetNamedBoolean(L"detail_visible", false))
                                ? Visibility::Visible
                                : Visibility::Collapsed);
    const int threshold =
        static_cast<int>(data.GetNamedNumber(L"threshold", SettingsCatalog::DefaultThreshold));
    const auto sortBy = data.GetNamedString(L"sort_by", L"battery");
    const bool descending = data.GetNamedString(L"sort_order", L"asc") == L"desc";
    SortBattery().IsChecked(sortBy == L"battery");
    SortType().IsChecked(sortBy == L"type");
    SortCharging().IsChecked(sortBy == L"charging");
    SortAscending().IsChecked(!descending);
    SortDescending().IsChecked(descending);
    SortButton().IsEnabled(!preview);
    const hstring sortLabel = Text(L"Sort") + L": " +
                              Text(sortBy == L"type"       ? L"SortType"
                                   : sortBy == L"charging" ? L"SortCharging"
                                                           : L"SortBattery") +
                              L" · " + Text(descending ? L"Desc" : L"Asc");
    ToolTipService::SetToolTip(SortButton(), box_value(sortLabel));
    Microsoft::UI::Xaml::Automation::AutomationProperties::SetName(SortButton(), sortLabel);
    ThresholdChoice().SelectedIndex(static_cast<int>(SettingsCatalog::IndexOr(
        SettingsCatalog::AlertThresholds, static_cast<unsigned long>(threshold),
        SettingsCatalog::DefaultThreshold)));
    const auto interval = static_cast<unsigned long>(
        data.GetNamedNumber(L"interval_secs", SettingsCatalog::DefaultInterval));
    IntervalChoice().SelectedIndex(static_cast<int>(SettingsCatalog::IndexOr(
        SettingsCatalog::PollIntervals, interval, SettingsCatalog::DefaultInterval)));
    StartupSwitch().IsOn(data.GetNamedBoolean(L"startup", false));
    ToolTipService::SetToolTip(RefreshButton(), box_value(Text(busy ? L"Refreshing" : L"Refresh")));
    RefreshButton().IsEnabled(!busy && !preview);
    RefreshTrayFlyout();
    UpdateIgnoredDevices();
    updating = false;
}

void MainWindow::UpdateDeviceCard(FrameworkElement const &card, JsonObject const &device)
{
    const bool available = DeviceHasFreshReading(device);
    UpdateDeviceActions(card.FindName(L"CardMore").as<Button>(), device);
    card.FindName(L"CardGlyph")
        .as<FontIcon>()
        .Glyph(DeviceKindGlyph(
            device.GetNamedString(L"display_kind", device.GetNamedString(L"kind", L"other"))));
    auto name = card.FindName(L"CardName").as<TextBlock>();
    name.Text(device.GetNamedString(L"name", Text(L"AppName")));
    ToolTipService::SetToolTip(name, box_value(name.Text()));
    const auto reading = ReadDeviceDisplay(device);
    const bool known = reading.known;
    card.FindName(L"CardPercent").as<TextBlock>().Text(reading.text);
    Microsoft::UI::Xaml::Automation::AutomationProperties::SetName(
        card.FindName(L"CardPercent").as<TextBlock>(), name.Text() + L" · " + reading.text);
    auto bar = card.FindName(L"CardProgress").as<ProgressBar>();
    bar.Value(known ? std::clamp(reading.percent, 0.0, 100.0) : 0);
    bar.Visibility(known ? Visibility::Visible : Visibility::Collapsed);
    // Native theme resources follow light, dark and contrast themes automatically.
    if (const auto styleKey = BatteryToneStyleKey(device); !*styleKey)
        bar.ClearValue(FrameworkElement::StyleProperty()); // Keep the existing system accent blue.
    else
        bar.Style(Resource(hstring{styleKey}).as<Style>());
    bar.Opacity(1.0);
    card.FindName(L"CardUnknownTrack")
        .as<UIElement>()
        .Visibility(known ? Visibility::Collapsed : Visibility::Visible);
    Microsoft::UI::Xaml::Automation::AutomationProperties::SetName(
        bar, Format(L"DeviceBattery", {{L"name", name.Text()}}));
    auto source = device.GetNamedString(L"source", L"");
    const auto cached = DeviceIsCached(device);
    const auto power = DevicePower(device);
    hstring state;
    bool showState = true;
    if (cached)
        state = Text(L"CachedReading");
    else if (known && available && power == L"Full")
        state = Text(L"Status003");
    else if (known && available)
        showState = false;
    else
    {
        state = device.GetNamedString(L"state", Text(L"NoReading"));
        if (known && !available)
            state = Text(L"OldReading") + L" · " + state;
    }
    auto stateText = card.FindName(L"CardState").as<TextBlock>();
    stateText.Text(state);
    stateText.Visibility(showState && !state.empty() ? Visibility::Visible : Visibility::Collapsed);
    hstring details = showState                                    ? state
                      : known && available && power == L"Charging" ? Text(L"ChargingNow")
                                                                   : hstring{};
    if (!source.empty())
        details = details.empty() ? source : details + L" · " + source;
    Microsoft::UI::Xaml::Automation::AutomationProperties::SetHelpText(
        card.FindName(L"CardPercent").as<TextBlock>(), details);
    ToolTipService::SetToolTip(card.FindName(L"CardPercent").as<TextBlock>(),
                               box_value(details.empty() ? name.Text() : details));
}
} // namespace winrt::PowerDockUI::implementation
