#pragma once
#include "MainWindow.g.h"
#include "SettingsCatalog.h"
#include <initializer_list>
#include <map>
#include <chrono>
#include <optional>
#include <utility>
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
    void InitializeResources();
    void InitializeFullComponent(Microsoft::UI::Xaml::ElementTheme previewTheme);
    void InitializeCompactComponent(Microsoft::UI::Xaml::ElementTheme previewTheme);
    void InitializeLifecycle();
    Windows::Foundation::IInspectable Resource(hstring const &key);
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
    int overlayTransparencyValue{static_cast<int>(SettingsCatalog::DefaultTransparency)};
    void SendCommand(WORD id);
    std::optional<DWORD_PTR> SendOperation(Windows::Data::Json::JsonObject const &operation,
                                           ULONG_PTR tag, UINT timeoutMs);
    bool PatchSettings(
        std::initializer_list<std::pair<std::wstring, Windows::Data::Json::IJsonValue>> values);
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
    void CancelTrayFlyoutReveal();
    void RevealTrayFlyout();
    winrt::fire_and_forget RevealTrayFlyoutAfterCommit(Microsoft::UI::Xaml::Window flyout);
    void UpdateDeviceCard(Microsoft::UI::Xaml::FrameworkElement const &card,
                          Windows::Data::Json::JsonObject const &device);
    void UpdateCompactHeader(Windows::Data::Json::JsonArray const &devices,
                             uint32_t availableCount);
    void BindCompactRow(Microsoft::UI::Xaml::FrameworkElement const &row, hstring const &id);
    void UpdateCompactRow(Microsoft::UI::Xaml::FrameworkElement const &row,
                          Windows::Data::Json::JsonObject const &device);
    void PlaceTrayFlyout();
    void AnimateCompactWindow(Microsoft::UI::Xaml::Window const &window, bool closing);
    void AdvanceLightweightSmoke();
    void AdvanceCompactSmoke();
    bool compactOnly{false}, lightweight{false}, compactExpanded{false}, smokeCompact{false};
    std::chrono::steady_clock::time_point compactDismissedAt{};
    std::chrono::steady_clock::time_point compactActivatedAt{};
    winrt::event_token compactRenderedToken{};
    Microsoft::UI::Xaml::Window trayFlyoutWindow{nullptr};
    Microsoft::UI::Xaml::Controls::Grid trayFlyoutContent{nullptr};
    Microsoft::UI::Xaml::Controls::ListView trayFlyoutDevices{nullptr};
    Microsoft::UI::Dispatching::DispatcherQueueTimer compactWindowMotion{nullptr};
    Microsoft::UI::Dispatching::DispatcherQueueTimer compactRevealFallback{nullptr};
    Windows::Graphics::PointInt32 compactWindowPosition{}, compactSlideOffset{};
    hstring compactActiveDevice;
    bool compactPlacementPending{false}, compactRevealPending{false}, compactDialogOpen{false},
        compactFocusDismissPending{false};
    struct CompactMotion
    {
        Windows::Foundation::IInspectable animation{nullptr};
        uint64_t revision{};
    };
    std::map<std::wstring, CompactMotion> compactMotions;
    bool CompactAnimationsEnabled() const;
    void SetCompactActiveDevice(hstring const &id, bool focusList = true);
    void UpdateCompactFocus();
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
    void ApplyContentTheme(hstring const &theme);
    static DWM_WINDOW_CORNER_PREFERENCE ApplyWindowCorner(HWND window) noexcept;
    void PlaceWindow();
    void LayoutDevices();
    void SetCardTransitions(Microsoft::UI::Xaml::FrameworkElement const &card, bool entering);
    void RefreshChargingPresentation();
    void UpdateTimerCadence();
    void AdvanceChargingSmoke();
    void AdvanceNavigationSmoke();
    void AdvanceUpdateSmoke();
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
    void SetPageContent(Microsoft::UI::Xaml::Controls::ContentControl const &host,
                        Microsoft::UI::Xaml::FrameworkElement const &page, float direction);
    void StopPageMotion();
    int selectedSettingsTab{-1};
    void UpdatePreferences(Windows::Data::Json::JsonObject const &);
    bool PatchPreference(hstring const &, Windows::Data::Json::IJsonValue const &);
    bool placed{false};
    bool smokeTest{false};
    bool smokeNavigation{false};
    bool smokeCharging{false};
    bool smokeUpdates{false};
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
