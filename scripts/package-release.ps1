function New-WebCraftArchive {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Target,
        [Parameter(Mandatory = $true)]
        [ValidateSet('arm64', 'x64', 'linux')]
        [string]$Platform
    )

    $root = Split-Path -Parent $PSScriptRoot
    Push-Location $root
    try {
        $metadataJson = & cargo metadata --locked --no-deps --format-version 1
        if ($LASTEXITCODE -ne 0) {
            throw 'Could not read Cargo metadata for release packaging.'
        }
        $metadata = $metadataJson | ConvertFrom-Json
    } finally {
        Pop-Location
    }

    $manifestPath = Join-Path $root 'Cargo.toml'
    $package = @($metadata.packages | Where-Object { $_.manifest_path -eq $manifestPath })
    if ($package.Count -ne 1 -or $package[0].version -notmatch '^[0-9A-Za-z.+-]+$') {
        throw 'Could not determine a safe version for the root Cargo package.'
    }
    $version = $package[0].version
    $binaryName = if ($Platform -eq 'linux') { 'WebCraft' } else { 'WebCraft.exe' }
    $binary = Join-Path $metadata.target_directory "$Target\release\$binaryName"
    if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) {
        throw "Built executable not found: $binary"
    }

    $runtime = $null
    if ($Platform -ne 'linux') {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
        if (-not (Test-Path -LiteralPath $vswhere -PathType Leaf)) {
            throw 'Visual Studio Installer (vswhere.exe) is required to locate the redistributable runtime DLL.'
        }
        $installations = @(& $vswhere -all -products '*' -property installationPath)
        if ($LASTEXITCODE -ne 0) {
            throw 'Could not locate Visual Studio redistributable runtime files.'
        }
        $candidates = foreach ($installation in $installations) {
            $redistRoot = Join-Path $installation 'VC\Redist\MSVC'
            if (Test-Path -LiteralPath $redistRoot -PathType Container) {
                foreach ($redist in Get-ChildItem -LiteralPath $redistRoot -Directory) {
                    $redistVersion = $null
                    if ([version]::TryParse($redist.Name, [ref]$redistVersion)) {
                        $archRoot = Join-Path $redist.FullName $Platform
                        if (Test-Path -LiteralPath $archRoot -PathType Container) {
                            foreach ($crt in Get-ChildItem -LiteralPath $archRoot -Directory -Filter 'Microsoft.VC*.CRT') {
                                $dll = Join-Path $crt.FullName 'vcruntime140.dll'
                                if (Test-Path -LiteralPath $dll -PathType Leaf) {
                                    [pscustomobject]@{ Version = $redistVersion; Path = $dll }
                                }
                            }
                        }
                    }
                }
            }
        }
        $selected = $candidates | Sort-Object Version -Descending | Select-Object -First 1
        if (-not $selected) {
            throw "Could not find the $Platform Visual C++ redistributable vcruntime140.dll in Visual Studio. Install the matching C++ redistributable component."
        }
        $runtime = $selected.Path
    }

    $instructions = if ($Platform -eq 'linux') {
        @"
WebCraft $version - Linux x64

Extract the archive into a directory of your choice. In a terminal, run:
  chmod +x WebCraft
  ./WebCraft

The destination needs a compatible x64 Linux system, glibc, graphical
environment, and the system libraries used by the build. They are not bundled.
The program creates its built-in sample sites when it starts.
"@
    } else {
        @"
WebCraft $version - Windows $Platform

Extract all files into a directory of your choice, then run WebCraft.exe.
Keep vcruntime140.dll next to the executable. No installer is required.
The program creates its built-in sample sites when it starts.
"@
    }

    $dist = Join-Path $root 'dist'
    [void](New-Item -ItemType Directory -Path $dist -Force)
    $destination = Join-Path $dist "WebCraft-$version-$Target.zip"
    $temporary = Join-Path $dist ('.webcraft-' + [guid]::NewGuid().ToString('N') + '.tmp')
    Add-Type -AssemblyName System.IO.Compression
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    try {
        $archive = [System.IO.Compression.ZipFile]::Open($temporary, [System.IO.Compression.ZipArchiveMode]::Create)
        try {
            [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $binary, $binaryName)
            if ($runtime) {
                [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $runtime, 'vcruntime140.dll')
            }
            $entry = $archive.CreateEntry('README.txt')
            $writer = New-Object System.IO.StreamWriter($entry.Open(), (New-Object System.Text.UTF8Encoding($false)))
            try {
                $writer.Write($instructions)
            } finally {
                $writer.Dispose()
            }
        } finally {
            $archive.Dispose()
        }
        Move-Item -LiteralPath $temporary -Destination $destination -Force
    } finally {
        if (Test-Path -LiteralPath $temporary) {
            Remove-Item -LiteralPath $temporary -Force
        }
    }
    Write-Host "Release archive: $destination"
}
