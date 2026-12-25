$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Set-Location $RootDir

Write-Host "==> Running tests..."
cargo test

Write-Host "==> Building release executable for Windows..."
cargo build --release

New-Item -ItemType Directory -Force -Path dist | Out-Null
Copy-Item "target\release\jlu-smart-course.exe" "dist\JLUSmartCourse.exe" -Force
Compress-Archive -Path "dist\JLUSmartCourse.exe" -DestinationPath "dist\JLUSmartCourse-windows-x64.zip" -Force
Remove-Item "dist\JLUSmartCourse.exe" -Force
Write-Host "==> Done: $RootDir\dist\JLUSmartCourse-windows-x64.zip"
