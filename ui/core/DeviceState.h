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

inline DeviceDisplayReading ReadDeviceDisplay(Windows::Data::Json::JsonObject const &device)
{
    const auto value =
        device.GetNamedValue(L"percent", Windows::Data::Json::JsonValue::CreateNullValue());
    if (value.ValueType() != Windows::Data::Json::JsonValueType::Number)
        return {
            false,
            0,
            device.GetNamedObject(L"battery", Windows::Data::Json::JsonObject{})
                .GetNamedString(L"display", L"--"),
        };
    const auto percent = value.GetNumber();
    return {true, percent, to_hstring(static_cast<int>(percent)) + L"%"};
}

inline bool DeviceHasFreshReading(Windows::Data::Json::JsonObject const &device)
{
    const auto battery = device.GetNamedObject(L"battery", Windows::Data::Json::JsonObject{});
    return device.GetNamedBoolean(L"available", false) ||
           (battery.GetNamedBoolean(L"fresh", false) &&
            battery.GetNamedString(L"presence", L"unknown") == L"present");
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
    const auto tone = device.GetNamedString(L"battery_tone", L"unknown");
    if (tone == L"normal")
        return L"";
    if (tone == L"charging")
        return L"BatteryChargingProgressStyle";
    if (tone == L"low")
        return L"BatteryLowProgressStyle";
    return L"BatteryUnknownProgressStyle";
}
} // namespace winrt::PowerDockUI::implementation
