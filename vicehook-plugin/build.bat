@echo off
rem Builds ViceBenchNatives.asi (double-click, or run from a prompt). Then
rem copy it into the game's mods folder -- it works with or without Kerosene
rem installed alongside it; this is a standalone ViceHook plugin, not a
rem Kerosene addon (see ../kerosene-addon for that, separate, thing).
setlocal
cd /d "%~dp0"
echo %CMDCMDLINE% | findstr /I /C:"/c " >nul && set "PAUSE_AT_END=1"
where cl >nul 2>&1 && goto have_cl
set "VCVARS="
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%VSWHERE%" goto no_vswhere
setlocal EnableDelayedExpansion
for /f "usebackq delims=" %%I in (`""!VSWHERE!" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath"`) do if exist "%%I\VC\Auxiliary\Build\vcvars64.bat" set "VCVARS=%%I\VC\Auxiliary\Build\vcvars64.bat"
endlocal & set "VCVARS=%VCVARS%"
:no_vswhere
if not defined VCVARS (echo Visual Studio's C++ compiler was not found: install "Desktop development with C++", or run this from an x64 Native Tools prompt. & goto fail)
call "%VCVARS%" >nul
where cl >nul 2>&1 || (echo cl.exe is still not available. & goto fail)
:have_cl

if not defined VICEHOOK_SDK (
    echo Set VICEHOOK_SDK to a ViceHook SDK checkout first, e.g.:
    echo     set VICEHOOK_SDK=C:\path\to\ViceHook\sdk\vicehook ^&^& build.bat
    echo ^(the same SDK folder Kerosene's own build.bat uses -- see ACDevkit/Kerosene's build instructions^)
    goto fail
)
if not exist "%VICEHOOK_SDK%\inc\natives.h" (
    echo Can't find inc\natives.h under "%VICEHOOK_SDK%".
    goto fail
)

set "VHLIBDIR="
if exist "%VICEHOOK_SDK%\ViceHook.lib" set "VHLIBDIR=%VICEHOOK_SDK%"
if exist "%VICEHOOK_SDK%\lib\ViceHook.lib" set "VHLIBDIR=%VICEHOOK_SDK%\lib"
if defined VHLIBDIR goto have_lib
if not exist "%VICEHOOK_SDK%\ViceHook.def" (
    echo The ViceHook SDK has neither ViceHook.lib nor ViceHook.def under "%VICEHOOK_SDK%".
    goto fail
)
lib /nologo /machine:x64 /def:"%VICEHOOK_SDK%\ViceHook.def" /out:ViceHook.lib >nul
if errorlevel 1 (echo Could not make ViceHook.lib from "%VICEHOOK_SDK%\ViceHook.def". & goto fail)
set "VHLIBDIR=%CD%"
:have_lib

rem /Brepro: undocumented MSVC linker flag — zeroes the PE timestamp and other
rem non-deterministic fields, so rebuilding these sources yields identical bytes
rem (the release checksum pins in src-tauri/src/plugin_install.rs rely on it).
cl /nologo /std:c++17 /O2 /EHsc /MT /LD /utf-8 /Brepro /D_CRT_SECURE_NO_WARNINGS /DNOMINMAX /I"%VICEHOOK_SDK%\inc" vice_bench_natives.cpp /Fe:ViceBenchNatives.asi /link /LIBPATH:"%VHLIBDIR%" ViceHook.lib /NOLOGO
if errorlevel 1 goto fail
del vice_bench_natives.obj ViceBenchNatives.exp ViceBenchNatives.lib 2>nul
echo Built ViceBenchNatives.asi
goto done
:fail
echo Build stopped.
set "FAILED=1"
:done
if defined PAUSE_AT_END pause
if defined FAILED exit /b 1
exit /b 0
