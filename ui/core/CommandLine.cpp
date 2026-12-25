#include "pch.h"
#include "CommandLine.h"
#include <algorithm>
#include <cerrno>
#include <cwchar>
#include <limits>
#include <memory>

namespace winrt::PowerDockUI::implementation
{
CommandLine CommandLine::Parse()
{
    CommandLine parsed;
    int count = 0;
    const std::unique_ptr<wchar_t *, decltype(&LocalFree)> argumentOwner{
        CommandLineToArgvW(GetCommandLineW(), &count), LocalFree};
    const auto arguments = argumentOwner.get();
    for (int index = 1; arguments && index < count; ++index)
    {
        std::wstring_view option(arguments[index]);
        if (option == L"--frame-probe")
            parsed.frameProbe = true;
        else if (option == L"--smoke-charging")
            parsed.smokeCharging = true;
        else if (option == L"--smoke-compact")
            parsed.smokeCompact = true;
        else if (option == L"--smoke-updates")
            parsed.smokeUpdates = true;
        else if (option == L"--smoke-crash")
            parsed.smokeCrash = true;
        else if (option == L"--smoke-navigation")
            parsed.smokeNavigation = true;
        else if (option == L"--smoke-test")
            parsed.smokeTest = true;
        else if (option == L"--preview")
            parsed.preview = true;
        else if (option == L"--keep-open")
            parsed.keepOpen = true;
        else if (option == L"--notification")
            parsed.notification = true;
        else if (option == L"--host" && index + 1 < count)
        {
            if (unsigned long long value = 0; ::TryParseUnsigned(arguments[++index], value))
                // HWND is an opaque handle delivered as a decimal string by the host.
                // NOLINTNEXTLINE(performance-no-int-to-ptr): Win32 passes handles as integers.
                parsed.host = reinterpret_cast<HWND>(static_cast<uintptr_t>(value));
        }
        else if (option == L"--parent" && index + 1 < count)
        {
            if (unsigned long long value = 0; ::TryParseUnsigned(arguments[++index], value) &&
                                              value <= std::numeric_limits<DWORD>::max())
                parsed.parentPid = static_cast<DWORD>(value);
        }
        else if (option == L"--page" && index + 1 < count)
        {
            const std::wstring_view page(arguments[++index]);
            parsed.settingsPage = page == L"settings";
            parsed.menuOnly = page == L"tray";
            parsed.compactOnly = page == L"compact";
        }
        else if (option == L"--anchor" && index + 4 < count)
        {
            std::array<LONG, 4> values{};
            bool valid = true;
            for (int offset = 0; offset < 4; ++offset)
            {
                const auto text = arguments[index + 1 + offset];
                long value = 0;
                if (!::TryParseLong(text, value))
                    valid = false;
                values[offset] = value;
            }
            index += 4;
            if (valid && values[2] > values[0] && values[3] > values[1])
            {
                parsed.anchor = RECT{values[0], values[1], values[2], values[3]};
                parsed.hasAnchor = true;
            }
        }
        else if (option == L"--title" && index + 1 < count)
            parsed.title = arguments[++index];
        else if (option == L"--body" && index + 1 < count)
            parsed.body = arguments[++index];
        else if (option == L"--device-icon" && index + 1 < count)
            parsed.deviceIcon = arguments[++index];
        else if (option == L"--device-type" && index + 1 < count)
        {
            parsed.deviceType = arguments[++index];
            parsed.deviceType.resize(std::min(parsed.deviceType.size(), size_t{64}));
        }
        else if (option == L"--numbered-device-icon")
            parsed.numberedDeviceIcon = true;
        else if (option == L"--reduce-motion")
            parsed.reducedMotion = true;
        else if (option == L"--sound")
            parsed.sound = true;
        else if (option == L"--position" && index + 1 < count)
            parsed.position = arguments[++index];
        else if (option == L"--duration" && index + 1 < count)
        {
            unsigned long long value = 0;
            if (::TryParseUnsigned(arguments[++index], value))
                parsed.duration = static_cast<unsigned long>(std::clamp(value, 2ull, 30ull));
        }
        else if (option == L"--transparency" && index + 1 < count)
        {
            unsigned long long value = 0;
            if (::TryParseUnsigned(arguments[++index], value) && value <= 100)
                parsed.transparencyPercent = static_cast<unsigned long>(value);
        }
        else if (option == L"--primary-monitor")
            parsed.primaryMonitor = true;
        else if (option == L"--motion-probe")
            parsed.motionProbe = true;
        else if (option == L"--theme" && index + 1 < count)
        {
            std::wstring_view theme(arguments[++index]);
            if (theme == L"light")
                parsed.theme = Theme::Light;
            else if (theme == L"dark")
                parsed.theme = Theme::Dark;
        }
    }
    return parsed;
}
CommandLine const &CommandLine::Current()
{
    static const CommandLine parsed = Parse();
    return parsed;
}
} // namespace winrt::PowerDockUI::implementation
