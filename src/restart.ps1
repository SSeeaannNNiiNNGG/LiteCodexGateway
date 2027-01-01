$ErrorActionPreference = 'Stop'
try {
    $pkg = Get-AppxPackage -Name 'OpenAI.Codex' -ErrorAction SilentlyContinue | Select-Object -First 1
    $target = $null
    $desktop = $null
    if ($pkg) {
        $entry = (Get-AppxPackageManifest -Package $pkg.PackageFullName -ErrorAction SilentlyContinue).Package.Applications.Application |
            Where-Object { $_.Id -eq 'App' -and $_.Executable -match '(^|[\\/])(ChatGPT|Codex)\.exe$' } | Select-Object -First 1
        if ($entry) {
            $target = $pkg.PackageFamilyName + '!' + $entry.Id
            $desktop = [IO.Path]::GetFullPath((Join-Path $pkg.InstallLocation $entry.Executable))
        }
    }
    if (!$target) {
        $apps = @(Get-StartApps -ErrorAction SilentlyContinue)
        $app = $apps | Where-Object { $_.AppID -match '^OpenAI\.Codex_[a-z0-9]+!App$' } | Select-Object -First 1
        if (!$app) { $app = $apps | Where-Object { $_.AppID -eq 'com.openai.codex' } | Select-Object -First 1 }
        if (!$app) { exit 10 }
        $target = $app.AppID
    }
    $session = [Diagnostics.Process]::GetCurrentProcess().SessionId
    $known = @{}
    function DesktopProcesses {
        Get-Process -Name ChatGPT,Codex -ErrorAction SilentlyContinue | Where-Object {
            $_.SessionId -eq $session -and $_.Path -and
            ( ($desktop -and $_.Path -eq $desktop) -or $_.Path -match '\\WindowsApps\\OpenAI\.Codex_[^\\]+\\app\\(ChatGPT|Codex)\.exe$' -or
              (!$desktop -and $_.Path -match '\\(ChatGPT|Codex)\\(ChatGPT|Codex)\.exe$') )
        }
    }
    # Keep process handles so a recycled PID can never select another application.
    function Snapshot {
        $roots = @(DesktopProcesses)
        foreach ($proc in $roots) {
            try {
                $null = $proc.Handle
                if (!$proc.HasExited) { $known[$proc.Id] = $proc }
            } catch { continue }
        }
        if ($roots.Count -or $known.Count) {
            try {
                $rows = @(Get-CimInstance -ClassName Win32_Process -Filter "SessionId=$session AND (Name LIKE 'codex%.exe' OR Name LIKE 'ChatGPT%.exe')" -Property ProcessId,ParentProcessId,Name -OperationTimeoutSec 2 -ErrorAction Stop)
                for ($depth=0; $depth -lt 4; $depth++) {
                    $added = $false
                    foreach ($row in $rows) {
                        $parent = $known[[int]$row.ParentProcessId]
                        if (!$parent -or $known.ContainsKey([int]$row.ProcessId)) { continue }
                        try {
                            $child = Get-Process -Id $row.ProcessId -ErrorAction Stop
                            $null = $child.Handle
                            if ($child.SessionId -ne $session -or $child.HasExited -or $child.StartTime -lt $parent.StartTime) { continue }
                            if ($parent.HasExited -and $child.StartTime -gt $parent.ExitTime) { continue }
                            if ($child.ProcessName -notmatch '^(ChatGPT|Codex)([-. ].+)?$') { continue }
                            if ($child.Path -notmatch '\\WindowsApps\\OpenAI\.Codex_[^\\]+\\app\\(resources\\.*|[^\\]+\.exe)$') { continue }
                            $known[$child.Id] = $child
                            $added = $true
                        } catch { continue }
                    }
                    if (!$added) { break }
                }
            } catch { } # If process ancestry is unavailable, only stop verified desktop executables.
        }
        $known.Values | Where-Object { !$_.HasExited }
    }
    $running = @(Snapshot)
    if ($running.Count) {
        foreach ($window in $running) {
            try { if (!$window.HasExited -and $window.MainWindowHandle -ne 0) { $null = $window.CloseMainWindow() } } catch { }
        }
        $until = [DateTime]::UtcNow.AddSeconds(5)
        while (@($running | Where-Object { !$_.HasExited }).Count -and [DateTime]::UtcNow -lt $until) { Start-Sleep -Milliseconds 250 }
    }
    $quiet = 0
    for ($round=0; $round -lt 6; $round++) {
        $left = @(Snapshot)
        if (!$left.Count -and !@(DesktopProcesses).Count) {
            $quiet++
            if ($quiet -ge 2) { break }
        } else {
            $quiet = 0
            if ($round -lt 4) {
                foreach ($proc in $left) {
                    try { if (!$proc.HasExited) { $proc.Kill() } } catch { }
                }
            }
        }
        Start-Sleep -Milliseconds 600
    }
    if ($quiet -lt 2 -or @(DesktopProcesses).Count) { exit 11 }
    Start-Process -FilePath (Join-Path $env:WINDIR 'explorer.exe') -ArgumentList ('shell:AppsFolder\' + $target) -WindowStyle Hidden
    $stable = 0
    for ($i = 0; $i -lt 40; $i++) {
        Start-Sleep -Milliseconds 350
        if (@(DesktopProcesses).Count) { $stable++ } else { $stable = 0 }
        if ($stable -ge 4) { exit 0 }
    }
    exit 12
} catch { exit 13 }
