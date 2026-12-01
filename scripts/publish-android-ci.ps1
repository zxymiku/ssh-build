[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$previousHost = $env:GH_HOST
$env:GH_HOST = 'github.com'

function Invoke-ProjectGit([string[]]$GitArguments) {
    & git @GitArguments
    if ($LASTEXITCODE -ne 0) { throw "git $($GitArguments[0]) failed (exit $LASTEXITCODE)." }
}

Push-Location -LiteralPath $root
try {
    $identityJson = & gh api --hostname github.com user
    if ($LASTEXITCODE -ne 0) { throw 'GitHub CLI could not access the signed-in account.' }
    $identity = $identityJson | ConvertFrom-Json
    $owner = [string]$identity.login
    if ($owner -notmatch '^[0-9A-Za-z][0-9A-Za-z-]{0,38}$' -or $identity.id -le 0) {
        throw 'GitHub CLI did not return a valid account.'
    }
    $repo = "$owner/ssh-build"
    $url = "https://github.com/$repo"

    if (!(Test-Path -LiteralPath '.git')) {
        if (& git rev-parse --show-toplevel 2>$null) { throw 'The project is inside another Git repository.' }
        Invoke-ProjectGit @('init', '--initial-branch=main')
    }
    if ((Invoke-ProjectGit @('branch', '--show-current')).Trim() -ne 'main') {
        throw 'Run this script from the main branch.'
    }

    $remotes = @(Invoke-ProjectGit @('remote'))
    if ('origin' -in $remotes) {
        $origin = (Invoke-ProjectGit @('remote', 'get-url', 'origin')).Trim()
        if ($origin -notin @($url, "$url.git")) { throw "Origin points outside $repo." }
    }

    $files = @('.github', '.gitattributes', '.gitignore', 'Cargo.toml', 'Cargo.lock', 'DESIGN.md',
        'README.md', 'android', 'core', 'docs', 'scripts', 'tests', 'windows')
    Invoke-ProjectGit (@('add', '--') + $files)
    $pending = @(Invoke-ProjectGit @('diff', '--cached', '--name-only'))
    if ($pending.Count -gt 0) {
        $authorEmail = "$($identity.id)+$owner@users.noreply.github.com"
        Invoke-ProjectGit @('-c', "user.name=$owner", '-c', "user.email=$authorEmail", 'commit', '-m', 'Add Android build verification')
    }
    $commit = (Invoke-ProjectGit @('rev-parse', 'HEAD')).Trim()

    if ('origin' -notin $remotes) {
        & gh repo create $repo --private --description 'Native Linux remote-management client for Windows and Android'
        if ($LASTEXITCODE -ne 0) { throw "Could not create private repository $repo." }
        Invoke-ProjectGit @('remote', 'add', 'origin', "$url.git")
    }

    $privacy = & gh repo view $repo --json isPrivate --jq '.isPrivate'
    if ($LASTEXITCODE -ne 0 -or $privacy -ne 'true') { throw "Could not verify that $repo is private." }
    Invoke-ProjectGit @('-c', 'credential.helper=', '-c', 'credential.helper=!gh auth git-credential', 'push', '-u', 'origin', 'main')

    $run = $null
    for ($attempt = 0; $attempt -lt 40 -and !$run; $attempt++) {
        $runsJson = & gh run list --repo $repo --workflow android.yml --commit $commit --limit 1 --json databaseId,url 2>$null
        if ($LASTEXITCODE -eq 0) { $run = $runsJson | ConvertFrom-Json | Select-Object -First 1 }
        if (!$run) { Start-Sleep -Seconds 3 }
    }
    if (!$run) { throw "Pushed $commit. The Android run has not appeared at $url/actions." }

    Write-Output $run.url
    & gh run watch $run.databaseId --repo $repo --exit-status --interval 10
    if ($LASTEXITCODE -ne 0) { throw "Android build failed. See $($run.url)." }
} finally {
    Pop-Location
    $env:GH_HOST = $previousHost
}
