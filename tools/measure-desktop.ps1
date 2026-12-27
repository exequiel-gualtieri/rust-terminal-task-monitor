# Windows, one isolated terminal + the existing Task Manager, side by side.
# Supply an empty scratch directory under ejecutable/ and the directory containing
# the six verified historical binaries. Only the current candidate gets CLI options.
param(
    [Parameter(Mandatory)][string]$Candidate,
    [Parameter(Mandatory)][string]$Releases,
    [Parameter(Mandatory)][string]$Scratch,
    [Parameter(Mandatory)][string]$Output,
    [ValidateSet('classic','terminal')][string[]]$Consoles = @('classic','terminal'),
    [switch]$CheckOnly
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$history = (Get-Content (Join-Path $root 'docs/benchmark-history.json') -Raw -Encoding UTF8 | ConvertFrom-Json).clean_versions
$files = @{}
Get-ChildItem -LiteralPath $Releases -Filter '*.exe' -File -Recurse | ForEach-Object {
    $files[(Get-FileHash -LiteralPath $_.FullName).Hash] = $_.FullName
}
$cases = [ordered]@{}
foreach ($item in $history) {
    if ($item.id -eq 'actual') { continue }
    if (!$files[$item.sha256]) { throw "Missing verified binary for $($item.id)" }
    $cases[$item.id] = $files[$item.sha256]
}
$cases['whole'] = (Get-Item -LiteralPath $Candidate).FullName
$cases['current'] = $cases['whole']
$digests = [ordered]@{}
foreach ($key in $cases.Keys) { $digests[$key] = (Get-FileHash -LiteralPath $cases[$key]).Hash.ToLowerInvariant() }
$dir = Get-Item -LiteralPath $Scratch
if (!$dir.FullName.StartsWith((Join-Path $root 'ejecutable\'),[StringComparison]::OrdinalIgnoreCase) -or
    $dir.Attributes -band [IO.FileAttributes]::ReparsePoint -or (Get-ChildItem -Force -LiteralPath $dir.FullName)) {
    throw 'Use an empty working directory inside ejecutable/'
}
$exe = Join-Path $dir.FullName 'taskmon.exe'
$ini = Join-Path $dir.FullName 'taskmon.ini'
$cores = [Environment]::ProcessorCount
if ($cores -ne (Get-CimInstance Win32_ComputerSystem -Property NumberOfLogicalProcessors).NumberOfLogicalProcessors -or $cores -gt 64) {
    throw 'This benchmark requires one processor group and access to all logical CPUs'
}
$tm = @(Get-Process Taskmgr -ErrorAction SilentlyContinue)
if ($tm.Count -ne 1 -or !$tm[0].MainWindowHandle) { throw 'Show a single Task Manager on the left of the desktop' }
$manager = $tm[0]
$mh = $manager.MainWindowHandle
if (Get-Process taskmon -ErrorAction SilentlyContinue) { throw 'Another monitor is running' }
if (Get-Process blender -ErrorAction SilentlyContinue) { throw 'Check background workload first' }
$report = [ordered]@{
    date = Get-Date -Format 'yyyy-MM-dd'
    head = (git -C $root rev-parse HEAD)
    build = [Environment]::OSVersion.Version.Build
    logical = $cores
    sha256 = $digests
    rows = @()
}
if (Test-Path -LiteralPath $Output) {
    $previous = Get-Content -LiteralPath $Output -Encoding UTF8 -Raw | ConvertFrom-Json
    if ($previous.date -ne $report.date -or $previous.head -ne $report.head -or $previous.logical -ne $cores -or
        $previous.build -ne $report.build -or ($previous.sha256 | ConvertTo-Json -Compress) -ne ($digests | ConvertTo-Json -Compress)) {
        throw 'Incompatible report, use a fresh output file'
    }
    $report.rows = @($previous.rows)
}
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class DesktopBench {
    [StructLayout(LayoutKind.Sequential)] public struct Box {
        public int L,T,R,B;
        public override string ToString(){return L+","+T+","+R+","+B;}
    }
    [StructLayout(LayoutKind.Sequential)] struct SmallBox { public short L,T,R,B; }
    [StructLayout(LayoutKind.Sequential)] struct Info { public short W,H,X,Y; public ushort A; public SmallBox Window; public short MW,MH; }
    [StructLayout(LayoutKind.Sequential)] struct Key { public int Type,Down; public ushort Count,Vk,Scan,Ch; public uint Control; }
    [DllImport("kernel32.dll")] static extern bool FreeConsole();
    [DllImport("kernel32.dll")] static extern bool AttachConsole(uint id);
    [DllImport("kernel32.dll")] static extern IntPtr GetConsoleWindow();
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern IntPtr CreateFileW(string file,uint access,uint share,IntPtr sa,uint mode,uint flags,IntPtr tpl);
    [DllImport("kernel32.dll")] static extern bool GetConsoleScreenBufferInfo(IntPtr h,out Info info);
    [DllImport("kernel32.dll")] static extern bool GetCurrentConsoleFont(IntPtr h,bool max,out long font);
    [DllImport("kernel32.dll")] static extern bool WriteConsoleInputW(IntPtr h,ref Key key,uint n,out uint sent);
    [DllImport("kernel32.dll")] static extern bool GetSystemTimes(out long idle,out long kernel,out long user);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Box r);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h,IntPtr after,int x,int y,int w,int ht,uint flags);
    [DllImport("user32.dll")] static extern bool SystemParametersInfo(uint action,uint param,out Box r,uint flags);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(long pt);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h,uint flags);
    public static long[] Times(){
        long idle,kernel,user;
        if(!GetSystemTimes(out idle,out kernel,out user)) throw new Exception("No CPU times");
        return new long[]{idle,kernel+user};
    }
    public static Box Rect(IntPtr h){
        Box r;
        if(!IsWindowVisible(h)||IsIconic(h)||!GetWindowRect(h,out r)) throw new Exception("Window minimized or hidden");
        return r;
    }
    public static bool Clear(IntPtr h){
        Box r=Rect(h);
        foreach (int i in new int[]{1,5,9}) foreach (int j in new int[]{1,5,9}){
            int x=r.L+i*(r.R-r.L)/10, y=r.T+j*(r.B-r.T)/10;
            if(GetAncestor(WindowFromPoint(((long)y<<32)|(uint)x),2)!=h) return false;
        }
        return true;
    }
    public static void Place(IntPtr h,IntPtr tm){
        Box desk,other=Rect(tm),r=Rect(h);
        if(!SystemParametersInfo(48,0,out desk,0)) throw new Exception("No desktop");
        int x=other.R+10;
        if(x+r.R-r.L>desk.R+8 || r.B-r.T>desk.B-desk.T+8) throw new Exception("Not enough space: "+desk+" manager "+other+" terminal "+r);
        if(!Clear(tm)) SetWindowPos(tm,IntPtr.Zero,0,0,0,0,0x13);
        if(!SetWindowPos(h,IntPtr.Zero,x,desk.T,0,0,0x11)) throw new Exception("Cannot position test window");
    }
    // Access only the console belonging to the test copy. Quit via its normal Q action.
    public static long[] ConsoleAction(uint id,string action){
        bool restore=FreeConsole();
        try {
            if(!AttachConsole(id)) throw new Exception("Cannot attach to the test console");
            bool quit=action=="quit";
            IntPtr h=CreateFileW(quit?"CONIN$":"CONOUT$",0xc0000000,3,IntPtr.Zero,3,0,IntPtr.Zero);
            try {
                if(quit){
                    Key k=new Key{Type=1,Down=1,Count=1,Vk=81,Scan=16,Ch=113};
                    uint sent;
                    if(!WriteConsoleInputW(h,ref k,1,out sent)||sent!=1) throw new Exception("Q failed");
                    return null;
                }
                Info i;
                if(!GetConsoleScreenBufferInfo(h,out i)) throw new Exception("Cannot check console size");
                if(action=="resize"){
                    IntPtr window=GetConsoleWindow();
                    Box r=Rect(window);
                    long font;
                    if(!GetCurrentConsoleFont(h,false,out font)) throw new Exception("No console font metrics");
                    int w=r.R-r.L+(88-(i.Window.R-i.Window.L+1))*(int)((font>>32)&65535);
                    int t=r.B-r.T+(30-(i.Window.B-i.Window.T+1))*(int)(font>>48);
                    if(!SetWindowPos(window,IntPtr.Zero,0,0,w,t,0x16)) throw new Exception("Cannot set classic size");
                }
                return new long[]{i.Window.R-i.Window.L+1,i.Window.B-i.Window.T+1,GetConsoleWindow().ToInt64()};
            } finally { CloseHandle(h); }
        } finally { FreeConsole(); if(restore) AttachConsole(0xffffffff); }
    }
}
'@

function Get-PairLayout {
    $a = [DesktopBench]::Rect($wh)
    $b = [DesktopBench]::Rect($mh)
    if ($a.L -lt $b.R) { throw 'Overlapping windows' }
    if (![DesktopBench]::Clear($mh)) { throw 'Task Manager is covered' }
    if (![DesktopBench]::Clear($wh)) { throw 'Terminal is covered' }
    "$a/$b"
}
function Get-Counters {
    $cpu = @(); $ram = @()
    foreach ($group in $groups) {
        $ticks = 0L; $bytes = 0L
        foreach ($p in $group) {
            $p.Refresh()
            if ($p.HasExited) { throw 'One of the applications exited' }
            $ticks += $p.TotalProcessorTime.Ticks
            $bytes += $p.WorkingSet64
        }
        $cpu += $ticks
        $ram += $bytes
    }
    [pscustomobject]@{cpu=$cpu; ram=$ram; system=[DesktopBench]::Times()}
}
function Invoke-Pair($version, $kind, $round) {
    if (Get-Process taskmon -ErrorAction SilentlyContinue) { throw 'Expected no other instance' }
    if ($kind -eq 'terminal' -and (Get-Process WindowsTerminal -ErrorAction SilentlyContinue)) { throw 'Windows Terminal is already in use' }
    Copy-Item -LiteralPath $cases[$version] -Destination $exe -Force
    if ((Get-FileHash -LiteralPath $exe).Hash -ne $digests[$version]) { throw 'Test copy hash mismatch' }
    @('language = en','colors = night','graphs = auto','smooth = no','interval_ms = 1000','gpu = yes',
      'module_disk = no','module_network = no') | Set-Content -LiteralPath $ini -Encoding Ascii
    $option = if ($version -eq 'whole') { ' --whole-frames' } else { '' }
    $line = '"'+$exe+'"'+$option
    $monitor = $null
    Write-Host "Start: $kind $version round $round"
    try {
        if ($kind -eq 'classic') {
            $shell = Start-Process "$env:WINDIR\System32\conhost.exe" -ArgumentList $line -PassThru
        } else {
            Start-Process wt.exe -ArgumentList ('-w -1 --size 88,30 new-tab '+$line)
        }
        for ($i=0; $i -lt 40 -and !$monitor; $i++) {
            Start-Sleep -Milliseconds 250
            $monitor = Get-Process taskmon -ErrorAction SilentlyContinue | Where-Object Path -eq $exe | Select-Object -First 1
        }
        if (!$monitor) { throw 'Could not identify the test process' }
        Start-Sleep -Milliseconds 900
        if ($kind -eq 'classic') {
            $size = [DesktopBench]::ConsoleAction($monitor.Id,'resize')
            $wh = [IntPtr]$size[2]
            $hosts = @($shell)
        } else {
            $wt = @(Get-Process WindowsTerminal)
            if ($wt.Count -ne 1) { throw 'Terminal is not isolated' }
            $wh = $wt[0].MainWindowHandle
            $parent = (Get-CimInstance Win32_Process -Filter "ProcessId=$($monitor.Id)" -Property ParentProcessId).ParentProcessId
            $backend = @(Get-CimInstance Win32_Process -Filter "Name='OpenConsole.exe'" -Property ParentProcessId,ProcessId |
                Where-Object { $_.ParentProcessId -eq $wt[0].Id -or $_.ProcessId -eq $parent })
            if ($backend.Count -ne 1) { throw "Expected a single OpenConsole backend, got $($backend.Count)" }
            $hosts = @($wt[0],(Get-Process -Id $backend[0].ProcessId))
        }
        [DesktopBench]::Place($wh,$mh)
        Start-Sleep -Seconds 4
        $size = [DesktopBench]::ConsoleAction($monitor.Id,'read')
        if ($size[0] -ne 88 -or $size[1] -ne 30) { throw "Unexpected grid $($size[0]) x $($size[1])" }
        $layout = Get-PairLayout
        if ($CheckOnly) { Write-Host "OK: $kind 88x30, $($hosts.Count) host process(es), $layout"; return }
        $groups = @(@($monitor),$hosts,@($manager))
        $first = Get-Counters
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $memory = $first.ram.Clone()
        for ($i=1; $i -le 6; $i++) {
            Start-Sleep -Milliseconds ([Math]::Max(1,5000*$i-$clock.ElapsedMilliseconds))
            $last = Get-Counters
            $duration = $clock.Elapsed.TotalSeconds
            if ((Get-PairLayout) -ne $layout) { throw 'Window geometry changed' }
            for ($j=0; $j -lt 3; $j++) { $memory[$j] += $last.ram[$j] }
        }
        $endSize = [DesktopBench]::ConsoleAction($monitor.Id,'read')
        if ($endSize[0] -ne 88 -or $endSize[1] -ne 30) { throw 'Grid changed' }
        $load = 100*(1-($last.system[0]-$first.system[0])/($last.system[1]-$first.system[1]))
        $row = [ordered]@{version=$version;console=$kind;round=$round;seconds=[math]::Round($duration,4);
            grid='88x30';layout=$layout;systemCpu=[math]::Round($load,4)}
        for ($j=0; $j -lt 3; $j++) {
            $label = @('app','host','manager')[$j]
            $row[$label+'Cpu'] = [math]::Round(100*($last.cpu[$j]-$first.cpu[$j])/(1e7*$duration*$cores),6)
            $row[$label+'MiB'] = [math]::Round($memory[$j]/7/1MB,4)
        }
        if ($row.managerCpu -le 0 -or $row.hostCpu -le 0) { throw 'Missing reference or rendering cost' }
        $report.rows += [pscustomobject]$row
        $report | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $Output -Encoding UTF8
        Write-Host ("Done: {0:N3}% vs {1:N3}%, load {2:N1}%" -f ($row.appCpu+$row.hostCpu),$row.managerCpu,$load)
    } finally {
        if ($monitor -and !$monitor.HasExited -and $monitor.Path -eq $exe) {
            [void][DesktopBench]::ConsoleAction($monitor.Id,'quit')
            if (!$monitor.WaitForExit(5000)) { throw 'The test copy did not respond to Q' }
        }
        Start-Sleep -Milliseconds 900
    }
}
# Reverse both the terminals and version order on the second pass.
for ($round=1; $round -le 2; $round++) {
    $order = @($Consoles)
    if ($round -eq 2) { [array]::Reverse($order) }
    foreach ($kind in $order) {
        if ($CheckOnly) { Invoke-Pair 'current' $kind 0; continue }
        $versions = @($cases.Keys)
        if (($round -eq 2) -xor ($kind -eq 'terminal')) { [array]::Reverse($versions) }
        foreach ($version in $versions) {
            if ($report.rows | Where-Object { $_.version -eq $version -and $_.console -eq $kind -and $_.round -eq $round }) { continue }
            for ($attempt=1; $attempt -le 4; $attempt++) {
                try {
                    Invoke-Pair $version $kind $round
                    break
                } catch {
                    if ($_.Exception.Message -notmatch 'covered|Window geometry changed' -or $attempt -eq 4) { throw }
                    Write-Host "Interrupted pair discarded: $($_.Exception.Message)"
                    Start-Sleep -Seconds 4
                    for ($wait=0; $wait -lt 60 -and ![DesktopBench]::Clear($mh); $wait++) {
                        Start-Sleep -Seconds 2
                    }
                }
            }
        }
    }
    if ($CheckOnly) { break }
}
