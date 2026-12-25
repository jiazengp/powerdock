#pragma once
#include "CommandLine.h"
#include "NotificationIcon.h"
#include "SettingsCatalog.h"
#include <memory>
#include <chrono>
#include <string>
#include <winrt/Microsoft.UI.Composition.h>
#include <winrt/Windows.UI.Composition.h>
#include <winrt/Windows.UI.ViewManagement.h>

struct NotificationWindow : std::enable_shared_from_this<NotificationWindow>
{
    winrt::Microsoft::UI::Xaml::Window Show(
        winrt::PowerDockUI::implementation::CommandLine const &options);

  private:
    enum class Phase
    {
        Preparing,
        Entering,
        Visible,
        Exiting,
        Closed
    };
    winrt::Microsoft::UI::Xaml::Window window{nullptr};
    winrt::Microsoft::UI::Xaml::Controls::Grid viewport{nullptr};
    winrt::Microsoft::UI::Xaml::Controls::Border backplate{nullptr}, face{nullptr};
    winrt::Microsoft::UI::Xaml::DispatcherTimer timer{nullptr}, watchdog{nullptr};
    winrt::Microsoft::UI::Composition::CompositionScopedBatch motion{nullptr};
    winrt::Microsoft::UI::Composition::Visual backVisual{nullptr}, faceVisual{nullptr};
    winrt::Microsoft::UI::Composition::InsetClip revealClip{nullptr};
    winrt::Microsoft::UI::Composition::ExpressionAnimation revealExpression{nullptr};
    winrt::Windows::UI::Composition::Compositor backdropCompositor{nullptr};
    winrt::Windows::UI::Composition::CompositionColorBrush transparentBackdrop{nullptr};
    winrt::Microsoft::UI::Xaml::Media::CompositionTarget::Rendering_revoker prepared;
    winrt::Windows::UI::ViewManagement::UISettings effectSettings{nullptr};
    winrt::Windows::UI::ViewManagement::UISettings::AdvancedEffectsEnabledChanged_revoker
        effectsChanged;
    winrt::Windows::UI::ViewManagement::UISettings::ColorValuesChanged_revoker colorsChanged;
    winrt::Microsoft::UI::Xaml::Media::SolidColorBrush backgroundBrush{nullptr},
        foregroundBrush{nullptr}, accentBrush{nullptr};
    winrt::Microsoft::UI::Xaml::Media::SolidColorBrush iconBackingBrush{nullptr};
    NotificationIcon deviceIcon;
    HWND hwnd{nullptr}, host{nullptr};
    DWORD parent{0};
    bool reduced{false}, smoke{false}, sound{false}, motionProbe{false};
    bool appearanceRefreshObserved{false};
    int preparedFrames{0};
    unsigned long duration{winrt::PowerDockUI::implementation::SettingsCatalog::DefaultDuration};
    unsigned long transparencyPercent{
        winrt::PowerDockUI::implementation::SettingsCatalog::DefaultTransparency},
        effectiveTransparency{0};
    float offscreen{400.f};
    Phase phase{Phase::Preparing};
    std::chrono::steady_clock::time_point phaseStarted{};
    void ConfigureTransparency();
    void UpdateAppearance();
    void SetRevealTracking(bool enabled);
    void Animate(bool exit);
    void FinishMotion(bool exit);
    void Close(bool passed = true);
    static LRESULT CALLBACK Subclass(HWND, UINT, WPARAM, LPARAM, UINT_PTR, DWORD_PTR);
};
