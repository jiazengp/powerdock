#pragma once
#include <array>
#include <cstddef>
#include <optional>
#include <string_view>

// Keep these values aligned with the Rust settings presets. The contract test
// in src/ui/tests/contract.rs reads both declarations.
namespace winrt::PowerDockUI::implementation::SettingsCatalog
{
constexpr std::array<unsigned long, 5> OverlayDurations{3, 6, 10, 15, 30};
constexpr std::array<unsigned long, 4> AlertThresholds{0, 10, 20, 30};
constexpr std::array<unsigned long, 3> PollIntervals{30, 60, 120};
constexpr std::array<wchar_t const *, 3> NotificationStyles{L"windows", L"overlay", L"both"};
constexpr std::array<wchar_t const *, 4> OverlayPositions{L"top_right", L"bottom_right",
                                                          L"top_left", L"bottom_left"};
constexpr std::array<wchar_t const *, 2> OverlayMonitors{L"active", L"primary"};
constexpr std::array<wchar_t const *, 3> Languages{L"system", L"zh-CN", L"en-US"};
constexpr std::array<wchar_t const *, 3> Themes{L"system", L"light", L"dark"};
constexpr wchar_t const *DefaultNotificationStyle = NotificationStyles[0];
constexpr wchar_t const *DefaultOverlayPosition = OverlayPositions[0];
constexpr wchar_t const *DefaultOverlayMonitor = OverlayMonitors[0];
constexpr wchar_t const *DefaultLanguage = Languages[0];
constexpr wchar_t const *DefaultTheme = Themes[0];
constexpr wchar_t const *DefaultPositionArgument = L"top-right";
constexpr unsigned long DefaultDuration = 6;
constexpr unsigned long DefaultInterval = 60;
constexpr unsigned long DefaultThreshold = 20;
constexpr unsigned long DefaultTransparency = 20;
constexpr bool DefaultNotificationSound = true;
constexpr bool DefaultNotificationAfterFullscreen = true;
constexpr bool DefaultShowBatteryPercentage = false;
constexpr bool DefaultCompactEnabled = true;
constexpr bool DefaultReduceMotion = false;
constexpr bool DefaultUpdateAutoCheck = true;
constexpr bool DefaultUpdateAutoDownload = true;
constexpr bool DefaultUpdatePreview = false;
constexpr bool DefaultUpdateFollowSystemProxy = true;

template <typename T, std::size_t N>
constexpr std::optional<std::size_t> IndexOf(std::array<T, N> const &values, T value)
{
    for (std::size_t index = 0; index < N; ++index)
        if (values[index] == value)
            return index;
    return std::nullopt;
}

template <typename T, std::size_t N>
constexpr std::size_t IndexOr(std::array<T, N> const &values, T value, T fallback)
{
    const auto index = IndexOf(values, value);
    return index ? *index : *IndexOf(values, fallback);
}

template <std::size_t N>
constexpr std::optional<std::size_t> IndexOfText(std::array<wchar_t const *, N> const &values,
                                                 std::wstring_view value)
{
    for (std::size_t index = 0; index < N; ++index)
        if (std::wstring_view{values[index]} == value)
            return index;
    return std::nullopt;
}

template <std::size_t N>
constexpr std::size_t TextIndexOr(std::array<wchar_t const *, N> const &values,
                                  std::wstring_view value, wchar_t const *fallback)
{
    const auto index = IndexOfText(values, value);
    return index ? *index : *IndexOfText(values, fallback);
}

} // namespace winrt::PowerDockUI::implementation::SettingsCatalog
