@echo off
setlocal
cd /d "%~dp0" || exit /b 2
where cargo >nul 2>nul
if errorlevel 1 (
  echo Install Rust stable and Windows build tools first.
  pause
  exit /b 2
)
cargo test --locked --offline || goto failed
cargo build --release --locked --offline || goto failed
if not exist out mkdir out
set "RUN=out\demo-%RANDOM%-%RANDOM%"
mkdir "%RUN%" || goto failed
for %%M in (rc rl rlc) do (
  target\release\ruat.exe run data\catalog.tsv projects\%%M.ruat "%RUN%\%%M" || goto failed
)
echo Reports written to "%RUN%"
start "" "%RUN%\rlc\report.html"
exit /b 0
:failed
echo Test, build or simulation failed. See output above.
pause
exit /b 1
