// Files for both plugins, in folders of any name.
//
// Paths are UTF-8 everywhere else in the plugins; only here do they become
// what Windows itself uses. fopen, remove and MoveFileExA read a path in
// Windows' language instead, so a game folder or a user name in another
// alphabet made a plugin look for its files somewhere that doesn't exist.
#pragma once

#include <windows.h>

#include <cstdio>
#include <string>

namespace files {

// `\\?\` lifts Windows' limit of 260 letters, but then takes the path as it
// is: whole, and with backslashes only.
inline std::wstring wide(const std::string& path) {
    const int size = static_cast<int>(path.size());
    // Not UTF-8: then it can only be in Windows' language.
    unsigned from = CP_UTF8;
    int length = MultiByteToWideChar(from, MB_ERR_INVALID_CHARS, path.data(), size, nullptr, 0);
    if (length == 0) {
        from = CP_ACP;
        length = MultiByteToWideChar(from, 0, path.data(), size, nullptr, 0);
    }
    std::wstring out(static_cast<size_t>(length), L'\0');
    MultiByteToWideChar(from, 0, path.data(), size, out.data(), length);
    if (out.size() < 240 || out.rfind(L"\\\\?\\", 0) == 0) return out;
    for (wchar_t& c : out) {
        if (c == L'/') c = L'\\';
    }
    if (out[1] == L':' && out[2] == L'\\') return L"\\\\?\\" + out;
    if (out[0] == L'\\' && out[1] == L'\\') return L"\\\\?\\UNC" + out.substr(1);
    return out;
}

// The folder a plugin was loaded from, with a slash at the end. Empty when
// Windows won't say.
inline std::string folderOf(HMODULE module) {
    std::wstring path(MAX_PATH, L'\0');
    for (;;) {
        const DWORD length = GetModuleFileNameW(module, path.data(), static_cast<DWORD>(path.size()));
        if (length == 0) return std::string();
        if (length < path.size()) {
            path.resize(length);
            break;
        }
        if (path.size() > 32768) return std::string();  // the longest there is
        path.resize(path.size() * 2);
    }
    const size_t slash = path.find_last_of(L"\\/");
    if (slash == std::wstring::npos) return std::string();
    path.resize(slash + 1);
    const int size = static_cast<int>(path.size());
    std::string out(static_cast<size_t>(WideCharToMultiByte(CP_UTF8, 0, path.data(), size, nullptr, 0, nullptr, nullptr)), '\0');
    WideCharToMultiByte(CP_UTF8, 0, path.data(), size, out.data(), static_cast<int>(out.size()), nullptr, nullptr);
    return out;
}

inline bool read(const std::string& path, std::string& out) {
    FILE* f = _wfopen(wide(path).c_str(), L"rb");
    if (!f) return false;
    out.clear();
    char buffer[4096];
    for (size_t n; (n = fread(buffer, 1, sizeof buffer, f)) > 0;) out.append(buffer, n);
    fclose(f);
    return true;
}

inline bool remove(const std::string& path) { return _wremove(wide(path).c_str()) == 0; }

// Written beside it and then put in its place in one go: the app is waiting for
// the file, and must never find half of one, or none where one was.
inline bool write(const std::string& path, const std::string& text) {
    const std::wstring to = wide(path), half = wide(path + ".tmp");
    FILE* f = _wfopen(half.c_str(), L"wb");
    if (!f) return false;
    const bool whole = fwrite(text.data(), 1, text.size(), f) == text.size();
    if (fclose(f) != 0 || !whole) return false;  // the disk is full
    // An antivirus looks at a new file for a moment, and Windows says no
    // meanwhile.
    for (int tries = 0; tries < 5; ++tries) {
        if (MoveFileExW(half.c_str(), to.c_str(), MOVEFILE_REPLACE_EXISTING)) return true;
        Sleep(1);
    }
    return false;
}

}  // namespace files
