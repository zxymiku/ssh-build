function Get-WindowsRuntimeFiles([string]$TlsBackend = 'Schannel') {
    $components = @('libssh2-1.dll', 'zlib1.dll', 'libbrotlidec.dll', 'libbrotlicommon.dll',
        'libidn2-0.dll', 'libpsl-5.dll', 'libzstd.dll', 'libunistring-5.dll', 'libiconv-2.dll', 'libintl-8.dll')
    if ($TlsBackend -eq 'OpenSSL') {
        $components += @('libcrypto-3-x64.dll', 'libssl-3-x64.dll', 'libnghttp2-14.dll')
    }
    $components + 'libcurl-4.dll'
}

function Copy-WindowsRuntime([string]$RuntimeBin, [string]$Destination, [string]$TlsBackend = 'Schannel') {
    foreach ($component in (Get-WindowsRuntimeFiles $TlsBackend)) {
        $sourceName = if ($component -eq 'libcurl-4.dll' -and $TlsBackend -eq 'OpenSSL') {
            'libcurl-openssl-4.dll'
        } else { $component }
        Copy-Item -LiteralPath (Join-Path $RuntimeBin $sourceName) -Destination (Join-Path $Destination $component) -Force
    }
}

function Copy-WindowsRuntimeNotices([string]$RuntimeBin, [string]$Destination, [string]$TlsBackend) {
    $sourceRoot = Join-Path (Split-Path $RuntimeBin -Parent) 'share/licenses'
    if (-not (Test-Path -LiteralPath $sourceRoot -PathType Container)) { return }
    $packages = @('libssh2', 'curl', 'zlib', 'brotli', 'libidn2', 'libpsl',
        'zstd', 'libunistring', 'libiconv', 'gettext-runtime')
    if ($TlsBackend -eq 'OpenSSL') { $packages += @('openssl', 'nghttp2') }
    foreach ($name in $packages) {
        $source = Join-Path $sourceRoot $name
        if (Test-Path -LiteralPath $source -PathType Container) {
            $null = New-Item -ItemType Directory -Path $Destination -Force
            Copy-Item -LiteralPath $source -Destination $Destination -Recurse -Force
        }
    }
}
