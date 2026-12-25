#pragma once
#include <windows.h>
#include <cstddef>
#include <optional>
#include <string_view>

// WM_COPYDATA tags shared with src/ui/window.rs, commands.rs and
// ignored_devices.rs. Keep all frontend write tags in one place.
namespace winrt::PowerDockUI::implementation::HostProtocol
{
constexpr ULONG_PTR StateSingle = 1;
constexpr ULONG_PTR RefreshDevice = 2;
constexpr ULONG_PTR DeviceReminder = 3;
constexpr ULONG_PTR PreferencePatch = 4;
constexpr ULONG_PTR StateStart = 5;
constexpr ULONG_PTR StateMore = 6;
constexpr ULONG_PTR StateEnd = 7;
constexpr ULONG_PTR DeviceKind = 8;
constexpr ULONG_PTR TrayAnchor = 9;
constexpr ULONG_PTR IgnoreDevice = 10;

constexpr UINT UiRegisterMessage = WM_APP + 7;
constexpr UINT UiClosedMessage = WM_APP + 8;
constexpr UINT UiPageMessage = WM_APP + 9;

constexpr WORD CommandRefresh = 101;
constexpr WORD CommandExit = 103;
constexpr WORD CommandTestNotice = 105;
constexpr WORD CommandDiagnosticsLogs = 106;
constexpr WORD CommandDiagnosticsExport = 107;
constexpr WORD CommandUpdateCheck = 700;
constexpr WORD CommandUpdateDownload = 701;
constexpr WORD CommandUpdateApply = 702;

constexpr std::size_t SnapshotPacketBytes = 32768;
constexpr std::size_t SnapshotBytes = 8 * SnapshotPacketBytes;

inline std::optional<DWORD_PTR> Send(HWND host, HWND sender, ULONG_PTR tag, std::string_view bytes,
                                     UINT timeoutMs)
{
    if (!host)
        return std::nullopt;
    COPYDATASTRUCT data{tag, static_cast<DWORD>(bytes.size()), const_cast<char *>(bytes.data())};
    DWORD_PTR result = 0;
    const auto sent =
        SendMessageTimeoutW(host, WM_COPYDATA, reinterpret_cast<WPARAM>(sender),
                            reinterpret_cast<LPARAM>(&data), SMTO_ABORTIFHUNG, timeoutMs, &result);
    return sent ? std::optional<DWORD_PTR>{result} : std::nullopt;
}
} // namespace winrt::PowerDockUI::implementation::HostProtocol
