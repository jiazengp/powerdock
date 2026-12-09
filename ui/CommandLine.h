#pragma once
#include <windows.h>
#include <cerrno>
#include <cwchar>

// Parses a complete base-10 unsigned value. The host passes handles and PIDs
// as decimal strings; a partial or out-of-range token must not become zero.
inline bool TryParseUnsigned(wchar_t const *text, unsigned long long &value) noexcept
{
    // wcstoull accepts a leading minus sign and whitespace; neither is valid
    // for a handle or PID.
    if (!text || text[0] < L'0' || text[0] > L'9')
        return false;
    wchar_t *end = nullptr;
    errno = 0;
    const auto parsed = std::wcstoull(text, &end, 10);
    if (errno == ERANGE || end == text || !end || *end != L'\0')
        return false;
    value = parsed;
    return true;
}
