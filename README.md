# WebCraft

WebCraft is a visual website authoring application built with Rust.

## Getting started

1. Open the [Releases page](https://github.com/pizzaparty9/WebCraft/releases)
   and download the ZIP for your computer, if one is available:
   - **Windows ARM64:** `WebCraft-<version>-aarch64-pc-windows-msvc.zip`
   - **Windows x64:** `WebCraft-<version>-x86_64-pc-windows-msvc.zip`
   - **Linux x64:** `WebCraft-<version>-x86_64-unknown-linux-gnu.zip`
2. Extract all files from the ZIP into a folder of your choice. These are
   portable builds; there is no installer.
3. On Windows, run `WebCraft.exe` from that folder. Keep `vcruntime140.dll`
   alongside it. On Linux, open a terminal in the extracted folder and run:

   ```sh
   chmod +x WebCraft
   ./WebCraft
   ```

Linux builds require a compatible x64 Linux system, a graphical environment,
and compatible system libraries; those libraries are not included in the ZIP.

WebCraft creates sample sites when it starts. Try a sample, or use the welcome
screen to open a site folder. Keep your own work outside the generated
Northlight sample folder: its HTML and CSS can be replaced when sample data is
updated or a sample file is missing. On Windows the samples and app settings
are stored under `%LOCALAPPDATA%\WebCraft`; if `LOCALAPPDATA` is unavailable,
the app uses the system temporary directory instead.

## Developer information

### Release builds

From PowerShell in the repository root, build for Windows with:

```powershell
.\scripts\build-arm64.ps1
.\scripts\build-x64.ps1
```

Install Rust with rustup, Visual Studio's C++ tools and Windows SDK, and the
requested Rust target (`rustup target add aarch64-pc-windows-msvc` or
`rustup target add x86_64-pc-windows-msvc`). The ARM64 build also requires
Visual Studio's C++ Clang tools for Windows. The script looks for Clang in
Visual Studio if it is not on PATH; it does not change the system PATH.
Builds use the lockfile and default to
`target\<target-triple>\release\WebCraft.exe`. After a successful build, each
script creates `dist\WebCraft-<version>-<target-triple>.zip`, replacing the
previous archive with that name. Each Windows archive contains the executable,
the matching Visual C++ redistributable runtime DLL from Visual Studio, and
instructions. Install the matching Visual C++ redistributable component in
Visual Studio if packaging cannot find it.

The Linux script cross-compiles on Windows for x64 Linux:

```powershell
rustup target add x86_64-unknown-linux-gnu
.\scripts\build-linux.ps1 -ToolchainBin 'C:\path\to\cross\bin' `
    -Sysroot 'C:\path\to\x64-linux-sysroot' `
    -PkgConfig 'C:\path\to\pkg-config.exe'
```

It requires Windows-hosted `x86_64-linux-gnu-gcc.exe` and
`x86_64-linux-gnu-ar.exe`, a Windows-hosted pkg-config, and a compatible x64
Linux sysroot with the C runtime, linker files, headers, and native development
libraries (including fontconfig) and their `.pc` files. The cross-compiler must
support `--sysroot`. These are not installed by rustup or by the script. The
script searches standard Debian-style pkg-config directories inside the
sysroot. The resulting `target\x86_64-unknown-linux-gnu\release\WebCraft` is
for Linux, not Windows. The ZIP contains the executable and launch instructions,
but not Linux system libraries; the destination's runtime libraries and glibc
must be compatible with the build sysroot. After extracting it on Linux, run
`chmod +x WebCraft` before `./WebCraft`. If `CARGO_TARGET_DIR` is set, Cargo
uses that build output directory instead; ZIPs still go to `dist`.

The ZIPs are portable folders, not installers. The Northlight sample HTML and
CSS, two small demo sites, and the logo are embedded in the executable; no
separate sample files are needed in the ZIP. On startup the application writes
the sample sites into its data directory. On Windows this is under
`%LOCALAPPDATA%\WebCraft`; when `LOCALAPPDATA` is absent, it falls back to
the system temporary directory. The optional Silverlake test workspace is not
included in this repository or the ZIP. Keep your own edits outside the
generated Northlight sample: its HTML and CSS are overwritten when the
application's internal sample version changes.

### Versioning

The application version is the `version` field in the root `Cargo.toml`,
currently `0.1.0`. Cargo uses semantic versioning (`major.minor.patch`); for
example, `0.1.1` could identify a bug-fix release. Update that field and run
`cargo check` to update the lockfile before a release; the release scripts use
`--locked` and will not update it themselves. The build scripts read the version from
Cargo metadata, so ZIP names follow the manifest. The engine is a separate
crate with its own version. The sample site's internal `SAMPLE_VERSION` tracks
sample-data updates and is independent of the application version. No
automatic version bump or release tagging is configured.

The scripts stop on errors and do not install tools or change the system PATH.
If PowerShell blocks scripts, invoke one for that process only with, for
example, `powershell -ExecutionPolicy Bypass -File .\scripts\build-arm64.ps1`.

### Testing

Rust tests live in the existing Cargo project rather than a separate test
project. Run the application unit tests and engine integration tests from the
repository root:

```powershell
cargo test
```

Run only the engine integration tests with `cargo test --test engine`. See
[TESTING.md](TESTING.md) for the test strategy and priorities.

On Windows ARM64, the `ring` dependency requires Clang in addition to the MSVC
C++ tools and Windows SDK. If Visual Studio installed Clang but it is not on
PATH, add its installation directory for the current PowerShell session before
running Cargo. For example, on a machine with Visual Studio 18 Community:

```powershell
$env:PATH = "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Tools\Llvm\ARM64\bin;$env:PATH"
clang --version
cargo test
```

Adjust the path for your Visual Studio installation. This temporary PATH
change must be repeated in each new terminal.
