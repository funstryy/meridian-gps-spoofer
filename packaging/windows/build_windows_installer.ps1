$ErrorActionPreference = "Stop"
$Root = Resolve-Path "$PSScriptRoot\..\.."
$PublishDir = "$Root\dist\windows\publish"

Write-Host "==> [1/3] Building Rust native DLL (meridian_ffi.dll)..."
Push-Location $Root
cargo build --release -p meridian-ffi
Pop-Location

Write-Host "==> [2/3] Publishing native Windows .exe (MeridianGPSSpoofer.exe)..."
if (Test-Path $PublishDir) { Remove-Item -Recurse -Force $PublishDir }
dotnet publish "$Root\windows\MeridianWin\MeridianGPSSpoofer.csproj" `
  -c Release `
  -r win-x64 `
  --self-contained true `
  -p:PublishSingleFile=false `
  -o $PublishDir

Copy-Item "$Root\target\release\meridian_ffi.dll" "$PublishDir\meridian_ffi.dll" -Force

Write-Host "==> [3/3] Building Windows Installer with Inno Setup..."
$iscc = Get-Command iscc -ErrorAction SilentlyContinue
if (-not $iscc) {
  $defaultPath = "C:\Program Files (x86)\Inno Setup 6\ISCC.exe"
  if (Test-Path $defaultPath) { $iscc = $defaultPath }
}
if (-not $iscc) {
  throw "Inno Setup (ISCC.exe) not found. Install Inno Setup 6 or run via GitHub Actions."
}
& $iscc "$Root\packaging\windows\meridian_setup.iss"

Write-Host "Success! Windows installer created in $Root\dist\windows\"
