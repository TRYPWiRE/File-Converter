@echo off
setlocal
cd /d "%~dp0"
rem Publishes the version made by build.bat to GitHub, then opens the App Updates Bot so you can check the
rem announcement before it's sent. Needs git and the GitHub CLI (https://cli.github.com).
set "REPO=TRYPWiRE/File-Converter"
set "VER="
for /f "tokens=2 delims== " %%v in ('findstr /b /c:"version" Cargo.toml') do if not defined VER set "VER=%%~v"
for %%f in ("release\PraxelSetup-%VER%.exe" "release\ImageGen.zip") do if not exist %%f (
    echo %%f isn't there. Run build.bat first.
    goto :error
)
where git >nul 2>nul || (echo Git isn't installed. Get it from https://git-scm.com & goto :error)
where gh >nul 2>nul || (echo The GitHub CLI isn't installed. Get it from https://cli.github.com & goto :error)
gh auth status >nul 2>nul || gh auth login --hostname github.com --git-protocol https --web || goto :error
gh auth setup-git >nul 2>nul

if not exist ".git" (
    echo.
    echo This is the first time. The code in %REPO% will become Praxel's Rust code.
    echo The old Python files stay in the repo's history, so nothing is lost.
    choice /c YN /m "Carry on"
    if errorlevel 2 exit /b 1
    git init -q -b main || goto :error
    git remote add origin https://github.com/%REPO%.git || goto :error
    git fetch -q origin main || goto :error
    git reset -q origin/main || goto :error
)
git config user.email >nul 2>nul || for /f "delims=" %%u in ('gh api user --jq .login') do (
    git config user.name "%%u"
    git config user.email "%%u@users.noreply.github.com"
)
git add -A || goto :error
git commit -q -m "Praxel %VER%" >nul 2>nul
git push -q origin HEAD:main || goto :error

rem the "New in" part of the README becomes the release notes
powershell -NoProfile -Command "$t=[IO.File]::ReadAllText('README.md'); $m=[regex]::Match($t,'(?ms)^## New in v%VER%\s*$(.*?)(?=^## |\z)'); [IO.File]::WriteAllText('release\notes.md',$m.Groups[1].Value.Trim())" || goto :error
gh release view v%VER% --repo %REPO% >nul 2>nul
if errorlevel 1 (
    gh release create v%VER% "release\PraxelSetup-%VER%.exe" "release\ImageGen.zip" --repo %REPO% --target main --title "Praxel %VER%" --notes-file release\notes.md || goto :error
) else (
    gh release upload v%VER% "release\PraxelSetup-%VER%.exe" "release\ImageGen.zip" --repo %REPO% --clobber || goto :error
)
echo.
echo Published Praxel %VER%. Installed copies will offer the update.
if exist "%APPDATA%\AppUpdatesBot\announce.bat" (
    call "%APPDATA%\AppUpdatesBot\announce.bat" praxel --version %VER% --folder "%~dp0."
) else (
    echo Open the App Updates Bot once and it will announce your next release for you.
)
if not "%1"=="nopause" pause
exit /b 0
:error
echo.
echo Publishing stopped - see the message above.
if not "%1"=="nopause" pause
exit /b 1
