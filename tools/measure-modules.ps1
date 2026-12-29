# Developer-only benchmark. It never writes application activity reports or changes user settings.
param([int]$Seconds = 30,[int]$Rounds = 2,[string]$CoreExe,[string]$DiskExe,[string]$NetworkExe,[string]$CatalogDirectory)
$ErrorActionPreference='Stop'
$root=Split-Path -Parent $PSScriptRoot
if(-not $CoreExe){$CoreExe=Join-Path $root 'target\release\dotop.exe'}
if(-not $DiskExe){$DiskExe=Join-Path $root 'target\release\taskmon-module-disk.exe'}
if(-not $NetworkExe){$NetworkExe=Join-Path $root 'target\release\taskmon-module-network.exe'}
foreach($f in @($CoreExe,$DiskExe,$NetworkExe)){if(-not(Test-Path -LiteralPath $f)){throw "Missing $f"}}
if($Seconds -lt 15 -or $Rounds -lt 1 -or $Rounds -gt 3){throw 'Use at least 15 seconds and 1–3 rounds'}
$work=Join-Path $root ('target\benchmark-'+(Get-Date -Format 'yyyyMMdd-HHmmss'))
foreach($mode in @('base','both')){
    $dir=Join-Path $work $mode;New-Item -ItemType Directory -Path $dir -Force|Out-Null
    Copy-Item -LiteralPath $CoreExe -Destination (Join-Path $dir 'dotop.exe')
    $active=if($mode -eq 'both'){'yes'}else{'no'}
    @("language = en","colors = windows","graphs = auto","smooth = no","interval_ms = 1000","gpu = yes","module_disk = $active","module_network = $active") | Set-Content -LiteralPath (Join-Path $dir 'dotop.ini') -Encoding Ascii
    if($mode -eq 'both'){
        $mods=Join-Path $dir 'modules';New-Item -ItemType Directory -Path $mods|Out-Null
        if($CatalogDirectory){
            Copy-Item -LiteralPath $DiskExe -Destination (Join-Path $mods 'taskmon-module-disk.exe')
            Copy-Item -LiteralPath $NetworkExe -Destination (Join-Path $mods 'taskmon-module-network.exe')
            foreach($kind in @('disk','network')){Copy-Item -LiteralPath (Join-Path $CatalogDirectory "$kind.catalog") -Destination $mods}
        }else{
            Copy-Item -LiteralPath $DiskExe -Destination (Join-Path $mods 'taskmon-module-disk-v0.5.0-windows-x64.exe')
            Copy-Item -LiteralPath $NetworkExe -Destination (Join-Path $mods 'taskmon-module-network-v0.5.0-windows-x64.exe')
        }
    }
}
$processors=[Environment]::ProcessorCount
$tm=@(Get-Process | Where-Object ProcessName -eq 'Taskmgr'); if(-not $tm.Count){Start-Process taskmgr.exe;Start-Sleep -Seconds 5;$tm=@(Get-Process|Where-Object ProcessName -eq 'Taskmgr')}
if($tm.Count -ne 1){throw "Expected one Task Manager instance, got $($tm.Count)"};$tmId=$tm[0].Id
function OwnProcesses($dir){@(Get-Process | Where-Object { ($_.ProcessName -eq 'dotop' -or $_.ProcessName -like 'taskmon-module-*') -and $_.Path -and $_.Path.StartsWith($dir+'\',[StringComparison]::OrdinalIgnoreCase) })}
function Snap($ids){$r=@{};foreach($id in $ids){$process=Get-Process -Id $id -ErrorAction Stop;$r[$id]=@(($process.TotalProcessorTime.TotalMilliseconds),($process.WorkingSet64/1MB))};$r}
$results=@()
$output=Join-Path $work 'measurements.json'
function Save-Results([bool]$Complete){
    [ordered]@{Date=(Get-Date -Format o);Complete=$Complete;LogicalProcessors=$processors;SamplingSeconds=$Seconds;Rounds=$Rounds;CoreHash=(Get-FileHash -LiteralPath $CoreExe).Hash;DiskHash=(Get-FileHash -LiteralPath $DiskExe).Hash;NetworkHash=(Get-FileHash -LiteralPath $NetworkExe).Hash;Results=$results}|ConvertTo-Json -Depth 5|Set-Content -LiteralPath $output -Encoding UTF8
}
for($round=1;$round -le $Rounds;$round++){
    $order=if($round%2){@('base','both')}else{@('both','base')}
    foreach($mode in $order){
        $dir=Join-Path $work $mode;$exe=Join-Path $dir 'dotop.exe';$console=$null
        try{
            $console=Start-Process -FilePath "$env:SystemRoot\System32\conhost.exe" -ArgumentList ('"'+$exe+'"') -PassThru
            Start-Sleep -Seconds 5
            $own=OwnProcesses $dir;$expected=if($mode -eq 'base'){1}else{3}
            if($own.Count -ne $expected){throw "Expected $expected owned processes for $mode, got $($own.Count)"}
            $appIds=@($own|ForEach-Object Id)+@($console.Id);$ids=$appIds+@($tmId)
            Write-Host "Round $round mode $mode; Task Manager $tmId; test app IDs $($appIds -join ',')"
            if(-not (Get-Process -Id $console.Id -ErrorAction SilentlyContinue)){throw 'Classic console host did not remain alive'}
            $start=Snap $ids;$memory=@{};foreach($id in $ids){$memory[$id]=@($start[$id][1])}
            $clock=[Diagnostics.Stopwatch]::StartNew();$last=$start
            while($clock.Elapsed.TotalSeconds -lt $Seconds){Start-Sleep -Milliseconds ([int][Math]::Max(1,[Math]::Min(5000,($Seconds-$clock.Elapsed.TotalSeconds)*1000)));$last=Snap $ids;foreach($id in $ids){$memory[$id]+=$last[$id][1]}}
            $elapsed=$clock.Elapsed.TotalMilliseconds
            foreach($group in @(@{Name='Task Manager';Ids=@($tmId)},@{Name='dotop + console and active modules';Ids=$appIds})){
                $cpu=0.0;$ram=0.0;foreach($id in $group.Ids){$cpu+=$last[$id][0]-$start[$id][0];$ram+=($memory[$id]|Measure-Object -Average).Average}
                $results+=[pscustomobject]@{Round=$round;Mode=$mode;Program=$group.Name;Seconds=[Math]::Round($elapsed/1000,2);CpuOneCorePct=[Math]::Round(100*$cpu/$elapsed,3);WorkingSetMiB=[Math]::Round($ram,2);Processes=$group.Ids.Count}
            }
            Save-Results $false
            $results[-2..-1]|Format-Table -AutoSize|Out-String|Write-Host
        }finally{
            # Close only processes launched from this exact fresh benchmark directory, and its own console host. Never Task Manager or the user's monitor.
            foreach($proc in @(OwnProcesses $dir)){Stop-Process -Id $proc.Id -ErrorAction SilentlyContinue}
            if($console -and (Get-Process -Id $console.Id -ErrorAction SilentlyContinue)){Stop-Process -Id $console.Id -ErrorAction SilentlyContinue}
        }
        Start-Sleep -Seconds 2
    }
}
Save-Results $true
Write-Host "Results saved: $output";Get-Content -LiteralPath $output
