param([Parameter(Mandatory)][string]$LibSsh2Directory)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    cargo test --locked --workspace
    if ($LASTEXITCODE) { throw 'Rust tests failed.' }
    cargo build --locked -p ssh-build-core --example verify_ssh
    if ($LASTEXITCODE) { throw 'SSH verification build failed.' }
    $examples = Join-Path $root 'target/debug/examples'
    foreach ($component in @('libssh2-1.dll', 'zlib1.dll')) {
        Copy-Item -LiteralPath (Join-Path $LibSsh2Directory $component) -Destination $examples
    }
    $output = Join-Path $root 'target/verification'
    $null = New-Item -ItemType Directory -Path $output -Force
    $out = Join-Path $output 'ssh-fixture.stdout'
    $errorLog = Join-Path $output 'ssh-fixture.stderr'
    $env:SSH_BUILD_FIXTURE_COUNT = Join-Path $output 'auth-attempts.txt'
    $env:SSH_BUILD_FIXTURE_PORT = Join-Path $output "ssh-port-$PID.txt"
    $fixture = Start-Process -FilePath (Get-Command python.exe).Source -ArgumentList 'tests/ssh_fixture.py' -WorkingDirectory $root `
        -WindowStyle Hidden -RedirectStandardOutput $out -RedirectStandardError $errorLog -PassThru
    try {
        $port = ''
        for ($attempt = 0; $attempt -lt 50; $attempt++) {
            if (Test-Path -LiteralPath $env:SSH_BUILD_FIXTURE_PORT) {
                $port = [System.IO.File]::ReadAllText($env:SSH_BUILD_FIXTURE_PORT).Trim()
            }
            if ($port -match '^\d+$' -or $fixture.HasExited) { break }
            Start-Sleep -Milliseconds 100
        }
        if ($port -notmatch '^\d+$') { throw "The SSH fixture did not start. See $errorLog" }
        & (Join-Path $examples 'verify_ssh.exe') $port $env:SSH_BUILD_FIXTURE_COUNT
        if ($LASTEXITCODE) { Get-Content -LiteralPath $errorLog; throw 'SSH verification failed.' }
    } finally {
        if (!$fixture.HasExited) { Stop-Process -Id $fixture.Id }
        Remove-Item Env:SSH_BUILD_FIXTURE_COUNT
        if (Test-Path -LiteralPath $env:SSH_BUILD_FIXTURE_PORT) { Remove-Item -LiteralPath $env:SSH_BUILD_FIXTURE_PORT }
        Remove-Item Env:SSH_BUILD_FIXTURE_PORT
    }
} finally { Pop-Location }
