Add-Type -AssemblyName System.Drawing

$root = Split-Path -Parent $MyInvocation.MyCommand.Path

function New-FluxMark([System.Drawing.Graphics]$g, [float]$x, [float]$y, [float]$size, [System.Drawing.Color]$color) {
  $pen = New-Object System.Drawing.Pen($color, [float]([Math]::Max(1.2, $size * 0.075)))
  $pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
  $pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
  $s = $size / 24.0

  # Top-left and bottom-right corner brackets.
  $path1 = New-Object System.Drawing.Drawing2D.GraphicsPath
  $path1.AddLine([float]($x + 9.2 * $s), [float]($y + 3.4 * $s), [float]($x + 4.4 * $s), [float]($y + 3.4 * $s))
  $path1.AddLine([float]($x + 4.4 * $s), [float]($y + 3.4 * $s), [float]($x + 3.4 * $s), [float]($y + 4.4 * $s))
  $path1.AddLine([float]($x + 3.4 * $s), [float]($y + 4.4 * $s), [float]($x + 3.4 * $s), [float]($y + 9.2 * $s))
  $g.DrawPath($pen, $path1)

  $path2 = New-Object System.Drawing.Drawing2D.GraphicsPath
  $path2.AddLine([float]($x + 14.8 * $s), [float]($y + 20.6 * $s), [float]($x + 19.6 * $s), [float]($y + 20.6 * $s))
  $path2.AddLine([float]($x + 19.6 * $s), [float]($y + 20.6 * $s), [float]($x + 20.6 * $s), [float]($y + 19.6 * $s))
  $path2.AddLine([float]($x + 20.6 * $s), [float]($y + 19.6 * $s), [float]($x + 20.6 * $s), [float]($y + 14.8 * $s))
  $g.DrawPath($pen, $path2)

  # Diagonal beam plus the two quieter trailing strokes.
  $g.DrawLine($pen, [float]($x + 4.2 * $s), [float]($y + 16.4 * $s), [float]($x + 19.8 * $s), [float]($y + 7.6 * $s))

  $faint = [System.Drawing.Color]::FromArgb(255, 118, 118, 118)
  $penFaint = New-Object System.Drawing.Pen($faint, [float]([Math]::Max(1.2, $size * 0.075)))
  $penFaint.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
  $penFaint.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
  $g.DrawLine($penFaint, [float]($x + 4.2 * $s), [float]($y + 7.6 * $s), [float]($x + 8.6 * $s), [float]($y + 10.1 * $s))
  $g.DrawLine($penFaint, [float]($x + 15.4 * $s), [float]($y + 13.9 * $s), [float]($x + 19.8 * $s), [float]($y + 16.4 * $s))

  $path1.Dispose()
  $path2.Dispose()
  $pen.Dispose()
  $penFaint.Dispose()
}

function New-Canvas([int]$width, [int]$height, [string]$color) {
  $bmp = New-Object System.Drawing.Bitmap($width, $height, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
  $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::ClearTypeGridFit
  $g.Clear([System.Drawing.ColorTranslator]::FromHtml($color))
  return @($bmp, $g)
}

# Header: 150 x 57
$header = New-Canvas 150 57 "#0A0A0A"
$hb = $header[0]
$hg = $header[1]
New-FluxMark $hg 11 16 25 ([System.Drawing.Color]::FromArgb(255, 244, 244, 244))
$font = New-Object System.Drawing.Font("Segoe UI Semibold", 12, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$brush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 240, 240, 240))
$hg.DrawString("Flux Code", $font, $brush, 44, 18)
$font.Dispose(); $brush.Dispose(); $hg.Dispose()
$hb.Save((Join-Path $root "header.bmp"), [System.Drawing.Imaging.ImageFormat]::Bmp)
$hb.Dispose()

# Sidebar: 164 x 314
$side = New-Canvas 164 314 "#050505"
$sb = $side[0]
$sg = $side[1]
New-FluxMark $sg 20 36 42 ([System.Drawing.Color]::FromArgb(255, 244, 244, 244))

$font = New-Object System.Drawing.Font("Segoe UI Semibold", 16, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$brush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 240, 240, 240))
$sg.DrawString("Flux Code", $font, $brush, 20, 92)
$font.Dispose(); $brush.Dispose()

$font = New-Object System.Drawing.Font("Segoe UI", 10, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$brush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 138, 138, 138))
$sg.DrawString("A coding agent for your own folders.", $font, $brush, 20, 116)
$font.Dispose(); $brush.Dispose()

$line = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 32, 32, 32), 1)
$sg.DrawLine($line, 20, 154, 144, 154)
$line.Dispose()

$font = New-Object System.Drawing.Font("Segoe UI", 9, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$brush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 116, 116, 116))
$sg.DrawString("Bring your own provider", $font, $brush, 20, 172)
$sg.DrawString("Checkpoints and diffs", $font, $brush, 20, 194)
$sg.DrawString("Local tools and terminal", $font, $brush, 20, 216)
$sg.DrawString("Nothing leaves your machine", $font, $brush, 20, 238)
$sg.DrawString("until you ask it to.", $font, $brush, 20, 254)
$font.Dispose(); $brush.Dispose()

$sg.Dispose()
$sb.Save((Join-Path $root "sidebar.bmp"), [System.Drawing.Imaging.ImageFormat]::Bmp)
$sb.Dispose()

Write-Host "Wrote header.bmp and sidebar.bmp"
