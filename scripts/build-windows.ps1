param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('arm64', 'x64')]
    [string]$Architecture
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'package-release.ps1')
$root = Split-Path -Parent $PSScriptRoot
$target = if ($Architecture -eq 'arm64') {
    'aarch64-pc-windows-msvc'
} else {
    'x86_64-pc-windows-msvc'
}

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

$originalPath = $env:PATH
try {
    if ($Architecture -eq 'arm64' -and -not (Get-Command clang -ErrorAction SilentlyContinue)) {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
        if (Test-Path -LiteralPath $vswhere) {
            $installations = @(& $vswhere -all -products '*' -property installationPath)
            if ($LASTEXITCODE -ne 0) {
                throw 'Could not locate Visual Studio installations with vswhere.'
            }
            foreach ($installation in $installations) {
                foreach ($hostArch in @('ARM64', 'x64', '')) {
                    $llvm = Join-Path $installation 'VC\Tools\Llvm'
                    if ($hostArch) {
                        $llvm = Join-Path $llvm $hostArch
                    }
                    $bin = Join-Path $llvm 'bin'
                    if (Test-Path -LiteralPath (Join-Path $bin 'clang.exe')) {
                        $env:PATH = "$bin;$env:PATH"
                        break
                    }
                }
                if (Get-Command clang -ErrorAction SilentlyContinue) {
                    break
                }
            }
        }
        if (-not (Get-Command clang -ErrorAction SilentlyContinue)) {
            throw 'Clang is required for Windows ARM64. Install C++ Clang tools for Windows in Visual Studio Installer or add clang.exe to PATH for this terminal.'
        }
    }

    Push-Location $root
    try {
        & cargo build --locked --release --target $target
        if ($LASTEXITCODE -ne 0) {
            throw "Cargo build failed for $target (exit code $LASTEXITCODE)."
        }
    } finally {
        Pop-Location
    }

    New-WebCraftArchive -Target $target -Platform $Architecture
} finally {
    $env:PATH = $originalPath
}
