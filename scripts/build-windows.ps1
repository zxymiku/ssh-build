param([Parameter(Mandatory)][string]$RuntimeBin, [ValidateSet('Schannel','OpenSSL')][string]$TlsBackend = 'Schannel')

$ErrorActionPreference = 'Stop'
$RuntimeBin = (Resolve-Path -LiteralPath $RuntimeBin).Path
. (Join-Path $PSScriptRoot 'windows-runtime.ps1')
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    cargo build --release --locked -p ssh-build-windows
    if ($LASTEXITCODE) { throw 'Windows Release build failed.' }
    $metadata = cargo metadata --locked --no-deps --format-version 1
    if ($LASTEXITCODE) { throw 'Could not locate the Cargo build output.' }
    $release = Join-Path (($metadata | ConvertFrom-Json).target_directory) 'release'
    $folder = if ($TlsBackend -eq 'OpenSSL') { 'windows-preview-openssl' } else { 'windows-preview' }
    $suffix = if ($TlsBackend -eq 'OpenSSL') { '-openssl' } else { '' }
    $destination = Join-Path $root "target/$folder"
    $null = New-Item -ItemType Directory -Force -Path $destination
    $exe = 'ssh-build-windows.exe'
    Copy-Item -LiteralPath (Join-Path $release $exe) -Destination $destination -Force
    Copy-WindowsRuntime $RuntimeBin $destination $TlsBackend
    if ($TlsBackend -eq 'Schannel') {
        Copy-WindowsRuntime $RuntimeBin $release $TlsBackend
    }
    $notices = Join-Path $destination 'licenses'
    Copy-WindowsRuntimeNotices $RuntimeBin $notices $TlsBackend

    $payload = @($exe) + (Get-WindowsRuntimeFiles $TlsBackend)
    $items = @($payload | ForEach-Object { Join-Path $destination $_ })
    if (Test-Path -LiteralPath $notices -PathType Container) { $items += $notices }
    $archive = Join-Path $root "target/ssh-build-windows-x64$suffix.zip"
    $temporary = Join-Path $root "target/windows-package-$([Guid]::NewGuid().ToString('N')).zip"
    Compress-Archive -LiteralPath $items -DestinationPath $temporary
    Move-Item -LiteralPath $temporary -Destination $archive -Force
    Get-FileHash -LiteralPath $archive -Algorithm SHA256 | Format-List
} finally { Pop-Location }
