#pragma once
#include "MainWindow.g.h"
#include <map>
#include <chrono>
#include <optional>
namespace winrt::PowerDockUI::implementation
{
struct MainWindow : MainWindowT<MainWindow>
{
    MainWindow();
    ~MainWindow() override;
    void RefreshClick(Windows::Foundation::IInspectable const &,
                      Microsoft::UI::Xaml::RoutedEventArgs const &);
    void SettingsClick(Windows::Foundation::IInspectable const &,
                       Microsoft::UI::Xaml::RoutedEventArgs const &);
    void BackClick(Windows::Foundation::IInspectable const &,
                   Microsoft::UI::Xaml::RoutedEventArgs const &);
    void TestNotificationClick(Windows::Foundation::IInspectable const &,
                               Microsoft::UI::Xaml::RoutedEventArgs const &);
    void ThresholdChanged(Windows::Foundation::IInspectable const &,
                          Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const &);
    void IntervalChanged(Windows::Foundation::IInspectable const &,
                         Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const &);
    void StartupChanged(Windows::Foundation::IInspectable const &,
                        Microsoft::UI::Xaml::RoutedEventArgs const &);
    void SortClick(Windows::Foundation::IInspectable const &,
                   Microsoft::UI::Xaml::RoutedEventArgs const &);

    void NavigatePage(int page);
    void ActivateInitial();

    void SettingsNavigationChanged(
        Microsoft::UI::Xaml::Controls::NavigationView const &,
        Microsoft::UI::Xaml::Controls::NavigationViewSelectionChangedEventArgs const &);
    void GeneralChanged(Windows::Foundation::IInspectable const &,
                        Microsoft::UI::Xaml::Controls::SelectionChangedEventArgs const &);
    void OverlayTransparencyChanged(
        Windows::Foundation::IInspectable const &,
        Microsoft::UI::Xaml::Controls::Primitives::RangeBaseValueChangedEventArgs const &);
    void OpenLogsClick(Windows::Foundation::IInspectable const &,
                       Microsoft::UI::Xaml::RoutedEventArgs const &);
    void ExportDiagnosticsClick(Windows::Foundation::IInspectable const &,
                                Microsoft::UI::Xaml::RoutedEventArgs const &);
    void PreferenceToggled(Windows::Foundation::IInspectable const &,
                           Microsoft::UI::Xaml::RoutedEventArgs const &);
    void CheckUpdatesClick(Windows::Foundation::IInspectable const &,
                           Microsoft::UI::Xaml::RoutedEventArgs const &);
    void DownloadUpdatesClick(Windows::Foundation::IInspectable const &,
                              Microsoft::UI::Xaml::RoutedEventArgs const &);
    void ApplyUpdatesClick(Windows::Foundation::IInspectable const &,
                           Microsoft::UI::Xaml::RoutedEventArgs const &);
    winrt::fire_and_forget LicensesClick(Windows::Foundation::IInspectable const &,
                                         Microsoft::UI::Xaml::RoutedEventArgs const &);
    void CopyDiagnosticsClick(Windows::Foundation::IInspectable const &,
                              Microsoft::UI::Xaml::RoutedEventArgs const &);

  private:
    HWND hwnd{nullptr}, host{nullptr};
    DWORD parentPid{0};
    RECT anchor{};
    bool hasAnchor{false};
    bool preview{false}, keepOpen{false}, updating{true}, settingsPage{false}, closed{false},
        hasActivated{false};
    bool frameUpdating{false}, frameReady{false};
    Microsoft::UI::Xaml::DispatcherTimer timer{nullptr};
    Microsoft::UI::Xaml::DispatcherTimer overlayTransparencyTimer{nullptr};
    Microsoft::UI::Xaml::DispatcherTimer diagnosticsFeedbackTimer{nullptr};
    bool overlayTransparencyPending{false};
    int overlayTransparencyValue{20};
    void SendCommand(WORD id);
    void ShowPage(bool settings);
    void ShowTrayMenu();
    void CloseTrayMenu();
    void OpenFromTray(int page);
    bool menuOnly{false};
    Microsoft::UI::Xaml::Window trayMenuWindow{nullptr};
    void ShowTrayFlyout();
    void CloseTrayFlyout();
    void CloseUnusedTrayOwner();
    void RefreshTrayFlyout();
    void UpdateDeviceCard(Microsoft::UI::Xaml::FrameworkElement const &card,
                          Windows::Data::Json::JsonObject const &device);
    void UpdateCompactHeader(Windows::Data::Json::JsonArray const &devices,
                             uint32_t availableCount);
    void BindCompactRow(Microsoft::UI::Xaml::FrameworkElement const &row, hstring const &id);
    void UpdateCompactRow(Microsoft::UI::Xaml::FrameworkElement const &row,
                          Windows::Data::Json::JsonObject const &device);
    void PlaceTrayFlyout();
    void AnimateCompactWindow(Microsoft::UI::Xaml::Window const &window, bool closing);
    void AdvanceCompactSmoke();
    bool compactOnly{false}, compactExpanded{false}, smokeCompact{false};
    std::chrono::steady_clock::time_point compactDismissedAt{};
    std::chrono::steady_clock::time_point compactActivatedAt{};
    Microsoft::UI::Xaml::Window trayFlyoutWindow{nullptr};
    Microsoft::UI::Xaml::Controls::Grid trayFlyoutContent{nullptr};
    Microsoft::UI::Xaml::Controls::ListView trayFlyoutDevices{nullptr};
    Microsoft::UI::Dispatching::DispatcherQueueTimer compactWindowMotion{nullptr};
    Windows::Graphics::PointInt32 compactWindowPosition{}, compactSlideOffset{};
    hstring compactActiveDevice;
    bool compactPlacementPending{false}, compactDialogOpen{false},
        compactFocusDismissPending{false};
    struct CompactMotion
    {
        Windows::Foundation::IInspectable animation{nullptr};
        Windows::Foundation::IInspectable metadataAnimation{nullptr};
        Microsoft::UI::Xaml::FrameworkElement metadataTarget{nullptr};
        std::optional<double> metadataOverflow;
        uint64_t revision{};
    };
    std::map<std::wstring, CompactMotion> compactMotions;
    bool CompactAnimationsEnabled() const;
    void SetCompactActiveDevice(hstring const &id, bool focusList = true);
    void UpdateCompactFocus();
    void UpdateCompactMetadataMotion(Microsoft::UI::Xaml::FrameworkElement const &row);
    void StopCompactMetadataMotion(CompactMotion &motion);
    Windows::Foundation::Rect compactFocusBounds{};
    Windows::Foundation::Size compactFocusSize{};
    bool compactActiveReady{false};
    void UpdateCompactInteraction(Microsoft::UI::Xaml::FrameworkElement const &row,
                                  Windows::Data::Json::JsonObject const &device);
    void QueueCompactPlacement();
    void StopCompactMotion();
    Windows::Data::Json::JsonObject FindDevice(hstring const &id) const;
    void CopyDeviceStatus(hstring const &id);
    void UpdateDeviceActions(Microsoft::UI::Xaml::Controls::Button const &more,
                             Windows::Data::Json::JsonObject const &device);
    Microsoft::UI::Xaml::Controls::MenuFlyout CreateDeviceMenu(
        hstring const &id, Microsoft::UI::Xaml::Controls::Button const &more);
    winrt::fire_and_forget ConfirmIgnoreDevice(hstring id,
                                               Microsoft::UI::Xaml::FrameworkElement origin);
    bool SetDeviceIgnored(hstring const &id, hstring const &token, bool ignored);
    winrt::fire_and_forget RestoreIgnoredDevice(hstring id,
                                                Microsoft::UI::Xaml::FrameworkElement origin);
    void UpdateIgnoredDevices();
    std::string pendingState;
    bool ReceiveStatePacket(ULONG_PTR tag, std::string_view bytes);
    void ReceiveState(std::string_view json);
    bool ParentAlive() const;
    void ApplyFrameTheme() noexcept;
    void PlaceWindow();
    void LayoutDevices();
    void RefreshChargingPresentation();
    void AdvanceChargingSmoke();
    void AdvanceNavigationSmoke();
    struct ChargingState
    {
        bool observed{false}, charging{false};
        std::chrono::steady_clock::time_point hintUntil{};
    };
    std::map<std::wstring, ChargingState> chargingStates;
    bool chargingFeedbackActive{false};
    bool frameProbe{false}, frameMarker{true};
    void RefreshTitleBarLayout();
    void RefreshDevice(hstring const &id);
    void SetDeviceReminder(hstring const &id, int threshold);
    Microsoft::UI::Xaml::Controls::MenuFlyoutSubItem CreateReminderMenu(hstring const &id);
    void UpdateReminderMenu(Microsoft::UI::Xaml::Controls::MenuFlyout const &flyout,
                            Windows::Data::Json::JsonObject const &device, int globalThreshold);
    static hstring DeviceKindGlyph(std::wstring_view kind);
    void SetDeviceType(hstring const &id, hstring const &token, hstring const &kind);
    void ShowDeviceTypeResult(std::optional<DWORD_PTR> result);
    Microsoft::UI::Xaml::Controls::MenuFlyoutSubItem CreateDeviceTypeMenu(
        hstring const &id, Microsoft::UI::Xaml::Controls::Button const &more);
    void UpdateDeviceTypeMenu(Microsoft::UI::Xaml::Controls::MenuFlyoutSubItem const &menu,
                              Windows::Data::Json::JsonObject const &device);
    Microsoft::Windows::ApplicationModel::Resources::ResourceManager resourceManager{nullptr};
    Microsoft::Windows::ApplicationModel::Resources::ResourceMap resources{nullptr};
    Microsoft::Windows::ApplicationModel::Resources::ResourceContext resourceContext{nullptr};
    hstring locale;
    Windows::Data::Json::JsonObject latestState{nullptr};
    hstring Text(hstring const &key) const;
    hstring Format(hstring const &key,
                   std::initializer_list<std::pair<std::wstring, hstring>> values) const;
    void ApplyLabels();
    void RefreshWindowTitle();
    void AnimatePage(Microsoft::UI::Xaml::FrameworkElement const &, float direction);
    void StopPageMotion();
    Microsoft::UI::Xaml::FrameworkElement animatedPage{nullptr};
    Windows::Foundation::IInspectable pageFade{nullptr}, pageSlide{nullptr};
    int selectedSettingsTab{-1};
    void UpdatePreferences(Windows::Data::Json::JsonObject const &);

    bool PatchPreference(hstring const &, Windows::Data::Json::IJsonValue const &);
    bool placed{false};
    bool smokeTest{false};
    bool smokeNavigation{false};
    bool smokeCharging{false};
    int smokeTicks{0};
    static LRESULT CALLBACK Subclass(HWND, UINT, WPARAM, LPARAM, UINT_PTR, DWORD_PTR);
};
} // namespace winrt::PowerDockUI::implementation
namespace winrt::PowerDockUI::factory_implementation
{
struct MainWindow : MainWindowT<MainWindow, implementation::MainWindow>
{
};
} // namespace winrt::PowerDockUI::factory_implementation
