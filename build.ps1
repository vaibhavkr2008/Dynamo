param([switch]$Test)

$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot

$priorPath = $env:PATH
$priorLib = $env:LIB
$priorFlags = $env:RUSTFLAGS
$priorLinker = $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER

try {
    if (!(Get-Command cargo -ErrorAction SilentlyContinue)) {
        $rustBin = Join-Path $env:USERPROFILE '.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin'
        if (!(Test-Path (Join-Path $rustBin 'cargo.exe'))) {
            throw 'Install the stable Rust MSVC toolchain before building Dynamo.'
        }
        $env:PATH = "$rustBin;$env:PATH"
    }

    # Support the local minimal MSVC library setup as well as ordinary VS Build Tools installations.
    $cachedCrt = Join-Path $env:LOCALAPPDATA 'IslandBuildTools\crt\Contents\VC\Tools\MSVC'
    if (Test-Path $cachedCrt) {
        $crt = Get-ChildItem -LiteralPath $cachedCrt -Directory | Sort-Object Name -Descending | Select-Object -First 1
        $sdkRoot = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\Lib'
        $sdk = Get-ChildItem -LiteralPath $sdkRoot -Directory | Where-Object { Test-Path (Join-Path $_.FullName 'um\x64\kernel32.lib') } | Sort-Object Name -Descending | Select-Object -First 1
        $sysroot = (& rustc --print sysroot).Trim()
        $lld = Join-Path $sysroot 'lib\rustlib\x86_64-pc-windows-msvc\bin\rust-lld.exe'
        if ($crt -and $sdk -and (Test-Path $lld)) {
            $crtLib = Join-Path $crt.FullName 'lib\x64'
            $umLib = Join-Path $sdk.FullName 'um\x64'
            $ucrtLib = Join-Path $sdk.FullName 'ucrt\x64'
            $env:LIB = "$crtLib;$umLib;$ucrtLib;$priorLib"
            $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = $lld
        }
    }

    $env:RUSTFLAGS = "$priorFlags -C target-feature=+crt-static".Trim()
    if ($Test) {
        & cargo test --release --locked
        if ($LASTEXITCODE -ne 0) { throw 'Tests failed.' }
    }
    & cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'Release build failed.' }
    Copy-Item -LiteralPath 'target\release\dynamo.exe' -Destination 'Dynamo.exe' -Force
    # Same program; the setup name is what makes it install.
    Copy-Item -LiteralPath 'target\release\dynamo.exe' -Destination 'dynamo_setup.exe' -Force
    Get-Item -LiteralPath 'Dynamo.exe', 'dynamo_setup.exe' | Select-Object FullName, Length
} finally {
    $env:PATH = $priorPath
    $env:LIB = $priorLib
    $env:RUSTFLAGS = $priorFlags
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = $priorLinker
    Pop-Location
}
