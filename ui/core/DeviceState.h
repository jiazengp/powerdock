#pragma once
#include <windows.h>
#include <winrt/Windows.Data.Json.h>

namespace winrt::PowerDockUI::implementation
{
struct DeviceDisplayReading
{
    bool known{};
    double percent{};
    hstring text;
};

inline Windows::Data::Json::JsonObject BatteryState(Windows::Data::Json::JsonObject const &device)
{
    return device.GetNamedObject(L"battery", Windows::Data::Json::JsonObject{});
}

inline DeviceDisplayReading ReadDeviceDisplay(Windows::Data::Json::JsonObject const &device)
{
    const auto battery = BatteryState(device);
    const auto display = battery.GetNamedString(L"display", L"--");
    if (battery.GetNamedString(L"value_kind", L"") != L"reported_percent")
        return {false, 0, display};
    const auto value =
        battery.GetNamedValue(L"percent", Windows::Data::Json::JsonValue::CreateNullValue());
    if (value.ValueType() != Windows::Data::Json::JsonValueType::Number)
        return {false, 0, display};
    const auto percent = value.GetNumber();
    return {true, percent, to_hstring(static_cast<int>(percent)) + L"%"};
}

inline bool DeviceHasFreshReading(Windows::Data::Json::JsonObject const &device)
{
    const auto battery = BatteryState(device);
    return battery.GetNamedBoolean(L"fresh", false) &&
           battery.GetNamedString(L"presence", L"unknown") == L"present";
}

inline bool DeviceIsCached(Windows::Data::Json::JsonObject const &device)
{
    const auto battery = BatteryState(device);
    return battery.GetNamedBoolean(L"source_cache", false);
}

inline hstring DevicePower(Windows::Data::Json::JsonObject const &device)
{
    const auto battery = BatteryState(device);
    const auto value =
        battery.GetNamedValue(L"power", Windows::Data::Json::JsonValue::CreateNullValue());
    return value.ValueType() == Windows::Data::Json::JsonValueType::String ? value.GetString()
                                                                           : hstring{};
}

inline bool AnimationsEnabled(Windows::Data::Json::JsonObject const &state)
{
    BOOL enabled = TRUE;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &enabled, 0);
    return enabled && !(state && state.GetNamedBoolean(L"reduce_motion", false));
}

// Returns an empty key for the normal accent style.
inline wchar_t const *BatteryToneStyleKey(Windows::Data::Json::JsonObject const &device)
{
    const auto battery = BatteryState(device);
    const auto tone = battery.GetNamedString(L"tone", L"unknown");
    if (tone == L"normal")
        return L"";
    if (tone == L"charging")
        return L"BatteryChargingProgressStyle";
    if (tone == L"low")
        return L"BatteryLowProgressStyle";
    return L"BatteryUnknownProgressStyle";
}
} // namespace winrt::PowerDockUI::implementation
