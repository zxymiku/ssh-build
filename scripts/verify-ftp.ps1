param([Parameter(Mandatory)][string]$RuntimeBin, [ValidateSet('Schannel','OpenSSL')][string]$TlsBackend = 'Schannel')

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'windows-runtime.ps1')
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    cargo build --locked -p ssh-build-core --example verify_ftp
    if ($LASTEXITCODE) { throw 'FTP verification build failed.' }
    $examples = Join-Path $root 'target/debug/examples'
    Copy-WindowsRuntime $RuntimeBin $examples $TlsBackend
    $output = Join-Path $root 'target/verification'
    $null = New-Item -ItemType Directory -Path $output -Force
    $out = Join-Path $output 'ftp-fixture.stdout'
    $err = Join-Path $output 'ftp-fixture.stderr'
    $env:SSH_BUILD_FTP_PORTS = Join-Path $output "ftp-ports-$PID.json"
    $fixture = Start-Process -FilePath (Get-Command python.exe).Source -ArgumentList 'tests/ftp_fixture.py' -WorkingDirectory $root `
        -WindowStyle Hidden -RedirectStandardOutput $out -RedirectStandardError $err -PassThru
    try {
        for ($attempt = 0; $attempt -lt 50; $attempt++) {
            if ((Test-Path -LiteralPath $env:SSH_BUILD_FTP_PORTS) -or $fixture.HasExited) { break }
            Start-Sleep -Milliseconds 100
        }
        if (!(Test-Path -LiteralPath $env:SSH_BUILD_FTP_PORTS)) { throw "The FTP fixture did not start. See $err" }
        & (Join-Path $examples 'verify_ftp.exe') $env:SSH_BUILD_FTP_PORTS
        if ($LASTEXITCODE) { Get-Content -LiteralPath $err; throw 'FTP verification failed.' }
    } finally {
        if (!$fixture.HasExited) { Stop-Process -Id $fixture.Id }
        if (Test-Path -LiteralPath $env:SSH_BUILD_FTP_PORTS) { Remove-Item -LiteralPath $env:SSH_BUILD_FTP_PORTS }
        Remove-Item Env:SSH_BUILD_FTP_PORTS
    }
} finally { Pop-Location }
