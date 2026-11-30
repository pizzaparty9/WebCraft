param(
    [Parameter(Mandatory = $true)]
    [string]$ToolchainBin,
    [Parameter(Mandatory = $true)]
    [string]$Sysroot,
    [Parameter(Mandatory = $true)]
    [string]$PkgConfig
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'package-release.ps1')
$target = 'x86_64-unknown-linux-gnu'
$root = Split-Path -Parent $PSScriptRoot

if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -or
    -not (Get-Command rustup -ErrorAction SilentlyContinue)) {
    throw 'Cargo and rustup must be available on PATH. Install Rust with rustup and reopen the terminal.'
}
$targets = @(rustup target list --installed)
if ($LASTEXITCODE -ne 0) {
    throw 'Could not list installed Rust targets.'
}
if ($targets -notcontains $target) {
    throw "Rust target $target is not installed. Run: rustup target add $target"
}

$toolchain = (Resolve-Path -LiteralPath $ToolchainBin).ProviderPath
$sysrootPath = (Resolve-Path -LiteralPath $Sysroot).ProviderPath
$pkgConfigPath = (Resolve-Path -LiteralPath $PkgConfig).ProviderPath
$cc = Join-Path $toolchain 'x86_64-linux-gnu-gcc.exe'
$ar = Join-Path $toolchain 'x86_64-linux-gnu-ar.exe'
foreach ($file in @($cc, $ar, $pkgConfigPath)) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
        throw "Required cross-compilation tool not found: $file"
    }
}
if (-not (Test-Path -LiteralPath $sysrootPath -PathType Container)) {
    throw "Linux sysroot is not a directory: $sysrootPath"
}

$variables = @{
    'PATH' = "$toolchain;$env:PATH"
    'CC_x86_64_unknown_linux_gnu' = $cc
    'AR_x86_64_unknown_linux_gnu' = $ar
    'CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER' = $cc
    'PKG_CONFIG' = $pkgConfigPath
    'PKG_CONFIG_ALLOW_CROSS' = '1'
    'PKG_CONFIG_SYSROOT_DIR' = $sysrootPath
    'CC_SHELL_ESCAPED_FLAGS' = '1'
    'PKG_CONFIG_LIBDIR' = @(
        (Join-Path $sysrootPath 'usr\lib\x86_64-linux-gnu\pkgconfig')
        (Join-Path $sysrootPath 'usr\lib\pkgconfig')
        (Join-Path $sysrootPath 'usr\share\pkgconfig')
        (Join-Path $sysrootPath 'lib\x86_64-linux-gnu\pkgconfig')
    ) -join ';'
    'PKG_CONFIG_PATH' = ''
}
$saved = @{}
foreach ($name in $variables.Keys) {
    $saved[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}

try {
    foreach ($name in $variables.Keys) {
        [Environment]::SetEnvironmentVariable($name, $variables[$name], 'Process')
    }
    $saved['CFLAGS_x86_64_unknown_linux_gnu'] = [Environment]::GetEnvironmentVariable('CFLAGS_x86_64_unknown_linux_gnu', 'Process')
    $saved['CARGO_ENCODED_RUSTFLAGS'] = [Environment]::GetEnvironmentVariable('CARGO_ENCODED_RUSTFLAGS', 'Process')
    $env:CFLAGS_x86_64_unknown_linux_gnu = "$($saved['CFLAGS_x86_64_unknown_linux_gnu']) --sysroot=`"$sysrootPath`"".Trim()
    $rustFlags = @()
    if ($saved['CARGO_ENCODED_RUSTFLAGS']) {
        $rustFlags += $saved['CARGO_ENCODED_RUSTFLAGS'].Split([char]31)
    } elseif ($env:RUSTFLAGS) {
        $rustFlags += $env:RUSTFLAGS -split '\s+' | Where-Object { $_ }
    }
    $rustFlags += '-C', "link-arg=--sysroot=$sysrootPath"
    $env:CARGO_ENCODED_RUSTFLAGS = $rustFlags -join [char]31

    Push-Location $root
    try {
        & cargo build --locked --release --target $target
        if ($LASTEXITCODE -ne 0) {
            throw "Cargo build failed for $target (exit code $LASTEXITCODE)."
        }
    } finally {
        Pop-Location
    }
    New-WebCraftArchive -Target $target -Platform linux
} finally {
    foreach ($name in $saved.Keys) {
        [Environment]::SetEnvironmentVariable($name, $saved[$name], 'Process')
    }
}
