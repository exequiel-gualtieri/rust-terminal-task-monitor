# Compares the CPU and memory of the monitor with Windows Task Manager.
# Only reads counters. Closes nothing but the programs it opens.
param([int]$Seconds = 30)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
# Uses ejecutable\ if it exists, otherwise the latest build.
$folder = 'ejecutable', 'target\release' | ForEach-Object { Join-Path $root $_ } | Where-Object { Test-Path (Join-Path $_ 'taskmon.exe') } | Select-Object -First 1
if (-not $folder) { throw 'taskmon.exe not found. Build it first: cargo build --release' }
$panel = Join-Path $folder 'taskmon.exe'
$window = Join-Path $folder 'taskmon-gui.exe'
$report = Join-Path $folder 'measurement.txt'
$processors = [Environment]::ProcessorCount
$names = @('Taskmgr.exe', 'taskmon.exe', 'taskmon-gui.exe', 'conhost.exe', 'WindowsTerminal.exe', 'OpenConsole.exe')

function Get-Processes {
    $filter = ($names | ForEach-Object { "Name='$_'" }) -join ' OR '
    @(Get-CimInstance Win32_Process -Filter $filter)
}
function Get-CpuTime($p) { ([double]$p.KernelModeTime + [double]$p.UserModeTime) / 1e7 }

# Measures several groups of processes at once. $groups: name -> list of PIDs.
function Measure-Groups($groups) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $before = Get-Processes
    Start-Sleep -Seconds $Seconds
    $elapsed = $clock.Elapsed.TotalSeconds
    $after = Get-Processes
    foreach ($name in $groups.Keys) {
        $cpu = 0.0; $ws = 0.0; $private = 0.0; $seen = 0
        foreach ($id in $groups[$name]) {
            $a = $before | Where-Object { $_.ProcessId -eq $id }
            $d = $after | Where-Object { $_.ProcessId -eq $id }
            if ($a -and $d) {
                if ($null -eq $d.KernelModeTime -or $null -eq $d.WorkingSetSize) { Write-Warning "Windows gives no counters for $($d.Name)."; continue }
                $seen++
                $cpu += (Get-CpuTime $d) - (Get-CpuTime $a)
                $ws += [double]$d.WorkingSetSize / 1MB
                $private += [double]$d.PrivatePageCount / 1MB
            }
        }
        if ($seen -eq 0 -or $seen -lt @($groups[$name]).Count) { Write-Warning "$name closed during the measurement."; continue }
        [pscustomobject]@{
            Program = $name
            'CPU ms' = [math]::Round($cpu * 1000)
            '% of a core' = [math]::Round(100 * $cpu / $elapsed, 2)
            '% of the PC' = [math]::Round(100 * $cpu / $elapsed / $processors, 3)
            'RAM MB' = [math]::Round($ws, 1)
            'Private MB' = [math]::Round($private, 1)
        }
    }
}

$started = Get-Processes
$startIds = @($started | ForEach-Object { $_.ProcessId })
# If already open, this brings it to the front: minimized it would use less.
Start-Process taskmgr.exe
$opened = @()
$rows = @()
try {
    Write-Host "Test 1 of 2: $Seconds s. Do not minimize or cover the windows."
    $console = Start-Process conhost.exe -ArgumentList ('"{0}"' -f $panel) -PassThru
    $opened += $console.Id
    $gui = $null
    if (Test-Path -LiteralPath $window) { $gui = Start-Process -FilePath $window -PassThru; $opened += $gui.Id }
    Start-Sleep -Seconds 6
    $current = Get-Processes
    $tm = @($current | Where-Object { $_.Name -eq 'Taskmgr.exe' } | ForEach-Object { $_.ProcessId })
    $app = @($current | Where-Object { $_.Name -eq 'taskmon.exe' -and $_.ProcessId -notin $startIds } | ForEach-Object { $_.ProcessId })
    $opened += $app
    if ($app.Count -eq 0) { throw 'The panel did not start.' }
    $groups = [ordered]@{}
    if ($tm.Count) { $groups['Windows Task Manager'] = $tm } else { Write-Warning 'Task Manager is not open.' }
    $groups['Panel, program only'] = $app
    $groups['Panel + classic console'] = @($app) + @($console.Id)
    if ($gui) { $groups['Win32 window'] = @($gui.Id) }
    $rows += Measure-Groups $groups
    foreach ($id in $opened) { Stop-Process -Id $id -ErrorAction SilentlyContinue }
    $opened = @()
    Start-Sleep -Seconds 2

    $previous = Get-Processes
    if (-not (Get-Command wt.exe -ErrorAction SilentlyContinue)) { Write-Host 'Test 2 skipped: Windows Terminal is not installed.' }
    elseif ($previous | Where-Object { $_.Name -eq 'WindowsTerminal.exe' }) { Write-Host 'Test 2 skipped: Windows Terminal was already open and would mix in its cost.' }
    else {
        Write-Host "Test 2 of 2: $Seconds s in Windows Terminal."
        Start-Process wt.exe -ArgumentList ('"{0}"' -f $panel)
        Start-Sleep -Seconds 7
        $ids = @($previous | ForEach-Object { $_.ProcessId })
        $new = @(Get-Processes | Where-Object { $_.ProcessId -notin $ids -and $_.Name -in 'taskmon.exe', 'WindowsTerminal.exe', 'OpenConsole.exe' })
        $opened = @($new | ForEach-Object { $_.ProcessId })
        if ($new | Where-Object { $_.Name -eq 'taskmon.exe' }) {
            $groups = [ordered]@{ 'Panel + Windows Terminal' = $opened }
            if ($tm.Count) { $groups['Windows Task Manager (2)'] = $tm }
            $rows += Measure-Groups $groups
        } else { Write-Warning 'The panel did not start in Windows Terminal.' }
    }
}
finally {
    foreach ($id in $opened) { Stop-Process -Id $id -ErrorAction SilentlyContinue }
}
$text = $rows | Format-Table -AutoSize | Out-String -Width 160
$text = "Date: $(Get-Date -Format 'yyyy-MM-dd HH:mm') | $Seconds s per test | $processors logical processors`r`n$text"
Set-Content -LiteralPath $report -Value $text -Encoding UTF8
Write-Host $text
Write-Host "Saved to $report"
