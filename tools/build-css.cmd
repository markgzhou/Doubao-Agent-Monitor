@echo off
rem ============================================================
rem  Generate src\style.css (Tailwind v4 build output)
rem  Only needed when changing styles; the app itself needs no Node.
rem  First run installs deps into tools\node_modules (gitignored).
rem  Usage: tools\build-css.cmd
rem ============================================================
setlocal
cd /d "%~dp0"

if not exist "node_modules\tailwindcss\package.json" (
  echo [build-css] installing dev dependencies...
  call npm install --no-audit --no-fund
  if errorlevel 1 (
    echo [build-css] npm install failed
    exit /b 1
  )
)

call npx --no-install @tailwindcss/cli -i tailwind/input.css -o ..\src\style.css --minify
if errorlevel 1 (
  echo [build-css] tailwind build failed
  exit /b 1
)
echo [build-css] wrote src\style.css
