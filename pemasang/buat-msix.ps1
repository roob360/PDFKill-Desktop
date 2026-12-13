# Membangun paket MSIX untuk Microsoft Store. Tidak mengunggah apa pun.
#   .\buat-msix.ps1 [-SkipBuild]
# Syarat: Windows SDK (makeappx.exe) dan model OCR di pemasang\model\ppocr.
# Paket tidak ditandatangani di sini; Store menandatanganinya saat dikirim lewat Partner Center.
param(
  [string]$Model = "$PSScriptRoot\model\ppocr",
  [switch]$SkipBuild
)
$ErrorActionPreference = "Stop"
$akar = Resolve-Path "$PSScriptRoot\.."
$cargo = Get-Content "$akar\pdfkill\Cargo.toml" | Select-String '^version = "(.+)"' | Select-Object -First 1
$versi = $cargo.Matches[0].Groups[1].Value
if ($versi -notmatch '^\d+\.\d+\.\d+$') { throw "Versi Cargo.toml '$versi' bukan x.y.z" }
$versiMsix = "$versi.0"   # Store mewajibkan angka keempat 0

$makeappx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
  Sort-Object FullName -Descending | Select-Object -First 1
if (-not $makeappx) { throw "makeappx.exe tidak ditemukan; pasang Windows SDK" }
if (-not (Test-Path "$Model\det.onnx")) { throw "Model OCR tidak ada di $Model" }

if (-not $SkipBuild) {
  Push-Location "$akar\pdfkill"
  cargo build -j 4 --release
  if ($LASTEXITCODE) { throw "cargo build gagal" }
  Pop-Location
}

$keluar = "$PSScriptRoot\keluar"
$stage = "$keluar\msix-isi"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force "$stage\Assets", "$stage\model\ppocr" | Out-Null
Copy-Item "$akar\pdfkill\target\release\pdfkill.exe" $stage
Copy-Item "$Model\det.onnx", "$Model\rec.onnx", "$Model\keys.txt" "$stage\model\ppocr"

Add-Type -AssemblyName System.Drawing
function Skala($dari, $ke, $sisi) {
  $img = [System.Drawing.Image]::FromFile($dari)
  $bmp = New-Object System.Drawing.Bitmap $sisi, $sisi
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
  $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
  $g.DrawImage($img, 0, 0, $sisi, $sisi)
  $bmp.Save($ke, [System.Drawing.Imaging.ImageFormat]::Png)
  $g.Dispose(); $bmp.Dispose(); $img.Dispose()
}
$ikon = "$akar\desain\app-icon\256.png"
Skala $ikon "$stage\Assets\Square150x150Logo.png" 150
Skala $ikon "$stage\Assets\Square44x44Logo.png" 44
Skala $ikon "$stage\Assets\StoreLogo.png" 50
Copy-Item "$akar\desain\ikon-berkas\pdf-256.png" "$stage\Assets\pdf.png"
Copy-Item "$akar\desain\ikon-berkas\pkp-256.png" "$stage\Assets\pkp.png"

$manifest = (Get-Content "$PSScriptRoot\msix\AppxManifest.xml" -Raw -Encoding UTF8).Replace("{{VERSI}}", $versiMsix)
[IO.File]::WriteAllText("$stage\AppxManifest.xml", $manifest, (New-Object Text.UTF8Encoding $false))

$paket = "$keluar\PDFKill_${versiMsix}_x64.msix"
if (Test-Path $paket) { Remove-Item $paket }
& $makeappx.FullName pack /d $stage /p $paket /o
if ($LASTEXITCODE) { throw "makeappx gagal" }
Write-Host "Selesai: $paket"
