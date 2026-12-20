# Generates the NSIS header and sidebar bitmaps from the approved Flux Code
# logo. The icon assets in src-tauri/icons are generated from the same
# approved SVG with:  npm.cmd run tauri -- icon src-tauri/icons/app-icon.svg --output src-tauri/icons
Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$iconPath = Join-Path (Split-Path -Parent $root) "icons\icon.png"
if (-not (Test-Path $iconPath)) {
  throw "Missing Flux Code icon at $iconPath. Generate icons from src-tauri/icons/app-icon.svg first."
}
$logo = [System.Drawing.Image]::FromFile($iconPath)

function New-Canvas([int]$width, [int]$height, [string]$color) {
  $bmp = New-Object System.Drawing.Bitmap($width, $height, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
  $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
  $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
  $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
  $g.Clear([System.Drawing.ColorTranslator]::FromHtml($color))
  return @($bmp, $g)
}

function Draw-Logo([System.Drawing.Graphics]$g, [float]$x, [float]$y, [float]$size) {
  $dest = New-Object System.Drawing.RectangleF($x, $y, $size, $size)
  $g.DrawImage($logo, $dest)
}

function New-Font([string]$family, [float]$size, [System.Drawing.FontStyle]$style) {
  return New-Object System.Drawing.Font($family, $size, $style, [System.Drawing.GraphicsUnit]::Pixel)
}

function Draw-Centered([System.Drawing.Graphics]$g, [string]$text, [System.Drawing.Font]$font, [System.Drawing.Brush]$brush, [float]$width, [float]$y) {
  $format = New-Object System.Drawing.StringFormat
  $format.Alignment = [System.Drawing.StringAlignment]::Center
  $rect = New-Object System.Drawing.RectangleF(0, $y, $width, 40)
  $g.DrawString($text, $font, $brush, $rect, $format)
  $format.Dispose()
}

# Header image: 150 x 57 (top-right of installer pages).
$header = New-Canvas 150 57 "#0A0A0A"
$hb = $header[0]
$hg = $header[1]
Draw-Logo $hg 12 10 38
$font = New-Font "Segoe UI Semibold" 15 ([System.Drawing.FontStyle]::Regular)
$brush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 244, 244, 244))
$hg.DrawString("Flux Code", $font, $brush, 54, 19)
$font.Dispose()
$brush.Dispose()
$hg.Dispose()
$hb.Save((Join-Path $root "header.bmp"), [System.Drawing.Imaging.ImageFormat]::Bmp)
$hb.Dispose()

# Sidebar image: 164 x 314 (welcome and finish pages).
$side = New-Canvas 164 314 "#050505"
$sb = $side[0]
$sg = $side[1]
Draw-Logo $sg 42 34 80

$titleFont = New-Font "Segoe UI Semibold" 21 ([System.Drawing.FontStyle]::Regular)
$titleBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 244, 244, 244))
Draw-Centered $sg "Flux Code" $titleFont $titleBrush 164 127
$titleFont.Dispose()
$titleBrush.Dispose()

$tagFont = New-Font "Segoe UI" 10.5 ([System.Drawing.FontStyle]::Regular)
$tagBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 154, 154, 154))
Draw-Centered $sg "A coding agent for" $tagFont $tagBrush 164 157
Draw-Centered $sg "your own folders." $tagFont $tagBrush 164 173
$tagFont.Dispose()
$tagBrush.Dispose()

$line = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 35, 35, 35), 1)
$sg.DrawLine($line, 24, 200, 140, 200)
$line.Dispose()

$featureFont = New-Font "Segoe UI" 9.5 ([System.Drawing.FontStyle]::Regular)
$featureBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 138, 138, 138))
$features = @(
  "Bring your own provider",
  "Checkpoints and diffs",
  "Local tools and terminal",
  "Nothing leaves your machine",
  "until you ask it to."
)
$y = 214
foreach ($text in $features) {
  Draw-Centered $sg $text $featureFont $featureBrush 164 $y
  $y += 16
}
$featureFont.Dispose()
$featureBrush.Dispose()

$sg.Dispose()
$sb.Save((Join-Path $root "sidebar.bmp"), [System.Drawing.Imaging.ImageFormat]::Bmp)
$sb.Dispose()
$logo.Dispose()

Write-Host "Wrote header.bmp and sidebar.bmp from the approved Flux Code logo"
