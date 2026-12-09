#pragma once
#include <windows.h>
#include <cerrno>
#include <cwchar>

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
    Theme theme{Theme::Default};

    // Reads GetCommandLineW(). Unknown flags are ignored so newer hosts can pass
    // options this build does not understand.
    static CommandLine Parse();
};
} // namespace winrt::PowerDockUI::implementation
