param([Parameter(Mandatory)][string]$RuntimeBin)

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
. (Join-Path $PSScriptRoot 'windows-runtime.ps1')

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class SshBuildUi {
    private delegate bool WindowEnumerator(IntPtr window, IntPtr extra);
    [DllImport("user32.dll")] private static extern bool EnumWindows(WindowEnumerator callback, IntPtr unused);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder text, int max);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr window, int id);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr w, string text);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr SendMessage(IntPtr window, uint message, IntPtr w, StringBuilder text);

    public static IntPtr Find(uint pid, string title) {
        IntPtr result = IntPtr.Zero;
        EnumWindows(delegate(IntPtr window, IntPtr ignored) {
            uint actual;
            if (GetWindowThreadProcessId(window, out actual) == 0 || actual != pid) return true;
            StringBuilder text = new StringBuilder(512);
            GetWindowText(window, text, text.Capacity);
            if (text.ToString() != title) return true;
            result = window;
            return false;
        }, IntPtr.Zero);
        return result;
    }

    public static void Set(IntPtr window, int id, string text) {
        IntPtr item = GetDlgItem(window, id);
        if (item == IntPtr.Zero) throw new InvalidOperationException("Missing editable control " + id);
        SendMessage(item, 12, IntPtr.Zero, text);
    }

    public static string Text(IntPtr window, int id) {
        IntPtr item = GetDlgItem(window, id);
        if (item == IntPtr.Zero) throw new InvalidOperationException("Missing output control " + id);
        StringBuilder text = new StringBuilder(8192);
        SendMessage(item, 13, new IntPtr(text.Capacity), text);
        return text.ToString();
    }

    public static void Command(IntPtr window, int id) {
        if (!PostMessage(window, 0x111, new IntPtr(id), GetDlgItem(window, id)))
            throw new InvalidOperationException("Could not submit window command " + id);
    }
}
'@

function Wait-Verify([string]$Failure, [scriptblock]$Ready) {
    for ($attempt = 0; $attempt -lt 200; $attempt++) {
        $value = & $Ready
        if ($value) { return $value }
        Start-Sleep -Milliseconds 50
    }
    throw $Failure
}

Push-Location $root
try {
    $archive = Join-Path $root 'target/ssh-build-windows-x64.zip'
    if (!(Test-Path -LiteralPath $archive -PathType Leaf)) {
        & (Join-Path $PSScriptRoot 'build-windows.ps1') -RuntimeBin $RuntimeBin
    }
    $testPath = Join-Path $root "target/verification/ui-$PID"
    $null = New-Item -ItemType Directory -Force -Path $testPath
    $directory = Join-Path $testPath 'extracted package'
    Expand-Archive -LiteralPath $archive -DestinationPath $directory
    $env:SSH_BUILD_FIXTURE_COUNT = Join-Path $testPath 'auth-count.txt'
    $env:SSH_BUILD_FIXTURE_PORT = Join-Path $testPath 'ssh-port.txt'
    $env:SSH_BUILD_DATA_DIR = $testPath
    $fixture = Start-Process -FilePath (Get-Command python.exe).Source -ArgumentList 'tests/ssh_fixture.py' -WorkingDirectory $root `
        -WindowStyle Hidden -RedirectStandardOutput (Join-Path $testPath 'stdout.txt') -RedirectStandardError (Join-Path $testPath 'stderr.txt') -PassThru
    $app = $null
    try {
        $port = Wait-Verify 'Loopback SSH fixture failed to start.' {
            if (Test-Path -LiteralPath $env:SSH_BUILD_FIXTURE_PORT) {
                $line = [IO.File]::ReadAllText($env:SSH_BUILD_FIXTURE_PORT).Trim()
                if ($line -match '^\d+$') { $line }
            }
        }
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $app = Start-Process -FilePath (Join-Path $directory 'ssh-build-windows.exe') -WorkingDirectory $testPath -PassThru -WindowStyle Hidden
        $window = Wait-Verify 'Win32 application window did not start.' {
            $hwnd = [SshBuildUi]::Find($app.Id, 'SSH Build')
            if ($hwnd -ne [IntPtr]::Zero -and [SshBuildUi]::GetDlgItem($hwnd, 101) -ne [IntPtr]::Zero) { $hwnd }
        }
        $timer.Stop()
        $elapsed = $timer.ElapsedMilliseconds
        [SshBuildUi]::Set($window, 101, '127.0.0.1')
        [SshBuildUi]::Set($window, 102, $port)
        [SshBuildUi]::Set($window, 103, 'fixture')
        [SshBuildUi]::Set($window, 104, 'local-fixture-only')
        [SshBuildUi]::Command($window, 107)
        $config = Join-Path $testPath 'settings.json'
        $null = Wait-Verify 'Profile save did not finish.' { Test-Path -LiteralPath $config }
        [SshBuildUi]::Command($window, 106)
        $confirm = Wait-Verify 'First-contact host key dialog did not appear.' {
            $dialog = [SshBuildUi]::Find($app.Id, '核对 SSH 主机指纹')
            if ($dialog -ne [IntPtr]::Zero) { $dialog }
        }
        [SshBuildUi]::Command($confirm, 6)
        $null = Wait-Verify 'SSH output did not reach the Win32 terminal.' {
            [SshBuildUi]::Text($window, 110).Contains('fixture shell')
        }
        [SshBuildUi]::Set($window, 111, '中文终端验证')
        [SshBuildUi]::Command($window, 112)
        $null = Wait-Verify 'Remote echo did not reach the Win32 terminal.' {
            [SshBuildUi]::Text($window, 110).Contains('echo: 中文终端验证')
        }
        [SshBuildUi]::Command($window, 113)
        $saved = [IO.File]::ReadAllText($config)
        if (!$saved.Contains('SHA256:') -or $saved.Contains('local-fixture-only')) { throw 'Unexpected credential or trust record in saved configuration.' }
        $null = [SshBuildUi]::PostMessage($window, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
        if (!$app.WaitForExit(3000)) { throw 'Win32 application did not exit.' }
        "Win32 profile save, trust dialog, SSH output and UTF-8 input passed. Window/control detection: $elapsed ms."
    } finally {
        if ($app -and !$app.HasExited) { Stop-Process -Id $app.Id }
        if (!$fixture.HasExited) { Stop-Process -Id $fixture.Id }
        Remove-Item Env:SSH_BUILD_FIXTURE_COUNT,Env:SSH_BUILD_FIXTURE_PORT,Env:SSH_BUILD_DATA_DIR
    }
} finally { Pop-Location }
