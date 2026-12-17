@echo off
rem Builds the working tree and installs it as `noble-dev`, next to (never over)
rem a stable `noble` from `cargo install noble` or a release. Works while
rem noble-dev.exe is running: Windows refuses to overwrite a running .exe but
rem allows renaming it.
setlocal
if defined CARGO_HOME (set "BIN=%CARGO_HOME%\bin") else (set "BIN=%USERPROFILE%\.cargo\bin")
if not exist "%BIN%" mkdir "%BIN%"
set "STAGE=%BIN%\.noble-dev-%RANDOM%-%RANDOM%"
mkdir "%STAGE%" || (
  echo NOBLE install failed: could not create the staging folder.
  exit /b 1
)
rem Let Cargo find the actual artifact rather than guessing from the target folder.
cargo install --path "%~dp0." --root "%STAGE%" --bin noble --locked --no-track --quiet
if errorlevel 1 (
  rmdir /s /q "%STAGE%"
  echo NOBLE build failed.
  exit /b 1
)
"%STAGE%\bin\noble.exe" --version >nul
if errorlevel 1 (
  rmdir /s /q "%STAGE%"
  echo NOBLE install failed: the built binary does not run on this machine.
  exit /b 1
)
rem A free name to move the running binary aside to: an older one may still be running in another
rem window (it cannot be deleted then), so numbered names are tried, as `noble update` does.
set "OLD="
for %%n in (old old2 old3 old4 old5 old6 old7 old8 old9) do (
  if not defined OLD (
    del /q "%BIN%\noble-dev.%%n.exe" 2>nul
    if not exist "%BIN%\noble-dev.%%n.exe" set "OLD=%BIN%\noble-dev.%%n.exe"
  )
)
if not defined OLD (
  rmdir /s /q "%STAGE%"
  echo NOBLE install failed: close some noble-dev windows and try again.
  exit /b 1
)
if exist "%BIN%\noble-dev.exe" (
  move /y "%BIN%\noble-dev.exe" "%OLD%" >nul
  if errorlevel 1 (
    rmdir /s /q "%STAGE%"
    echo NOBLE install failed: could not move the old binary.
    exit /b 1
  )
)
move /y "%STAGE%\bin\noble.exe" "%BIN%\noble-dev.exe" >nul
if errorlevel 1 (
  if exist "%OLD%" move /y "%OLD%" "%BIN%\noble-dev.exe" >nul
  rmdir /s /q "%STAGE%"
  echo NOBLE install failed.
  exit /b 1
)
rmdir /s /q "%STAGE%"
for /f "delims=" %%v in ('"%BIN%\noble-dev.exe" --version') do echo Installed: %%v  ^(run: noble-dev^)
