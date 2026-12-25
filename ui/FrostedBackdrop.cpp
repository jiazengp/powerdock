#include "pch.h"
#include "FrostedBackdrop.h"
#include <utility>
#include <d2d1.h>
#include <d2d1effects.h>
#include <windows.graphics.effects.interop.h>
#include <windows.graphics.interop.h>
#include <winrt/Microsoft.UI.Composition.h>
#include <winrt/Microsoft.UI.Composition.SystemBackdrops.h>
#include <winrt/Microsoft.UI.Xaml.Hosting.h>
#include <winrt/Windows.Graphics.Effects.h>
#include <winrt/Windows.Graphics.h>

using namespace winrt;
using namespace Microsoft::UI::Composition;
using namespace Microsoft::UI::Composition::SystemBackdrops;
using namespace Microsoft::UI::Xaml;
using namespace Microsoft::UI::Xaml::Controls;
using namespace Microsoft::UI::Xaml::Hosting;
using namespace Windows::Graphics::Effects;

namespace winrt::PowerDockUI::implementation
{
namespace
{
constexpr auto blurProperty = L"FrostedBlur.BlurAmount";
struct FrostedContentState : implements<FrostedContentState, Windows::Foundation::IInspectable>
{
    weak_ref<FrameworkElement> sourceHost{};
    weak_ref<FrameworkElement> source{};
    CompositionVisualSurface capture{nullptr};
    CompositionEffectBrush brush{nullptr};
    SpriteVisual visual{nullptr};
    CompositionGeometricClip focusClip{nullptr};
    CompositionScopedBatch batch{nullptr};
    com_ptr<ID2D1Factory> factory{nullptr};
    uint64_t revision{};
    float targetBlur{-1};
};

com_ptr<FrostedContentState> ContentState(Border const &host)
{
    const auto value = host.Resources().Lookup(box_value(L"FrostedContentState"));
    return get_self<FrostedContentState>(value)->get_strong();
}

void RestoreFrostedContent(FrostedContentState &state)
{
    if (auto sourceHost = state.sourceHost.get(); sourceHost && sourceHost.IsLoaded())
        ElementCompositionPreview::GetElementVisual(sourceHost).Clip(nullptr);
    state.visual.Opacity(0);
    state.capture.SourceVisual(nullptr);
}

struct WindowAcrylicBackdrop : Media::SystemBackdropT<WindowAcrylicBackdrop>
{
    explicit WindowAcrylicBackdrop(bool keepAcrylic)
    {
        if (keepAcrylic)
        {
            transientConfiguration = SystemBackdropConfiguration{};
            transientConfiguration.IsInputActive(true);
        }
    }

    DesktopAcrylicController controller{nullptr};
    SystemBackdropConfiguration transientConfiguration{nullptr};

    SystemBackdropConfiguration Configuration(ICompositionSupportsSystemBackdrop const &target,
                                              XamlRoot const &root)
    {
        auto defaults = GetDefaultSystemBackdropConfiguration(target, root);
        if (!transientConfiguration)
            return defaults;
        transientConfiguration.Theme(defaults.Theme());
        transientConfiguration.IsHighContrast(defaults.IsHighContrast());
        return transientConfiguration;
    }

    void OnTargetConnected(ICompositionSupportsSystemBackdrop const &target, XamlRoot const &root)
    {
        Media::SystemBackdropT<WindowAcrylicBackdrop>::OnTargetConnected(target, root);
        controller = DesktopAcrylicController{};
        controller.Kind(DesktopAcrylicKind::Thin);
        controller.SetSystemBackdropConfiguration(Configuration(target, root));
        check_bool(controller.AddSystemBackdropTarget(target));
    }
    void OnTargetDisconnected(ICompositionSupportsSystemBackdrop const &target)
    {
        Media::SystemBackdropT<WindowAcrylicBackdrop>::OnTargetDisconnected(target);
        if (controller)
        {
            controller.Close();
            controller = nullptr;
        }
    }
    void OnDefaultSystemBackdropConfigurationChanged(
        ICompositionSupportsSystemBackdrop const &target, XamlRoot const &root)
    {
        Media::SystemBackdropT<WindowAcrylicBackdrop>::OnDefaultSystemBackdropConfigurationChanged(
            target, root);
        if (controller)
        {
            const auto configuration = Configuration(target, root);
            if (!transientConfiguration)
                controller.SetSystemBackdropConfiguration(configuration);
        }
    }
};

struct FocusGeometry : implements<FocusGeometry, Windows::Graphics::IGeometrySource2D,
                                  ABI::Windows::Graphics::IGeometrySource2DInterop>
{
    explicit FocusGeometry(com_ptr<ID2D1Geometry> value) : geometry(std::move(value))
    {
    }
    com_ptr<ID2D1Geometry> geometry;
    HRESULT __stdcall GetGeometry(ID2D1Geometry **value) noexcept override
    {
        geometry.copy_to(value);
        return S_OK;
    }
    HRESULT __stdcall TryGetGeometryUsingFactory(ID2D1Factory *,
                                                 ID2D1Geometry **value) noexcept override
    {
        *value = nullptr;
        return S_OK;
    }
};

// Describe the system Direct2D effect directly; no Win2D package is needed.
struct BackdropBlurEffect : implements<BackdropBlurEffect, IGraphicsEffect, IGraphicsEffectSource,
                                       ABI::Windows::Graphics::Effects::IGraphicsEffectD2D1Interop>
{
    IGraphicsEffectSource source{CompositionEffectSourceParameter{L"Content"}};
    hstring name{L"FrostedBlur"};

    hstring Name() const
    {
        return name;
    }
    void Name(hstring const &value)
    {
        name = value;
    }
    HRESULT __stdcall GetEffectId(GUID *id) noexcept override
    {
        *id = CLSID_D2D1GaussianBlur;
        return S_OK;
    }
    HRESULT __stdcall GetNamedPropertyMapping(
        LPCWSTR property, UINT *index,
        ABI::Windows::Graphics::Effects::GRAPHICS_EFFECT_PROPERTY_MAPPING *mapping) noexcept
        override
    {
        if (std::wstring_view{property} != L"BlurAmount")
            return E_INVALIDARG;
        *index = D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION;
        *mapping = ABI::Windows::Graphics::Effects::GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        return S_OK;
    }
    HRESULT __stdcall GetPropertyCount(UINT *count) noexcept override
    {
        *count = 3;
        return S_OK;
    }
    HRESULT __stdcall GetProperty(
        UINT index, ABI::Windows::Foundation::IPropertyValue **value) noexcept override
    {
        *value = nullptr;
        try
        {
            Windows::Foundation::IInspectable property{nullptr};
            switch (index)
            {
            case D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION:
                property = Windows::Foundation::PropertyValue::CreateSingle(6.f);
                break;
            case D2D1_GAUSSIANBLUR_PROP_OPTIMIZATION:
                property = Windows::Foundation::PropertyValue::CreateUInt32(
                    D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED);
                break;
            case D2D1_GAUSSIANBLUR_PROP_BORDER_MODE:
                property = Windows::Foundation::PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD);
                break;
            default:
                return E_INVALIDARG;
            }
            property.as<ABI::Windows::Foundation::IPropertyValue>().copy_to(value);
            return S_OK;
        }
        catch (...)
        {
            // This COM callback must translate allocation/WinRT failures to HRESULT.
            return to_hresult();
        }
    }
    HRESULT __stdcall GetSource(
        UINT index,
        ABI::Windows::Graphics::Effects::IGraphicsEffectSource **value) noexcept override
    {
        *value = nullptr;
        if (index != 0)
            return E_INVALIDARG;
        source.as<ABI::Windows::Graphics::Effects::IGraphicsEffectSource>().copy_to(value);
        return S_OK;
    }
    HRESULT __stdcall GetSourceCount(UINT *count) noexcept override
    {
        *count = 1;
        return S_OK;
    }
};

bool FrostedEffectsEnabled()
{
    HIGHCONTRASTW contrast{sizeof(contrast), 0, nullptr};
    return SystemParametersInfoW(SPI_GETHIGHCONTRAST, sizeof(contrast), &contrast, 0) &&
           (contrast.dwFlags & HCF_HIGHCONTRASTON) == 0 &&
           Windows::UI::ViewManagement::UISettings{}.AdvancedEffectsEnabled();
}
} // namespace

Media::SystemBackdrop CreateWindowAcrylicBackdrop(bool keepAcrylic)
{
    return make<WindowAcrylicBackdrop>(keepAcrylic).as<Media::SystemBackdrop>();
}

void InitializeFrostedBackdrop(Border const &host, FrameworkElement const &sourceHost,
                               FrameworkElement const &source)
{
    auto state = make_self<FrostedContentState>();
    state->sourceHost = make_weak(sourceHost);
    state->source = make_weak(source);
    host.Resources().Insert(box_value(L"FrostedContentState"),
                            state.as<Windows::Foundation::IInspectable>());
    host.Loaded([](Windows::Foundation::IInspectable const &sender, RoutedEventArgs const &) {
        const auto border = sender.as<Border>();
        SetFrostedBackdrop(border, unbox_value_or<bool>(border.Tag(), false),
                           std::chrono::milliseconds(0));
    });
    source.SizeChanged([weak = state->get_weak()](auto const &, SizeChangedEventArgs const &e) {
        if (auto current = weak.get(); current && current->capture)
            current->capture.SourceSize(
                {std::max(1.f, e.NewSize().Width), std::max(1.f, e.NewSize().Height)});
    });
    host.Unloaded([weak = state->get_weak()](auto const &, auto const &) {
        if (auto current = weak.get(); current && current->capture)
        {
            ++current->revision;
            current->capture.SourceVisual(nullptr);
        }
    });
}

void SetFrostedBackdrop(Border const &host, bool visible, std::chrono::milliseconds duration)
{
    const bool previous = unbox_value_or<bool>(host.Tag(), false);
    host.Tag(box_value(visible));
    // Keep these hosts on the Composition path; even assigning a null XAML
    // OpacityTransition reserves the facade and prevents GetElementVisual.
    if (!host.IsLoaded())
        return;
    const auto state = ContentState(host);
    const auto source = state->source.get();
    if (!source)
        return;
    const auto backing = ElementCompositionPreview::GetElementVisual(host);
    const auto compositor = backing.Compositor();
    bool created = false;
    if (visible && !state->visual)
    {
        state->capture = compositor.CreateVisualSurface();
        const auto content = compositor.CreateSurfaceBrush(state->capture);
        content.Stretch(CompositionStretch::Fill);
        const auto factory =
            compositor.CreateEffectFactory(make<BackdropBlurEffect>(), {blurProperty});
        state->brush = factory.CreateBrush();
        state->brush.SetSourceParameter(L"Content", content);
        state->brush.Properties().InsertScalar(blurProperty, 0);
        state->visual = compositor.CreateSpriteVisual();
        state->visual.Comment(L"FrostedContent");
        state->visual.RelativeSizeAdjustment({1, 1});
        state->visual.Brush(state->brush);
        state->visual.Opacity(0);
        ElementCompositionPreview::SetElementChildVisual(host, state->visual);
        created = true;
    }
    if (!state->visual)
        return;
    if (visible)
    {
        const auto sourceVisual = ElementCompositionPreview::GetElementVisual(source);
        if (state->capture.SourceVisual() != sourceVisual)
            state->capture.SourceVisual(sourceVisual);
        state->capture.SourceSize({static_cast<float>(std::max(1., source.ActualWidth())),
                                   static_cast<float>(std::max(1., source.ActualHeight()))});
    }
    const bool effects = visible && FrostedEffectsEnabled();
    if (visible)
    {
        state->visual.Opacity(effects ? 1.f : 0.f);
        if (auto sourceHost = state->sourceHost.get(); sourceHost && sourceHost.IsLoaded())
            ElementCompositionPreview::GetElementVisual(sourceHost)
                .Clip(effects ? state->focusClip : nullptr);
    }
    const float amount = effects ? 6.f : 0.f;
    if (previous == visible && !created && state->targetBlur == amount && duration.count() > 0)
        return;
    state->targetBlur = amount;
    const auto revision = ++state->revision;
    if (duration.count() == 0)
    {
        state->brush.StopAnimation(blurProperty);
        state->brush.Properties().InsertScalar(blurProperty, amount);
        if (!visible)
            RestoreFrostedContent(*state);
        return;
    }
    state->batch = compositor.CreateScopedBatch(CompositionBatchTypes::Animation);
    state->batch.Completed(
        [weak = state->get_weak(), revision, visible](auto const &, auto const &) {
            if (auto current = weak.get(); current && current->revision == revision && !visible)
                RestoreFrostedContent(*current);
        });
    const auto blur = compositor.CreateScalarKeyFrameAnimation();
    blur.Duration(duration);
    blur.InsertExpressionKeyFrame(0, L"this.StartingValue");
    blur.InsertKeyFrame(1, amount);
    state->brush.StartAnimation(blurProperty, blur);
    state->batch.End();
}

void SetFrostedBackdropCutout(Border const &host, Windows::Foundation::Rect const &cutout)
{
    const auto visual = ElementCompositionPreview::GetElementChildVisual(host);
    if (!visual)
        return;
    const auto state = ContentState(host);
    if (!state->factory)
        check_hresult(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, state->factory.put()));
    const auto factory = state->factory;
    const auto radius = static_cast<float>(host.CornerRadius().TopLeft);
    com_ptr<ID2D1RoundedRectangleGeometry> outer, inner;
    check_hresult(factory->CreateRoundedRectangleGeometry(
        {{0, 0, static_cast<float>(host.ActualWidth()), static_cast<float>(host.ActualHeight())},
         radius,
         radius},
        outer.put()));
    check_hresult(factory->CreateRoundedRectangleGeometry(
        {{cutout.X, cutout.Y, cutout.X + cutout.Width, cutout.Y + cutout.Height}, radius, radius},
        inner.put()));
    // One continuous glass plane; the focused item and its toolbar remain clear.
    std::array<ID2D1Geometry *, 2> shapes{outer.get(), inner.get()};
    com_ptr<ID2D1GeometryGroup> group;
    check_hresult(factory->CreateGeometryGroup(D2D1_FILL_MODE_ALTERNATE, shapes.data(),
                                               static_cast<UINT>(shapes.size()), group.put()));
    const auto compositor = visual.Compositor();
    const auto geometry = compositor.CreatePathGeometry(
        CompositionPath{make<FocusGeometry>(group.as<ID2D1Geometry>())});
    visual.Clip(compositor.CreateGeometricClip(geometry));
    if (auto sourceHost = state->sourceHost.get())
    {
        // Clip only the ancestor of the capture source. The surface still sees
        // the complete subtree, while sharp text outside the focus is not drawn.
        const auto clear = compositor.CreatePathGeometry(
            CompositionPath{make<FocusGeometry>(inner.as<ID2D1Geometry>())});
        state->focusClip = compositor.CreateGeometricClip(clear);
        ElementCompositionPreview::GetElementVisual(sourceHost)
            .Clip(FrostedEffectsEnabled() ? state->focusClip : nullptr);
    }
}
} // namespace winrt::PowerDockUI::implementation
