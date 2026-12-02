param([Parameter(Mandatory)][string]$RuntimeBin, [switch]$VerifyCommandStorage)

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
    [DllImport("user32.dll", EntryPoint = "PostMessageW", ExactSpelling = true)] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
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

    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);

    public static void TerminalInput(IntPtr window, string text) {
        IntPtr terminal = GetDlgItem(window, 110);
        if (terminal == IntPtr.Zero) throw new InvalidOperationException("Missing native terminal");
        foreach (char unit in text)
            if (!PostMessage(terminal, 0x102, new IntPtr(unit), IntPtr.Zero))
                throw new InvalidOperationException("Could not type into terminal");
    }

    public static void TerminalKey(IntPtr window, int key) {
        if (!PostMessage(GetDlgItem(window, 110), 0x100, new IntPtr(key), IntPtr.Zero))
            throw new InvalidOperationException("Could not send terminal navigation key");
    }

    public static void Command(IntPtr window, int id, int notification = 0) {
        if (!PostMessage(window, 0x111, new IntPtr(id | (notification << 16)), GetDlgItem(window, id)))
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
    $env:SSH_BUILD_GUI_TERMINAL = '1'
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
        if ([SshBuildUi]::GetDlgItem($window, 111) -ne [IntPtr]::Zero -or [SshBuildUi]::GetDlgItem($window, 112) -ne [IntPtr]::Zero) {
            throw 'The terminal still has a separate command composer.'
        }
        [SshBuildUi]::TerminalInput($window, 'pw')
        [SshBuildUi]::Command($window, 124)
        $null = Wait-Verify 'The Tab toolbar button did not request completion.' {
            [SshBuildUi]::Text($window, 110).Contains('completion request reached the shell')
        }
        [SshBuildUi]::TerminalInput($window, 'wh')
        [SshBuildUi]::TerminalKey($window, 0x09)
        $null = Wait-Verify 'The terminal Tab key did not request completion.' {
            ([regex]::Matches([SshBuildUi]::Text($window, 110), 'completion request reached the shell')).Count -eq 2
        }

        function Open-Palette {
            [SshBuildUi]::Command($window, 125)
            Wait-Verify 'The favorite command panel did not open.' {
                $hwnd = [SshBuildUi]::Find($app.Id, '常用命令')
                if ($hwnd -ne [IntPtr]::Zero -and [SshBuildUi]::GetDlgItem($hwnd, 201) -ne [IntPtr]::Zero) { $hwnd }
            }
        }

        function Find-Favorite([IntPtr]$Palette, [string]$Query, [string]$Command) {
            [SshBuildUi]::Set($Palette, 201, $Query)
            [SshBuildUi]::Command($Palette, 201, 0x300)
            $null = Wait-Verify "The favorite search did not show $Query." {
                [SshBuildUi]::Text($Palette, 204) -eq $Command
            }
        }

        $palette = Open-Palette
        Find-Favorite $palette 'pw' 'pwd'
        [SshBuildUi]::Command($palette, 208)
        $null = Wait-Verify 'The saved command was not inserted.' {
            [SshBuildUi]::Text($window, 110).Contains('favorite staged without Enter')
        }
        if ([SshBuildUi]::Text($window, 110).Contains('echo: pwd')) {
            throw 'The favorite was executed on insertion.'
        }
        [SshBuildUi]::TerminalInput($window, [string][char]13)
        $null = Wait-Verify 'The staged favorite did not reach the shell after Enter.' {
            [SshBuildUi]::Text($window, 110).Contains('echo: pwd')
        }

        if ($VerifyCommandStorage) {
            $palette = Open-Palette
            [SshBuildUi]::Command($palette, 205)
            $null = Wait-Verify 'Creating a new favorite did not clear the editor.' {
                [SshBuildUi]::Text($palette, 203) -eq ''
            }
            [SshBuildUi]::Set($palette, 203, 'Persisted favorite')
            [SshBuildUi]::Set($palette, 204, 'printf favorite-marker-unique')
            [SshBuildUi]::Command($palette, 206)
            $first = Wait-Verify 'Saving a favorite did not write encrypted settings.' {
                $state = Get-Content -LiteralPath $config -Raw | ConvertFrom-Json
                if ($state.windows_favorite_commands) { $state.windows_favorite_commands }
            }
            $settingsText = [IO.File]::ReadAllText($config)
            if ($settingsText.Contains('favorite-marker-unique') -or $settingsText.Contains('Persisted favorite')) {
                throw 'The favorite was saved in plaintext.'
            }
            [SshBuildUi]::Command($palette, 209)
            $null = Wait-Verify 'The command panel did not close.' {
                [SshBuildUi]::Find($app.Id, '常用命令') -eq [IntPtr]::Zero
            }
            $palette = Open-Palette
            Find-Favorite $palette 'Persisted favorite' 'printf favorite-marker-unique'
            [SshBuildUi]::Set($palette, 204, 'printf edited-favorite-marker')
            [SshBuildUi]::Command($palette, 206)
            $second = Wait-Verify 'The edited favorite did not persist.' {
                $state = Get-Content -LiteralPath $config -Raw | ConvertFrom-Json
                if ($state.windows_favorite_commands -and $state.windows_favorite_commands -ne $first) {
                    $state.windows_favorite_commands
                }
            }
            Find-Favorite $palette 'Persisted favorite' 'printf edited-favorite-marker'
            [SshBuildUi]::Command($palette, 207)
            $null = Wait-Verify 'Deleting the favorite did not persist.' {
                $state = Get-Content -LiteralPath $config -Raw | ConvertFrom-Json
                if ($state.windows_favorite_commands -and $state.windows_favorite_commands -ne $second) {
                    [SshBuildUi]::Text($palette, 204) -eq ''
                }
            }
            [SshBuildUi]::Command($palette, 209)
            'Favorite creation, encrypted reload, editing, and removal passed.'
        }
        'Tab completion, favorite search, and insertion before Enter passed.'
        [SshBuildUi]::TerminalInput($window, 'z')
        $null = Wait-Verify 'The remote side did not receive typing before Enter.' {
            [SshBuildUi]::Text($window, 110).Contains('key z received before Enter')
        }
        [SshBuildUi]::TerminalInput($window, "中文终端验证`r")
        $null = Wait-Verify 'UTF-8 input or Enter did not reach the remote terminal.' {
            [SshBuildUi]::Text($window, 110).Contains('echo: 中文终端验证')
        }
        [SshBuildUi]::TerminalInput($window, "fullscreen`r")
        $null = Wait-Verify 'The alternate screen did not replace the active view.' {
            $screen = [SshBuildUi]::Text($window, 110)
            $screen.Contains('fullscreen fixture') -and !$screen.Contains('fixture shell')
        }
        [SshBuildUi]::TerminalKey($window, 0x26)
        $null = Wait-Verify 'The arrow key did not reach the remote application.' {
            [SshBuildUi]::Text($window, 110).Contains('arrow-up received')
        }
        [SshBuildUi]::TerminalInput($window, [string][char]3)
        $null = Wait-Verify 'Ctrl+C or alternate-screen restore failed.' {
            $screen = [SshBuildUi]::Text($window, 110)
            $screen.Contains('interrupt received') -and $screen.Contains('fixture shell') -and !$screen.Contains('fullscreen fixture')
        }
        if (![SshBuildUi]::SetWindowPos($window, [IntPtr]::Zero, 0, 0, 800, 650, 0x16)) {
            throw 'Could not resize the window.'
        }
        $null = Wait-Verify 'The remote PTY did not receive the updated size.' {
            [SshBuildUi]::Text($window, 110) -match 'viewport \d+x\d+'
        }
        [SshBuildUi]::Command($window, 113)
        $saved = [IO.File]::ReadAllText($config)
        if (!$saved.Contains('SHA256:') -or $saved.Contains('local-fixture-only')) { throw 'Unexpected credential or trust record in saved configuration.' }
        $null = [SshBuildUi]::PostMessage($window, 0x10, [IntPtr]::Zero, [IntPtr]::Zero)
        if (!$app.WaitForExit(3000)) { throw 'Win32 application did not exit.' }
        "Win32 direct typing, UTF-8, application cursor keys, alternate screen, Ctrl+C, and PTY resizing passed. Window/control detection: $elapsed ms."
    } finally {
        if ($app -and !$app.HasExited) { Stop-Process -Id $app.Id }
        if (!$fixture.HasExited) { Stop-Process -Id $fixture.Id }
        Remove-Item Env:SSH_BUILD_FIXTURE_COUNT,Env:SSH_BUILD_FIXTURE_PORT,Env:SSH_BUILD_DATA_DIR,Env:SSH_BUILD_GUI_TERMINAL
    }
} finally { Pop-Location }
