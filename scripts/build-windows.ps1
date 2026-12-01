param([Parameter(Mandatory)][string]$RuntimeBin, [ValidateSet('Schannel','OpenSSL')][string]$TlsBackend = 'Schannel')

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'windows-runtime.ps1')
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    cargo build --release --locked -p ssh-build-windows
    if ($LASTEXITCODE) { throw 'Windows Release build failed.' }
    $folder = if ($TlsBackend -eq 'OpenSSL') { 'windows-preview-openssl' } else { 'windows-preview' }
    $destination = Join-Path $root "target/$folder"
    $null = New-Item -ItemType Directory -Force -Path $destination
    Copy-Item -LiteralPath (Join-Path $root 'target/release/ssh-build-windows.exe') -Destination $destination
    Copy-WindowsRuntime $RuntimeBin $destination $TlsBackend
    Get-ChildItem -LiteralPath $destination -File | Get-FileHash -Algorithm SHA256 | Format-Table -AutoSize
} finally { Pop-Location }
