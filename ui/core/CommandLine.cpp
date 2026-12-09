#include "pch.h"
#include "CommandLine.h"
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
                wchar_t *end = nullptr;
                const auto text = arguments[index + 1 + offset];
                errno = 0;
                const long value = std::wcstol(text, &end, 10);
                if (errno == ERANGE || end == text || !end || *end != L'\0')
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
} // namespace winrt::PowerDockUI::implementation
