# Encode the unmodified PNG sheets for delivery, keeping the masters alongside.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
$jpeg = [Drawing.Imaging.ImageCodecInfo]::GetImageEncoders() | Where-Object MimeType -eq 'image/jpeg'
$options = [Drawing.Imaging.EncoderParameters]::new(1)
$options.Param[0] = [Drawing.Imaging.EncoderParameter]::new([Drawing.Imaging.Encoder]::Quality, [long]91)
try {
    foreach ($name in 'masonry','towers','lobby') {
        $source = [Drawing.Image]::FromFile((Join-Path $PSScriptRoot "$name.png"))
        try {
            $source.Save((Join-Path $PSScriptRoot "$name.jpg"), $jpeg, $options)
        } finally { $source.Dispose() }
    }
} finally { $options.Dispose() }
