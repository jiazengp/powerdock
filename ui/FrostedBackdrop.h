#pragma once
#include <chrono>
#include <winrt/Microsoft.UI.Xaml.Controls.h>
#include <winrt/Microsoft.UI.Xaml.Media.h>

namespace winrt::PowerDockUI::implementation
{
Microsoft::UI::Xaml::Media::SystemBackdrop CreateWindowAcrylicBackdrop(bool keepAcrylic = false);
void InitializeFrostedBackdrop(Microsoft::UI::Xaml::Controls::Border const &host,
                               Microsoft::UI::Xaml::FrameworkElement const &sourceHost,
                               Microsoft::UI::Xaml::FrameworkElement const &source);
void SetFrostedBackdrop(Microsoft::UI::Xaml::Controls::Border const &host, bool visible,
                        std::chrono::milliseconds duration);
void SetFrostedBackdropCutout(Microsoft::UI::Xaml::Controls::Border const &host,
                              Windows::Foundation::Rect const &cutout);
} // namespace winrt::PowerDockUI::implementation
