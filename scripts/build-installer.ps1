# Builds the release exe and the installer: dist\YTMusic-Setup-<version>.exe
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
try {
    # Rust keeps source paths in the exe (for panic messages): C:\Users\<name>\.cargo\...
    # and this folder. Rewrite them to neutral ones so the installer carries no user name.
    # These flags replace .cargo\config.toml's, so the static C runtime is repeated here.
    # (CARGO_ENCODED_RUSTFLAGS: 0x1F-separated, so paths with spaces survive.)
    $flags = @(
        '-C', 'target-feature=+crt-static',
        "--remap-path-prefix=$env:USERPROFILE=/home",
        "--remap-path-prefix=$root=/ytm_webview"
    )
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1F

    # cargo reports progress on stderr, which PowerShell 5.1 turns into errors under 'Stop'
    $ErrorActionPreference = 'Continue'
    cargo build --release 2>&1 | ForEach-Object { "$_" }
    $ErrorActionPreference = 'Stop'
    Remove-Item Env:CARGO_ENCODED_RUSTFLAGS
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }

    # refuse to package an exe that still names this user or these folders
    $text = [System.IO.File]::ReadAllBytes((Join-Path $root 'target\release\ytm_webview.exe'))
    $ascii = [System.Text.Encoding]::ASCII.GetString($text)
    $utf16 = [System.Text.Encoding]::Unicode.GetString($text)
    foreach ($leak in @($env:USERNAME, $env:USERPROFILE, $root)) {
        if ($ascii.IndexOf($leak, [StringComparison]::OrdinalIgnoreCase) -ge 0 -or
            $utf16.IndexOf($leak, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            throw "the exe still contains '$leak'; not packaging it"
        }
    }
    $version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    # Microsoft's WebView2 bootstrapper isn't kept in git: fetch it, and package it only
    # with a valid Microsoft signature
    $boot = Join-Path $root 'installer\MicrosoftEdgeWebview2Setup.exe'
    if (-not (Test-Path $boot)) {
        Invoke-WebRequest 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $boot -UseBasicParsing
    }
    $sig = Get-AuthenticodeSignature $boot
    if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') {
        throw "WebView2 bootstrapper signature not valid ($($sig.Status), $($sig.SignerCertificate.Subject))"
    }

    $iscc = 'C:\Program Files (x86)\Inno Setup 6\ISCC.exe'
    if (-not (Test-Path $iscc)) { throw "Inno Setup 6 not found at $iscc" }
    & $iscc /Q "/DAppVersion=$version" installer\ytm_webview.iss
    if ($LASTEXITCODE -ne 0) { throw "ISCC failed ($LASTEXITCODE)" }
    $out = Join-Path $root "dist\YTMusic-Setup-$version.exe"
    Get-Item $out | Select-Object FullName, @{ n = 'KB'; e = { [math]::Round($_.Length / 1KB) } }
    "SHA256 " + (Get-FileHash $out -Algorithm SHA256).Hash
}
finally { Pop-Location }
