@echo off
rem Builds ViceBenchControl.asi (double-click, or run from a prompt). Then
rem copy ViceBenchControl.asi next to Kerosene.asi in the game's mods folder.
rem Needs only Kerosene's include\kerosene_addon.h: no ViceHook SDK, and no
rem dependency on vicebench or the rest of this repo.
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

if not defined KEROSENE_INCLUDE (
    echo Set KEROSENE_INCLUDE to your Kerosene checkout's include folder first ^&^& build.bat, e.g.:
    echo     set KEROSENE_INCLUDE=C:\path\to\Kerosene\include ^&^& build.bat
    echo ^(the folder containing kerosene_addon.h -- the same include folder Kerosene's own build uses^)
    goto fail
)
if not exist "%KEROSENE_INCLUDE%\kerosene_addon.h" (
    echo Can't find kerosene_addon.h under "%KEROSENE_INCLUDE%".
    echo Point KEROSENE_INCLUDE at your Kerosene checkout's include folder and run this again.
    goto fail
)

rem /Brepro: undocumented MSVC linker flag — zeroes the PE timestamp and other
rem non-deterministic fields, so rebuilding these sources yields identical bytes
rem (the release checksum pins in src-tauri/src/plugin_install.rs rely on it).
cl /nologo /std:c++17 /O2 /EHsc /MT /LD /utf-8 /Brepro /I"%KEROSENE_INCLUDE%" vice_bench_control.cpp /Fe:ViceBenchControl.asi /link /NOLOGO
if errorlevel 1 goto fail
del vice_bench_control.obj ViceBenchControl.exp ViceBenchControl.lib 2>nul
echo Built ViceBenchControl.asi
goto done
:fail
echo Build stopped.
set "FAILED=1"
:done
if defined PAUSE_AT_END pause
if defined FAILED exit /b 1
exit /b 0
