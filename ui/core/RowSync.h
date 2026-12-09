#pragma once
#include <cstdint>
#include <map>
#include <set>
#include <string>
#include <vector>
#include <winrt/Microsoft.UI.Xaml.h>
#include <winrt/Windows.Foundation.h>

namespace winrt::PowerDockUI::implementation
{
// Reuse live WinUI rows by key while preserving their order, selection and
// animation state. Both UIElementCollection and ItemCollection expose this
// small native shape (Size/GetAt/IndexOf/RemoveAt/InsertAt).
template <typename Items, typename Value, typename KeyOf, typename Create, typename Update>
void SyncRows(Items const &items, std::vector<Value> const &values, KeyOf const &keyOf,
              Create const &create, Update const &update)
{
    std::set<std::wstring> wanted;
    for (auto const &value : values)
        wanted.emplace(std::wstring{keyOf(value)});

    for (uint32_t index = items.Size(); index > 0; --index)
    {
        auto row = items.GetAt(index - 1).template as<Microsoft::UI::Xaml::FrameworkElement>();
        if (!wanted.contains(std::wstring{unbox_value<hstring>(row.Tag())}))
            items.RemoveAt(index - 1);
    }

    std::map<std::wstring, Microsoft::UI::Xaml::FrameworkElement> existing;
    for (auto const &item : items)
    {
        auto row = item.template as<Microsoft::UI::Xaml::FrameworkElement>();
        existing.emplace(std::wstring{unbox_value<hstring>(row.Tag())}, row);
    }

    for (uint32_t index = 0; index < values.size(); ++index)
    {
        auto const &value = values[index];
        const auto key = std::wstring{keyOf(value)};
        auto found = existing.find(key);
        auto row = found == existing.end() ? create(value) : found->second;
        if (found != existing.end())
            existing.erase(found);
        row.Tag(box_value(hstring{key}));
        uint32_t position{};
        const bool attached = items.IndexOf(row, position);
        if (!attached || position != index)
        {
            if (attached)
                items.RemoveAt(position);
            items.InsertAt(index, row);
        }
        update(row, value);
    }
}
} // namespace winrt::PowerDockUI::implementation
