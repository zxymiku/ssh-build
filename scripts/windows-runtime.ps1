function Copy-WindowsRuntime([string]$RuntimeBin, [string]$Destination, [string]$TlsBackend = 'Schannel') {
    $components = @('libssh2-1.dll', 'zlib1.dll', 'libbrotlidec.dll', 'libbrotlicommon.dll',
        'libidn2-0.dll', 'libpsl-5.dll', 'libzstd.dll', 'libunistring-5.dll', 'libiconv-2.dll', 'libintl-8.dll')
    if ($TlsBackend -eq 'OpenSSL') {
        $components += @('libcrypto-3-x64.dll', 'libssl-3-x64.dll', 'libnghttp2-14.dll')
    }
    foreach ($component in $components) {
        Copy-Item -LiteralPath (Join-Path $RuntimeBin $component) -Destination $Destination
    }
    $curl = if ($TlsBackend -eq 'OpenSSL') { 'libcurl-openssl-4.dll' } else { 'libcurl-4.dll' }
    Copy-Item -LiteralPath (Join-Path $RuntimeBin $curl) -Destination (Join-Path $Destination 'libcurl-4.dll')
}
