#pragma once
#include <windows.h>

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
} // namespace winrt::PowerDockUI::implementation::HostProtocol
