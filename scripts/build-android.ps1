param(
    [Parameter(Mandatory)][string]$AndroidSdk,
    [Parameter(Mandatory)][string]$Jdk,
    [Parameter(Mandatory)][string]$Gradle,
    [Parameter(Mandatory)][string]$NativeRuntimes,
    [Parameter(Mandatory)][string]$CaBundle,
    [ValidateSet('Debug','Release')][string]$Configuration = 'Debug'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$toolchain = Join-Path $AndroidSdk 'ndk/28.0.13004108/toolchains/llvm/prebuilt/windows-x86_64/bin'
$platform = Join-Path $AndroidSdk 'platforms/android-35/android.jar'
$gradlePath = (Resolve-Path -LiteralPath $Gradle).Path
$javaPath = (Resolve-Path -LiteralPath $Jdk).Path
foreach ($tool in @($platform, (Join-Path $toolchain 'llvm-readelf.exe'), (Join-Path $javaPath 'bin/java.exe'), $CaBundle)) {
    if (!(Test-Path -LiteralPath $tool -PathType Leaf)) { throw "Missing Android build prerequisite: $tool" }
}
$targets = @(
    @{ Abi = 'arm64-v8a'; Rust = 'aarch64-linux-android'; Clang = 'aarch64-linux-android29-clang.cmd' },
    @{ Abi = 'x86_64'; Rust = 'x86_64-linux-android'; Clang = 'x86_64-linux-android29-clang.cmd' }
)
$installed = rustup target list --installed
foreach ($target in $targets) {
    if ($target.Rust -notin $installed) { throw "Rust target missing: $($target.Rust)" }
    $target.Runtime = Join-Path $NativeRuntimes $target.Abi
    foreach ($library in @('libssh2.so', 'libcurl.so')) {
        if (!(Test-Path -LiteralPath (Join-Path $target.Runtime $library) -PathType Leaf)) {
            throw "Missing $($target.Abi) runtime $library"
        }
    }
}
Push-Location $root
try {
    foreach ($target in $targets) {
        $variable = 'CARGO_TARGET_' + $target.Rust.Replace('-', '_').ToUpperInvariant() + '_LINKER'
        $previousLinker = [Environment]::GetEnvironmentVariable($variable)
        [Environment]::SetEnvironmentVariable($variable, (Join-Path $toolchain $target.Clang))
        try {
            cargo rustc --release --locked -p ssh-build-android --target $target.Rust -- '-C' 'link-arg=-Wl,-z,max-page-size=16384'
            if ($LASTEXITCODE) { throw "Rust Android build failed for $($target.Rust)" }
        } finally { [Environment]::SetEnvironmentVariable($variable, $previousLinker) }
        $destination = Join-Path $root "android/build/native/$($target.Abi)"
        $null = New-Item -ItemType Directory -Force -Path $destination
        Copy-Item -LiteralPath (Join-Path $root "target/$($target.Rust)/release/libssh_build_android.so") -Destination $destination
        Get-ChildItem -LiteralPath $target.Runtime -File -Filter '*.so' | Copy-Item -Destination $destination
        foreach ($library in (Get-ChildItem -LiteralPath $destination -File -Filter '*.so')) {
            $headers = & (Join-Path $toolchain 'llvm-readelf.exe') -W -l $library.FullName
            $loads = $headers | Select-String '^\s*LOAD\s'
            if ($LASTEXITCODE -or !$loads) { throw "Invalid ELF library $($library.Name)" }
            foreach ($segment in $loads) {
                if ($segment.Line -notmatch '0x([0-9a-f]+)\s*$' -or [Convert]::ToUInt64($Matches[1], 16) -lt 16384) {
                    throw "Library is not 16 KB aligned: $($target.Abi)/$($library.Name)"
                }
            }
        }
    }
    $assets = Join-Path $root 'android/build/assets'
    $null = New-Item -ItemType Directory -Force -Path $assets
    Copy-Item -LiteralPath $CaBundle -Destination (Join-Path $assets 'ca-bundle.pem')
    $priorSdk = $env:ANDROID_HOME
    $priorJdk = $env:JAVA_HOME
    try {
        $env:ANDROID_HOME = (Resolve-Path -LiteralPath $AndroidSdk).Path
        $env:JAVA_HOME = $javaPath
        & $gradlePath '-p' (Join-Path $root 'android') ":app:assemble$Configuration"
        if ($LASTEXITCODE) { throw 'Android APK build failed.' }
    } finally {
        $env:ANDROID_HOME = $priorSdk
        $env:JAVA_HOME = $priorJdk
    }
} finally { Pop-Location }
