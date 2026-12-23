@echo off
setlocal
cd /d "%~dp0"
rem Builds Praxel: release\Praxel.exe and, with NSIS installed, release\PraxelSetup-<version>.exe
where cargo >nul 2>nul || (
    echo Rust isn't installed. Get it from https://rustup.rs, say yes to the Visual Studio build tools, then run this again.
    goto :error
)
set "VER="
for /f "tokens=2 delims== " %%v in ('findstr /b /c:"version" Cargo.toml') do if not defined VER set "VER=%%~v"
echo Building Praxel %VER% ^(the first time takes several minutes^)...
set "EXTRA="
rem NASM makes AVIF faster. It's optional: winget install NASM.NASM
where nasm >nul 2>nul && set "EXTRA=--features asm"
if not defined EXTRA if exist "%ProgramFiles%\NASM\nasm.exe" (
    set "PATH=%PATH%;%ProgramFiles%\NASM"
    set "EXTRA=--features asm"
)
cargo build --release %EXTRA% || goto :error
if not exist release mkdir release
copy /y "target\release\Praxel.exe" "release\Praxel.exe" >nul || goto :error
rem Copies of the old ImageGen look for ImageGen.zip, so this is what moves them over to Praxel
if exist release\zip rmdir /s /q release\zip
mkdir release\zip
copy /y "release\Praxel.exe" "release\zip\ImageGen.exe" >nul
powershell -NoProfile -Command "Compress-Archive -Force -Path 'release\zip\ImageGen.exe' -DestinationPath 'release\ImageGen.zip'" || goto :error
rmdir /s /q release\zip
set "NSIS="
where makensis >nul 2>nul && set "NSIS=makensis"
if not defined NSIS if exist "%ProgramFiles(x86)%\NSIS\makensis.exe" set "NSIS=%ProgramFiles(x86)%\NSIS\makensis.exe"
if not defined NSIS (
    echo NSIS isn't installed, so there's no installer this time. Get it from https://nsis.sourceforge.io or run: winget install NSIS.NSIS
    goto :done
)
"%NSIS%" /V2 /DVERSION=%VER% installer\setup.nsi || goto :error
echo Made release\PraxelSetup-%VER%.exe
:done
echo Done.
if not "%1"=="nopause" pause
exit /b 0
:error
echo.
echo The build stopped - see the message above.
if not "%1"=="nopause" pause
exit /b 1
