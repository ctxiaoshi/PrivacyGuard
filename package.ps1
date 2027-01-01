$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    # Remap source paths in Rust panic locations before distributing the binary.
    $originalFlags = $env:CARGO_ENCODED_RUSTFLAGS
    $flags = @('-C', 'target-feature=+crt-static',
        "--remap-path-prefix=$env:USERPROFILE=/home/build",
        "--remap-path-prefix=$PSScriptRoot=/src")
    if ($originalFlags) { $flags = @($originalFlags) + $flags }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    cargo build --locked --release --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw 'Rust build failed' }
    New-Item -ItemType Directory -Path dist -Force | Out-Null
    Copy-Item -LiteralPath 'target\x86_64-pc-windows-msvc\release\privacy-guard.exe' -Destination 'dist\PrivacyGuard-Setup.exe'
    Copy-Item -LiteralPath 'LICENSE' -Destination 'dist\LICENSE'
    Get-FileHash -LiteralPath 'dist\PrivacyGuard-Setup.exe' -Algorithm SHA256
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $originalFlags
    Pop-Location
}
