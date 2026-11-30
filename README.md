# WebCraft
a DW alternative in rust

## Release builds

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
`target\<target-triple>\release\WebCraft.exe`.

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
for Linux, not Windows; its runtime libraries and glibc must be compatible
with the destination Linux system. If `CARGO_TARGET_DIR` is set, Cargo uses
that output directory instead.

The scripts stop on errors and do not install tools or change the system PATH.
If PowerShell blocks scripts, invoke one for that process only with, for
example, `powershell -ExecutionPolicy Bypass -File .\scripts\build-arm64.ps1`.

## Testing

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
