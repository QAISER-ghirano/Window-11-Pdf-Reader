param(
    [string]$OutputDir = (Join-Path $PSScriptRoot "..\src\PdfReader.App\Assets")
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

if (-not (Test-Path $OutputDir)) {
    New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
}

function New-RoundedRectPath {
    param([float]$X, [float]$Y, [float]$Width, [float]$Height, [float]$Radius)
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $Radius * 2
    if ($Radius -le 0.5) {
        $path.AddRectangle([System.Drawing.RectangleF]::new($X, $Y, $Width, $Height))
        return $path
    }
    $path.AddArc($X, $Y, $d, $d, 180, 90)
    $path.AddArc($X + $Width - $d, $Y, $d, $d, 270, 90)
    $path.AddArc($X + $Width - $d, $Y + $Height - $d, $d, $d, 0, 90)
    $path.AddArc($X, $Y + $Height - $d, $d, $d, 90, 90)
    $path.CloseFigure()
    return $path
}

function New-PageSilhouettePath {
    param([float]$S)
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $left = 42 * $S
    $top = 18 * $S
    $right = 216 * $S
    $bottom = 238 * $S
    $r = 18 * $S
    $fold = 56 * $S
    $d = $r * 2

    $path.AddArc($left, $top, $d, $d, 180, 90)
    $path.AddLine($left + $r, $top, $right - $fold, $top)
    $path.AddLine($right - $fold, $top, $right, $top + $fold)
    $path.AddLine($right, $top + $fold, $right, $bottom - $r)
    $path.AddArc($right - $d, $bottom - $d, $d, $d, 0, 90)
    $path.AddLine($right - $r, $bottom, $left + $r, $bottom)
    $path.AddArc($left, $bottom - $d, $d, $d, 90, 90)
    $path.AddLine($left, $bottom - $r, $left, $top + $r)
    $path.CloseFigure()
    return $path
}

function New-FoldCornerPath {
    param([float]$S)
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $fx = 160 * $S
    $fy = 18 * $S
    $rx = 216 * $S
    $by = 74 * $S
    $r = 14 * $S
    $d = $r * 2

    $path.AddLine($fx, $fy, $rx, $by)
    $path.AddLine($rx, $by, $fx + $r, $by)
    $path.AddArc($fx, $by - $d, $d, $d, 90, 90)
    $path.AddLine($fx, $by - $r, $fx, $fy)
    $path.CloseFigure()
    return $path
}

function Render-PdfReaderIconHighRes {
    param([int]$CanvasSize, [bool]$CompactForTiny = $false)

    $bmp = New-Object System.Drawing.Bitmap($CanvasSize, $CanvasSize, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    try {
        $g.Clear([System.Drawing.Color]::Transparent)
        $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
        $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
        $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit

        $s = $CanvasSize / 256.0

        # Soft Fluent drop shadow
        $g.TranslateTransform([float](0 * $s), [float](5 * $s))
        $shadowPath = New-PageSilhouettePath -S $s
        $shadowBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(38, 15, 23, 42))
        $g.FillPath($shadowBrush, $shadowPath)
        $shadowBrush.Dispose()
        $shadowPath.Dispose()
        $g.TranslateTransform([float](0 * $s), [float](-5 * $s))

        # Page body with cool Fluent neutral gradient
        $pagePath = New-PageSilhouettePath -S $s
        $pageRect = [System.Drawing.RectangleF]::new([float](42 * $s), [float](18 * $s), [float](174 * $s), [float](220 * $s))
        $pageBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
            $pageRect,
            [System.Drawing.Color]::FromArgb(255, 255, 255, 255),
            [System.Drawing.Color]::FromArgb(255, 237, 241, 247),
            [System.Drawing.Drawing2D.LinearGradientMode]::Vertical)
        $g.FillPath($pageBrush, $pagePath)

        $swFactor = if ($CompactForTiny) { 5.0 } else { 2.5 }
        $strokeWidth = [float][Math]::Max(2.0, $swFactor * $s)
        $pagePen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 203, 211, 223), $strokeWidth)
        $g.DrawPath($pagePen, $pagePath)
        $pageBrush.Dispose()
        $pagePath.Dispose()

        # Subtle cast shadow beneath dog-ear fold
        $g.TranslateTransform([float](0 * $s), [float](5 * $s))
        $foldShadowPath = New-FoldCornerPath -S $s
        $foldShadowBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(24, 15, 23, 42))
        $g.FillPath($foldShadowBrush, $foldShadowPath)
        $foldShadowBrush.Dispose()
        $foldShadowPath.Dispose()
        $g.TranslateTransform([float](0 * $s), [float](-5 * $s))

        # Folded corner
        $foldPath = New-FoldCornerPath -S $s
        $foldRect = [System.Drawing.RectangleF]::new([float](160 * $s), [float](18 * $s), [float](56 * $s), [float](56 * $s))
        $foldBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
            $foldRect,
            [System.Drawing.Color]::FromArgb(255, 247, 249, 252),
            [System.Drawing.Color]::FromArgb(255, 212, 220, 232),
            [System.Drawing.Drawing2D.LinearGradientMode]::ForwardDiagonal)
        $g.FillPath($foldBrush, $foldPath)
        $g.DrawPath($pagePen, $foldPath)
        $foldBrush.Dispose()
        $foldPath.Dispose()
        $pagePen.Dispose()

        # Clean document content bars
        if (-not $CompactForTiny) {
            $lineBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 214, 220, 229))
            $lines = @(
                @(64, 54, 74, 8),
                @(64, 74, 74, 8),
                @(64, 94, 130, 8),
                @(64, 196, 108, 8),
                @(64, 214, 82, 8)
            )
            foreach ($ln in $lines) {
                $lp = New-RoundedRectPath -X ($ln[0] * $s) -Y ($ln[1] * $s) -Width ($ln[2] * $s) -Height ($ln[3] * $s) -Radius (4 * $s)
                $g.FillPath($lineBrush, $lp)
                $lp.Dispose()
            }
            $lineBrush.Dispose()
        }

        # Crimson-red horizontal PDF badge with subtle elevation shadow
        if ($CompactForTiny) {
            $bx = 18 * $s; $by = 110 * $s; $bw = 190 * $s; $bh = 72 * $s
        } else {
            $bx = 22 * $s; $by = 118 * $s; $bw = 178 * $s; $bh = 60 * $s
        }
        $br = 12 * $s

        $badgeShadowPath = New-RoundedRectPath -X $bx -Y ($by + 3.5 * $s) -Width $bw -Height $bh -Radius $br
        $badgeShadowBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(56, 127, 29, 29))
        $g.FillPath($badgeShadowBrush, $badgeShadowPath)
        $badgeShadowBrush.Dispose()
        $badgeShadowPath.Dispose()

        $badgePath = New-RoundedRectPath -X $bx -Y $by -Width $bw -Height $bh -Radius $br
        $badgeRect = [System.Drawing.RectangleF]::new([float]$bx, [float]$by, [float]$bw, [float]$bh)
        $badgeBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
            $badgeRect,
            [System.Drawing.Color]::FromArgb(255, 229, 57, 53),
            [System.Drawing.Color]::FromArgb(255, 183, 28, 28),
            [System.Drawing.Drawing2D.LinearGradientMode]::Vertical)
        $g.FillPath($badgeBrush, $badgePath)

        $badgeEdgePen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(115, 248, 113, 113), [float][Math]::Max(1.0, 1.5 * $s))
        $g.DrawPath($badgeEdgePen, $badgePath)
        $badgeEdgePen.Dispose()
        $badgeBrush.Dispose()
        $badgePath.Dispose()

        # Crisp centered white "PDF" label rendered via GraphicsPath for subpixel symmetry
        $fsVal = if ($CompactForTiny) { 46.0 } else { 38.0 }
        $fontSize = [float]($fsVal * $s)
        $fontFamily = New-Object System.Drawing.FontFamily("Segoe UI")
        $sf = New-Object System.Drawing.StringFormat
        $sf.Alignment = [System.Drawing.StringAlignment]::Center
        $sf.LineAlignment = [System.Drawing.StringAlignment]::Center
        $textRect = [System.Drawing.RectangleF]::new([float]$bx, [float]($by + 1.0 * $s), [float]$bw, [float]$bh)
        $textPath = New-Object System.Drawing.Drawing2D.GraphicsPath
        $textPath.AddString("PDF", $fontFamily, [int][System.Drawing.FontStyle]::Bold, $fontSize, $textRect, $sf)
        $textBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::White)
        $g.FillPath($textBrush, $textPath)
        $textBrush.Dispose()
        $textPath.Dispose()
        $sf.Dispose()
        $fontFamily.Dispose()
    }
    finally {
        $g.Dispose()
    }

    return $bmp
}

function Render-PdfReaderIconBitmap {
    param([int]$Width, [int]$Height)

    $iconSize = [Math]::Min($Width, $Height)
    $supersample = [Math]::Max(256, $iconSize * 4)
    $compact = ($iconSize -le 24)
    $hiRes = Render-PdfReaderIconHighRes -CanvasSize $supersample -CompactForTiny $compact

    $bmp = New-Object System.Drawing.Bitmap($Width, $Height, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    try {
        $g.Clear([System.Drawing.Color]::Transparent)
        $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
        $g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality

        $offsetX = ($Width - $iconSize) / 2.0
        $offsetY = ($Height - $iconSize) / 2.0
        $destRect = [System.Drawing.RectangleF]::new([float]$offsetX, [float]$offsetY, [float]$iconSize, [float]$iconSize)
        $g.DrawImage($hiRes, $destRect)
    }
    finally {
        $g.Dispose()
        $hiRes.Dispose()
    }

    return $bmp
}

function Convert-BitmapToDibBytes {
    param([System.Drawing.Bitmap]$Bitmap)
    $w = $Bitmap.Width
    $h = $Bitmap.Height

    $rect = [System.Drawing.Rectangle]::new(0, 0, $w, $h)
    $bits = $Bitmap.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    try {
        $stride = $w * 4
        $xorSize = $stride * $h
        $maskRowBytes = [int]([Math]::Ceiling($w / 32.0) * 4)
        $andSize = $maskRowBytes * $h

        $ms = New-Object System.IO.MemoryStream
        $bw = New-Object System.IO.BinaryWriter($ms)

        # BITMAPINFOHEADER (40 bytes)
        $bw.Write([uint32]40)                 # biSize
        $bw.Write([int32]$w)                  # biWidth
        $bw.Write([int32]($h * 2))            # biHeight (XOR + AND)
        $bw.Write([uint16]1)                  # biPlanes
        $bw.Write([uint16]32)                 # biBitCount
        $bw.Write([uint32]0)                  # biCompression (BI_RGB)
        $bw.Write([uint32]($xorSize + $andSize)) # biSizeImage
        $bw.Write([int32]0)                   # biXPelsPerMeter
        $bw.Write([int32]0)                   # biYPelsPerMeter
        $bw.Write([uint32]0)                  # biClrUsed
        $bw.Write([uint32]0)                  # biClrImportant

        # Bottom-up BGRA scanlines
        $rowBuf = New-Object byte[] $stride
        for ($y = $h - 1; $y -ge 0; $y--) {
            $rowPtr = [IntPtr]($bits.Scan0.ToInt64() + ($y * $bits.Stride))
            [System.Runtime.InteropServices.Marshal]::Copy($rowPtr, $rowBuf, 0, $stride)
            $bw.Write($rowBuf)
        }

        # Zero AND mask (alpha channel handles transparency)
        $andBuf = New-Object byte[] $andSize
        $bw.Write($andBuf)
        $bw.Flush()
        return ,$ms.ToArray()
    }
    finally {
        $Bitmap.UnlockBits($bits)
    }
}

function Save-Png {
    param([string]$FileName, [int]$Width, [int]$Height)
    $bmp = Render-PdfReaderIconBitmap -Width $Width -Height $Height
    try {
        $fullPath = Join-Path $OutputDir $FileName
        $bmp.Save($fullPath, [System.Drawing.Imaging.ImageFormat]::Png)
    }
    finally {
        $bmp.Dispose()
    }
}

function Save-MultiSizeIco {
    param([string]$FileName, [int[]]$Sizes)
    $fullPath = Join-Path $OutputDir $FileName
    $entries = @()
    foreach ($sz in $Sizes) {
        $bmp = Render-PdfReaderIconBitmap -Width $sz -Height $sz
        try {
            if ($sz -ge 256) {
                $ms = New-Object System.IO.MemoryStream
                $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
                $entries += @{ Size = $sz; Bytes = $ms.ToArray() }
                $ms.Dispose()
            }
            else {
                $dib = Convert-BitmapToDibBytes -Bitmap $bmp
                $entries += @{ Size = $sz; Bytes = $dib }
            }
        }
        finally {
            $bmp.Dispose()
        }
    }

    $fs = [System.IO.File]::Create($fullPath)
    $bw = New-Object System.IO.BinaryWriter($fs)
    try {
        $bw.Write([uint16]0)
        $bw.Write([uint16]1)
        $bw.Write([uint16]$entries.Count)

        $offset = 6 + (16 * $entries.Count)
        foreach ($entry in $entries) {
            $dim = if ($entry.Size -ge 256) { [byte]0 } else { [byte]$entry.Size }
            $bw.Write($dim)
            $bw.Write($dim)
            $bw.Write([byte]0)
            $bw.Write([byte]0)
            $bw.Write([uint16]1)
            $bw.Write([uint16]32)
            $bw.Write([uint32]$entry.Bytes.Length)
            $bw.Write([uint32]$offset)
            $offset += $entry.Bytes.Length
        }

        foreach ($entry in $entries) {
            [byte[]]$payload = $entry.Bytes
            $bw.Write($payload, 0, $payload.Length)
        }
        $bw.Flush()
    }
    finally {
        $bw.Dispose()
        $fs.Dispose()
    }
}

# Native 32-bit multi-resolution ICO (16px to 256px)
Save-MultiSizeIco -FileName "AppIcon.ico" -Sizes @(16, 24, 32, 48, 64, 128, 256)

# File association icon
Save-Png -FileName "PdfFileIcon.png" -Width 256 -Height 256

# StoreLogo scales
Save-Png -FileName "StoreLogo.png" -Width 50 -Height 50
Save-Png -FileName "StoreLogo.scale-100.png" -Width 50 -Height 50
Save-Png -FileName "StoreLogo.scale-125.png" -Width 63 -Height 63
Save-Png -FileName "StoreLogo.scale-150.png" -Width 75 -Height 75
Save-Png -FileName "StoreLogo.scale-200.png" -Width 100 -Height 100
Save-Png -FileName "StoreLogo.scale-400.png" -Width 200 -Height 200

# Square44x44Logo scales & target sizes (16 to 256)
Save-Png -FileName "Square44x44Logo.png" -Width 44 -Height 44
Save-Png -FileName "Square44x44Logo.scale-100.png" -Width 44 -Height 44
Save-Png -FileName "Square44x44Logo.scale-125.png" -Width 55 -Height 55
Save-Png -FileName "Square44x44Logo.scale-150.png" -Width 66 -Height 66
Save-Png -FileName "Square44x44Logo.scale-200.png" -Width 88 -Height 88
Save-Png -FileName "Square44x44Logo.scale-400.png" -Width 176 -Height 176
foreach ($t in @(16, 20, 24, 32, 40, 48, 64, 96, 256)) {
    Save-Png -FileName "Square44x44Logo.targetsize-$t.png" -Width $t -Height $t
    Save-Png -FileName "Square44x44Logo.targetsize-${t}_altform-unplated.png" -Width $t -Height $t
}

# Square150x150Logo scales
Save-Png -FileName "Square150x150Logo.png" -Width 150 -Height 150
Save-Png -FileName "Square150x150Logo.scale-100.png" -Width 150 -Height 150
Save-Png -FileName "Square150x150Logo.scale-125.png" -Width 188 -Height 188
Save-Png -FileName "Square150x150Logo.scale-150.png" -Width 225 -Height 225
Save-Png -FileName "Square150x150Logo.scale-200.png" -Width 300 -Height 300
Save-Png -FileName "Square150x150Logo.scale-400.png" -Width 600 -Height 600

# Wide310x150Logo scales
Save-Png -FileName "Wide310x150Logo.png" -Width 310 -Height 150
Save-Png -FileName "Wide310x150Logo.scale-100.png" -Width 310 -Height 150
Save-Png -FileName "Wide310x150Logo.scale-125.png" -Width 388 -Height 188
Save-Png -FileName "Wide310x150Logo.scale-150.png" -Width 465 -Height 225
Save-Png -FileName "Wide310x150Logo.scale-200.png" -Width 620 -Height 300

# SplashScreen scales
Save-Png -FileName "SplashScreen.png" -Width 620 -Height 300
Save-Png -FileName "SplashScreen.scale-100.png" -Width 620 -Height 300
Save-Png -FileName "SplashScreen.scale-200.png" -Width 1240 -Height 600

Write-Host "Generated upgraded 4x-supersampled PDF Reader icon assets in $OutputDir"
