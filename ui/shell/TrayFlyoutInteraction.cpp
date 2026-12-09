#include "pch.h"
#include "DeviceState.h"
#include "MainWindow.xaml.h"
#include "FrostedBackdrop.h"
#include <cmath>
#include <limits>
#include <optional>
#include <winrt/Microsoft.UI.Composition.h>
#include <winrt/Microsoft.UI.Xaml.Hosting.h>
#include <winrt/Microsoft.UI.Xaml.Media.Animation.h>

using namespace winrt;
using namespace Microsoft::UI::Xaml;
using namespace Microsoft::UI::Xaml::Controls;
using namespace Microsoft::UI::Xaml::Media::Animation;
using namespace Windows::Data::Json;

namespace winrt::PowerDockUI::implementation
{
namespace
{
hstring CompactMetadata(JsonObject const &device)
{
    const std::wstring name{device.GetNamedString(L"name", L"")};
    const auto clean = [&](hstring const &value) {
        std::wstring text{value};
        if (!name.empty())
            for (auto index = text.find(name); index != std::wstring::npos; index = text.find(name))
                text.erase(index, name.size());
        const auto first = text.find_first_not_of(L" \t\r\n·-–—:：|");
        const auto last = text.find_last_not_of(L" \t\r\n·-–—:：|");
        return first == std::wstring::npos ? std::wstring{} : text.substr(first, last - first + 1);
    };
    auto source = clean(device.GetNamedString(L"source", L""));
    const auto status = clean(device.GetNamedString(L"state", L""));
    if (!status.empty() && status != source)
        source = source.empty() ? status : source + L" · " + status;
    return hstring{source};
}

std::optional<Windows::Foundation::Rect> CompactFocusBounds(Border const &glass,
                                                            ListView const &devices,
                                                            hstring const &activeDevice)
{
    const auto viewport = devices.TransformToVisual(glass).TransformBounds(
        {0, 0, static_cast<float>(devices.ActualWidth()),
         static_cast<float>(devices.ActualHeight())});
    for (auto const &item : devices.Items())
    {
        const auto row = item.as<FrameworkElement>();
        if (unbox_value<hstring>(row.Tag()) != activeDevice)
            continue;
        if (!row.IsLoaded())
            return std::nullopt;
        const auto rect = row.TransformToVisual(glass).TransformBounds(
            {0, 0, static_cast<float>(row.ActualWidth()), static_cast<float>(row.ActualHeight())});
        const float left = std::max(rect.X, viewport.X);
        const float top = std::max(rect.Y, viewport.Y);
        const float right = std::min(rect.X + rect.Width, viewport.X + viewport.Width);
        const float bottom = std::min(rect.Y + rect.Height, viewport.Y + viewport.Height);
        if (right - left <= 0.5f || bottom - top <= 0.5f)
            return std::nullopt;
        return Windows::Foundation::Rect{left, top, right - left, bottom - top};
    }
    return std::nullopt;
}
} // namespace

bool MainWindow::CompactAnimationsEnabled() const
{
    return AnimationsEnabled(latestState);
}

void MainWindow::QueueCompactPlacement()
{
    if (compactPlacementPending || !trayFlyoutWindow)
        return;
    compactPlacementPending = true;
    DispatcherQueue().TryEnqueue([weak = get_weak()] {
        if (auto self = weak.get())
        {
            self->compactPlacementPending = false;
            self->PlaceTrayFlyout();
        }
    });
}

void MainWindow::SetCompactActiveDevice(hstring const &id, bool focusList)
{
    if (compactActiveDevice == id)
        return;
    if (id.empty() && focusList && trayFlyoutDevices)
        trayFlyoutDevices.Focus(FocusState::Programmatic);
    compactActiveDevice = id;
    compactFocusBounds = {};
    compactFocusSize = {};
    compactActiveReady = false;
    RefreshTrayFlyout();
}

void MainWindow::StopCompactMotion()
{
    for (auto &[id, motion] : compactMotions)
    {
        if (motion.animation)
            motion.animation.as<Storyboard>().Stop();
        StopCompactMetadataMotion(motion);
    }
    compactMotions.clear();
}

void MainWindow::UpdateCompactInteraction(FrameworkElement const &row, JsonObject const &device)
{
    if (!trayFlyoutContent || !trayFlyoutDevices || closed)
        return;
    const auto id = device.GetNamedString(L"id", L"");
    const bool active = compactActiveDevice == id;
    const bool animate = CompactAnimationsEnabled();
    const auto setFade = [&](FrameworkElement const &element, double opacity) {
        if (animate)
        {
            if (!element.OpacityTransition())
            {
                ScalarTransition transition;
                transition.Duration(std::chrono::milliseconds(120));
                element.OpacityTransition(transition);
            }
        }
        else
            element.OpacityTransition(nullptr);
        element.Opacity(opacity);
    };
    const auto metadata = row.FindName(L"CompactDeviceMetadata").as<TextBlock>();
    const auto details = CompactMetadata(device);
    if (metadata.Text() != details)
    {
        if (const auto motion = compactMotions.find(std::wstring{id});
            motion != compactMotions.end())
            StopCompactMetadataMotion(motion->second);
        metadata.Text(details);
    }
    ToolTipService::SetToolTip(metadata, box_value(details));
    Automation::AutomationProperties::SetName(
        row.FindName(L"CompactMetadataViewport").as<UIElement>(), details);
    const auto refresh = row.FindName(L"CompactRefreshDevice").as<Button>();
    refresh.IsEnabled(!preview && device.GetNamedString(L"reader", L"none") != L"none");
    Automation::AutomationProperties::SetName(refresh, Text(L"RefreshDevice"));
    ToolTipService::SetToolTip(refresh, box_value(Text(L"RefreshDevice")));
    UpdateDeviceActions(row.FindName(L"CompactMoreDevice").as<Button>(), device);
    const auto bar = row.FindName(L"CompactActionBar").as<FrameworkElement>();
    const auto previous = unbox_value_or<bool>(bar.Tag(), false);
    if (previous == active)
    {
        if (!animate)
        {
            const auto found = compactMotions.find(std::wstring{id});
            if (found != compactMotions.end() && found->second.animation)
                found->second.animation.as<Storyboard>().Stop();
            bar.Height(active ? std::numeric_limits<double>::quiet_NaN() : 0);
            bar.Visibility(active ? Visibility::Visible : Visibility::Collapsed);
        }
        UpdateCompactMetadataMotion(row);
        return;
    }
    bar.Tag(box_value(active));
    auto &motion = compactMotions[std::wstring{id}];
    const auto revision = ++motion.revision;
    const auto from = bar.ActualHeight();
    if (motion.animation)
        motion.animation.as<Storyboard>().Stop();
    bar.Visibility(Visibility::Visible);
    bar.Height(std::numeric_limits<double>::quiet_NaN());
    const auto width = std::max(1., row.ActualWidth() > 0 ? row.ActualWidth() - 16 : 320.);
    bar.Measure({static_cast<float>(width), std::numeric_limits<float>::infinity()});
    const auto to = active ? bar.DesiredSize().Height : 0;
    if (!animate || !bar.IsLoaded())
    {
        bar.Height(active ? std::numeric_limits<double>::quiet_NaN() : 0);
        bar.Visibility(active ? Visibility::Visible : Visibility::Collapsed);
        bar.Opacity(active ? 1 : 0);
        UpdateCompactMetadataMotion(row);
        return;
    }
    bar.Height(from);
    setFade(bar, active ? 1 : 0);
    DoubleAnimation height;
    height.From(from);
    height.To(to);
    height.EnableDependentAnimation(true);
    height.Duration(DurationHelper::FromTimeSpan(std::chrono::milliseconds(150)));
    CubicEase easing;
    easing.EasingMode(EasingMode::EaseOut);
    height.EasingFunction(easing);
    Storyboard storyboard;
    Storyboard::SetTarget(height, bar);
    Storyboard::SetTargetProperty(height, L"Height");
    storyboard.Children().Append(height);
    storyboard.Completed([weak = get_weak(), target = make_weak(bar), id, revision,
                          active](auto const &, auto const &) {
        if (const auto self = weak.get())
            if (const auto found = self->compactMotions.find(std::wstring{id});
                found != self->compactMotions.end() && found->second.revision == revision)
                if (const auto header = target.get())
                {
                    found->second.animation.as<Storyboard>().Stop();
                    header.Height(active ? std::numeric_limits<double>::quiet_NaN() : 0);
                    header.Visibility(active ? Visibility::Visible : Visibility::Collapsed);
                    self->QueueCompactPlacement();
                }
    });
    motion.animation = storyboard;
    storyboard.Begin();
    UpdateCompactMetadataMotion(row);
}

void MainWindow::StopCompactMetadataMotion(CompactMotion &motion)
{
    if (motion.metadataTarget)
    {
        if (motion.metadataAnimation)
            motion.metadataTarget.StopAnimation(
                motion.metadataAnimation
                    .as<Microsoft::UI::Composition::ICompositionAnimationBase>());
        motion.metadataTarget.Translation({0, 0, 0});
    }
    motion.metadataAnimation = nullptr;
    motion.metadataTarget = nullptr;
    motion.metadataOverflow.reset();
}

void MainWindow::UpdateCompactMetadataMotion(FrameworkElement const &row)
{
    if (!trayFlyoutContent)
        return;
    const auto id = unbox_value<hstring>(row.Tag());
    auto found = compactMotions.find(std::wstring{id});
    const auto viewport = row.FindName(L"CompactMetadataViewport").as<ScrollViewer>();
    const auto label = row.FindName(L"CompactDeviceMetadata").as<TextBlock>();
    const auto overflow = std::max(0., label.ActualWidth() - viewport.ActualWidth());
    if (compactActiveDevice != id ||
        row.FindName(L"CompactActionBar").as<UIElement>().Visibility() != Visibility::Visible ||
        !label.IsLoaded() || !CompactAnimationsEnabled() || viewport.ActualWidth() <= 0 ||
        overflow <= 1)
    {
        if (found != compactMotions.end())
            StopCompactMetadataMotion(found->second);
        return;
    }
    auto &motion = compactMotions[std::wstring{id}];
    if (motion.metadataAnimation && motion.metadataOverflow &&
        std::abs(*motion.metadataOverflow - overflow) < 1)
        return;
    StopCompactMetadataMotion(motion);
    viewport.ChangeView(box_value(0.0).as<Windows::Foundation::IReference<double>>(), nullptr,
                        nullptr, true);
    const auto compositor =
        Microsoft::UI::Xaml::Hosting::ElementCompositionPreview::GetElementVisual(row).Compositor();
    const auto travel = std::max(1.5, overflow / 28.);
    constexpr double pause = 1.2;
    const auto duration = 2 * (travel + pause);
    const auto linear = compositor.CreateLinearEasingFunction();
    const auto animation = compositor.CreateVector3KeyFrameAnimation();
    animation.Target(L"Translation");
    animation.Duration(std::chrono::milliseconds(static_cast<int64_t>(duration * 1000)));
    animation.IterationBehavior(Microsoft::UI::Composition::AnimationIterationBehavior::Forever);
    animation.InsertKeyFrame(0, {0, 0, 0});
    animation.InsertKeyFrame(static_cast<float>(pause / duration), {0, 0, 0}, linear);
    animation.InsertKeyFrame(static_cast<float>((pause + travel) / duration),
                             {-static_cast<float>(overflow), 0, 0}, linear);
    animation.InsertKeyFrame(static_cast<float>((2 * pause + travel) / duration),
                             {-static_cast<float>(overflow), 0, 0}, linear);
    animation.InsertKeyFrame(1, {0, 0, 0}, linear);
    motion.metadataTarget = label;
    motion.metadataAnimation = animation;
    motion.metadataOverflow = overflow;
    label.StartAnimation(animation);
}

void MainWindow::UpdateCompactFocus()
{
    if (!trayFlyoutContent || !trayFlyoutDevices || compactActiveDevice.empty())
        return;
    const auto glass = trayFlyoutContent.FindName(L"CompactFocusBackdrop").as<Border>();
    if (!glass.IsLoaded() || glass.ActualWidth() <= 0 || glass.ActualHeight() <= 0)
        return;
    const auto bounds = CompactFocusBounds(glass, trayFlyoutDevices, compactActiveDevice);
    if (!bounds)
    {
        // The active row is not realized yet during the first layout pass.
        // Only dismiss after it has been visible once; genuine off-screen rows
        // then remain dismissible even if virtualization unloads them.
        if (!compactActiveReady)
            return;
        if (!compactFocusDismissPending)
        {
            compactFocusDismissPending = true;
            if (!DispatcherQueue().TryEnqueue([weak = get_weak()] {
                    if (auto self = weak.get())
                    {
                        self->compactFocusDismissPending = false;
                        if (!self->compactActiveReady || !self->trayFlyoutContent ||
                            !self->trayFlyoutDevices || self->compactActiveDevice.empty())
                            return;
                        const auto currentGlass =
                            self->trayFlyoutContent.FindName(L"CompactFocusBackdrop").as<Border>();
                        if (currentGlass.IsLoaded() &&
                            !CompactFocusBounds(currentGlass, self->trayFlyoutDevices,
                                                self->compactActiveDevice))
                            self->SetCompactActiveDevice(L"", false);
                    }
                }))
                compactFocusDismissPending = false;
        }
        return;
    }
    compactActiveReady = true;
    const Windows::Foundation::Size size{static_cast<float>(glass.ActualWidth()),
                                         static_cast<float>(glass.ActualHeight())};
    if (*bounds == compactFocusBounds && size == compactFocusSize)
        return;
    compactFocusBounds = *bounds;
    compactFocusSize = size;
    SetFrostedBackdropCutout(glass, *bounds);
}

void MainWindow::AnimateCompactWindow(Window const &window, bool closing)
{
    if (compactWindowMotion)
        compactWindowMotion.Stop();
    if (!CompactAnimationsEnabled())
    {
        if (closing)
            // Finish the activation/input callback before destroying its window.
            DispatcherQueue().TryEnqueue([weak = get_weak(), window] {
                window.Close();
                if (auto self = weak.get())
                    self->CloseUnusedTrayOwner();
            });
        else
            window.AppWindow().Move(compactWindowPosition);
        return;
    }
    const auto appWindow = window.AppWindow();
    const auto resting = compactWindowPosition;
    const Windows::Graphics::PointInt32 displaced{resting.X + compactSlideOffset.X,
                                                  resting.Y + compactSlideOffset.Y};
    const auto from = closing ? appWindow.Position() : displaced;
    const auto to = closing ? displaced : resting;
    const auto started = std::chrono::steady_clock::now();
    const auto duration = std::chrono::milliseconds(closing ? 160 : 220);
    if (!closing)
        appWindow.Move(from);
    compactWindowMotion = DispatcherQueue().CreateTimer();
    compactWindowMotion.Interval(std::chrono::milliseconds(16));
    compactWindowMotion.Tick([weak = get_weak(), window, from, to, started, duration,
                              closing](auto const &timer, auto const &) {
        const auto self = weak.get();
        if (!self || self->closed)
        {
            timer.Stop();
            return;
        }
        const auto elapsed = std::chrono::steady_clock::now() - started;
        const auto progress = std::clamp(std::chrono::duration<double>(elapsed).count() /
                                             std::chrono::duration<double>(duration).count(),
                                         0., 1.);
        const auto eased = closing ? progress * progress * progress : 1 - std::pow(1 - progress, 3);
        window.AppWindow().Move(
            {static_cast<int32_t>(std::lround(from.X + (to.X - from.X) * eased)),
             static_cast<int32_t>(std::lround(from.Y + (to.Y - from.Y) * eased))});
        if (progress >= 1)
        {
            timer.Stop();
            if (closing)
            {
                window.Close();
                self->CloseUnusedTrayOwner();
            }
            else
                self->QueueCompactPlacement();
        }
    });
    compactWindowMotion.Start();
}
} // namespace winrt::PowerDockUI::implementation
