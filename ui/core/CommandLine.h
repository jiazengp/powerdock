#pragma once
#include "SettingsCatalog.h"
#include <windows.h>
#include <cerrno>
#include <cwchar>
#include <string>

// Parses a complete base-10 unsigned value. The host passes handles and PIDs
// as decimal strings; a partial or out-of-range token must not become zero.
inline bool TryParseUnsigned(wchar_t const *text, unsigned long long &value) noexcept
{
    // wcstoull accepts a leading minus sign and whitespace; neither is valid
    // for a handle or PID.
    if (!text || text[0] < L'0' || text[0] > L'9')
        return false;
    wchar_t *end = nullptr;
    errno = 0;
    const auto parsed = std::wcstoull(text, &end, 10);
    if (errno == ERANGE || end == text || !end || *end != L'\0')
        return false;
    value = parsed;
    return true;
}

inline bool TryParseLong(wchar_t const *text, long &value) noexcept
{
    if (!text)
        return false;
    const wchar_t *digits = text;
    if (*digits == L'-')
        ++digits;
    if (*digits < L'0' || *digits > L'9')
        return false;
    wchar_t *end = nullptr;
    errno = 0;
    const auto parsed = std::wcstol(text, &end, 10);
    if (errno == ERANGE || end == text || !end || *end != L'\0')
        return false;
    value = parsed;
    return true;
}

namespace winrt::PowerDockUI::implementation
{
// Parsed --flag surface of PowerDockUI.exe. Kept apart from the window so the
// constructor stays about UI setup and the accepted flags have exactly one list.
struct CommandLine
{
    enum class Theme
    {
        Default,
        Light,
        Dark,
    };

    HWND host{nullptr};
    DWORD parentPid{0};
    RECT anchor{};
    bool notification{false};
    bool hasAnchor{false};
    bool preview{false};
    bool keepOpen{false};
    bool settingsPage{false};
    bool menuOnly{false};
    bool compactOnly{false};
    bool frameProbe{false};
    bool smokeTest{false};
    bool smokeNavigation{false};
    bool smokeCharging{false};
    bool smokeCompact{false};
    bool smokeUpdates{false};
    bool smokeCrash{false};
    bool numberedDeviceIcon{false};
    bool reducedMotion{false};
    bool sound{false};
    bool primaryMonitor{false};
    bool motionProbe{false};
    unsigned long duration{SettingsCatalog::DefaultDuration};
    unsigned long transparencyPercent{SettingsCatalog::DefaultTransparency};
    std::wstring title{L"PowerDock"};
    std::wstring body;
    std::wstring deviceIcon;
    std::wstring deviceType;
    std::wstring position{SettingsCatalog::DefaultPositionArgument};
    Theme theme{Theme::Default};

    // Parses GetCommandLineW() once. Unknown flags are ignored so newer hosts can
    // pass options this build does not understand.
    static CommandLine Parse();
    static CommandLine const &Current();
};
} // namespace winrt::PowerDockUI::implementation
