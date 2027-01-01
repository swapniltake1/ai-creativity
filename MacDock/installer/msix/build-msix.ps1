<#
.SYNOPSIS
  Packages MacDock.exe into a Microsoft Store-ready MSIX package (no paid code-signing certificate required —
  Microsoft Store automatically signs MSIX packages for free during certification).

.PARAMETER IdentityName
  Exact Package/Identity/Name from Partner Center -> Product management -> Product identity.

.PARAMETER PublisherCN
  Exact Package/Identity/Publisher (CN=...) from Partner Center -> Product management -> Product identity.

.PARAMETER Version
  Four-part MSIX version (default: 4.0.0.0).
#>
param(
  [Parameter(Mandatory = $true)][string]$IdentityName,
  [Parameter(Mandatory = $true)][string]$PublisherCN,
  [string]$Version = "4.0.0.0"
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$exeSrc = Join-Path $root "target\release\MacDock.exe"
if (-not (Test-Path $exeSrc)) {
  throw "Release binary not found at $exeSrc. Run 'cargo build --release --bin MacDock' first."
}

# Locate makeappx.exe from Windows SDK
$makeAppx = (Get-Command makeappx.exe -ErrorAction SilentlyContinue).Source
if (-not $makeAppx) {
  $makeAppx = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Recurse -Filter "makeappx.exe" -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match "\\x64\\" } |
    Sort-Object FullName -Descending |
    Select-Object -First 1 -ExpandProperty FullName
}
if (-not $makeAppx) {
  throw "makeappx.exe not found. Install the Windows SDK first: winget install Microsoft.WindowsSDK.10.0.22621"
}

$stage = Join-Path $root "dist\msix-stage"
$assets = Join-Path $stage "Assets"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force -Path $assets | Out-Null

Copy-Item $exeSrc (Join-Path $stage "MacDock.exe") -Force

# Generate exact MSIX logo PNG sizes from lossless 256x256 MacDock icon
$logoSrc = Join-Path $root "docs\store-assets\macdock-logo-256x256.png"
function Save-Tile($src, $dst, $w, $h) {
  $im = [System.Drawing.Image]::FromFile($src)
  $bmp = New-Object System.Drawing.Bitmap $w, $h, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
  $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  $g.Clear([System.Drawing.Color]::Transparent)
  $side = [Math]::Min($w, $h)
  $ox = [int](($w - $side) / 2)
  $oy = [int](($h - $side) / 2)
  $g.DrawImage($im, $ox, $oy, $side, $side)
  $bmp.Save($dst, [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose(); $im.Dispose()
}

Save-Tile $logoSrc (Join-Path $assets "StoreLogo.png") 50 50
Save-Tile $logoSrc (Join-Path $assets "Square44x44Logo.png") 44 44
Save-Tile $logoSrc (Join-Path $assets "Square150x150Logo.png") 150 150
Save-Tile $logoSrc (Join-Path $assets "Wide310x150Logo.png") 310 150

# Render AppxManifest.xml
$tpl = [System.IO.File]::ReadAllText((Join-Path $PSScriptRoot "AppxManifest.template.xml"), [System.Text.Encoding]::UTF8)
$manifest = $tpl.Replace("__IDENTITY_NAME__", $IdentityName).Replace("__PUBLISHER_CN__", $PublisherCN).Replace('Version="4.0.0.0"', "Version=""$Version""")
[System.IO.File]::WriteAllText((Join-Path $stage "AppxManifest.xml"), $manifest, (New-Object System.Text.UTF8Encoding($false)))

$outMsix = Join-Path $root "dist\MacDock-$Version-x64.msix"
& $makeAppx pack /d $stage /p $outMsix /o
if ($LASTEXITCODE -ne 0) { throw "makeappx failed with exit code $LASTEXITCODE" }

Write-Host "`nCreated Store-ready MSIX: $outMsix" -ForegroundColor Green
Get-FileHash $outMsix -Algorithm SHA256 | Format-List Path, Hash
