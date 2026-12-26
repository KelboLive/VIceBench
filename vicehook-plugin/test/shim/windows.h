// The few Win32 names the plugin and the ViceHook SDK headers use, so the
// plugin's own logic can run on any machine. Only for the tests here.
#pragma once
#include <cstdint>
#include <cstdio>
#include <cstring>

#define APIENTRY
#define CALLBACK
#define __declspec(x)
typedef int BOOL;
typedef uint8_t BYTE;
typedef uint16_t WORD;
typedef int16_t SHORT;
typedef uint32_t DWORD;
typedef unsigned long long ULONGLONG;
typedef void* HMODULE;
typedef void* LPVOID;
typedef void* FARPROC;
typedef char CHAR;
typedef void* HWND;
typedef long LONG;
struct RECT {
    LONG left, top, right, bottom;
};
#define TRUE 1
#define FALSE 0
#define MAX_PATH 260
#define DLL_PROCESS_ATTACH 1
#define DLL_PROCESS_DETACH 0
#define MOVEFILE_REPLACE_EXISTING 1
#define CP_ACP 0
#define CP_UTF8 65001
#define MB_ERR_INVALID_CHARS 8

#define VK_BACK 0x08
#define VK_TAB 0x09
#define VK_RETURN 0x0D
#define VK_ESCAPE 0x1B
#define VK_SPACE 0x20
#define VK_PRIOR 0x21
#define VK_NEXT 0x22
#define VK_END 0x23
#define VK_HOME 0x24
#define VK_LEFT 0x25
#define VK_SHIFT 0x10
#define VK_LSHIFT 0xA0
#define VK_UP 0x26
#define VK_RIGHT 0x27
#define VK_DOWN 0x28
#define VK_INSERT 0x2D
#define VK_ADD 0x6B
#define VK_SUBTRACT 0x6D
#define VK_F1 0x70
#define VK_F9 0x78
#define VK_F10 0x79
#define VK_F11 0x7A
#define VK_OEM_5 0xDC
#define VK_OEM_PLUS 0xBB
#define VK_OEM_MINUS 0xBD
#define VK_DELETE 0x2E
#define VK_GAMEPAD_X 0xC5
#define VK_GAMEPAD_Y 0xC6
#define VK_GAMEPAD_VIEW 0xD0
#define VK_GAMEPAD_A 0xC3
#define VK_GAMEPAD_B 0xC4
#define VK_GAMEPAD_RIGHT_SHOULDER 0xC7
#define VK_GAMEPAD_LEFT_SHOULDER 0xC8
#define VK_GAMEPAD_DPAD_UP 0xCB
#define VK_GAMEPAD_DPAD_DOWN 0xCC
#define VK_GAMEPAD_DPAD_LEFT 0xCD
#define VK_GAMEPAD_DPAD_RIGHT 0xCE

ULONGLONG GetTickCount64();
SHORT GetAsyncKeyState(int key);
HMODULE GetModuleHandleW(const wchar_t* name);
FARPROC GetProcAddress(HMODULE module, const char* name);
BOOL DisableThreadLibraryCalls(HMODULE module);
BOOL MoveFileExW(const wchar_t* from, const wchar_t* to, DWORD flags);
FILE* _wfopen(const wchar_t* path, const wchar_t* mode);
int _wremove(const wchar_t* path);
void Sleep(DWORD ms);
void OutputDebugStringA(const char* text);
DWORD GetModuleFileNameW(HMODULE module, wchar_t* out, DWORD size);
int MultiByteToWideChar(unsigned page, DWORD flags, const char* in, int length, wchar_t* out, int size);
int WideCharToMultiByte(unsigned page, DWORD flags, const wchar_t* in, int length, char* out, int size, const char*, BOOL*);
HWND GetForegroundWindow();
DWORD GetWindowThreadProcessId(HWND window, DWORD* process);
DWORD GetCurrentProcessId();
BOOL GetClientRect(HWND window, RECT* out);
