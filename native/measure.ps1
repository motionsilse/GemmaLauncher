[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Baseline,
    [Parameter(Mandatory)][string]$Candidate,
    [int]$Runs = 5,
    [string]$OutputDirectory = (Join-Path $PSScriptRoot '../artifacts/measurement')
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$base = (Resolve-Path -LiteralPath $Baseline).Path
$rust = (Resolve-Path -LiteralPath $Candidate).Path
$root = [IO.Path]::GetFullPath($OutputDirectory)
$null = [IO.Directory]::CreateDirectory($root)
if ((Get-Process -ErrorAction SilentlyContinue | Where-Object ProcessName -match '^CatLoader(-[\d.]+-win-x64)?$|^cat-loader$')) {
    throw "Close Cat Loader before measuring."
}
if ((Get-ItemProperty -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run').PSObject.Properties.Name -contains 'Cat Loader') {
    throw "Skip the legacy executable when it would update a Windows startup entry."
}
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class MeasureLoader {
    [DllImport("user32.dll",SetLastError=true)]
    public static extern IntPtr SendMessageTimeout(IntPtr w,uint msg,IntPtr wp,IntPtr lp,uint flags,uint timeout,out IntPtr result);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr w,out Rect rect);
    public struct Rect {public int left,top,right,bottom;}
    public static bool Send(IntPtr w,uint msg,int key) { IntPtr result; return SendMessageTimeout(w,msg,(IntPtr)key,IntPtr.Zero,2,1500,out result)!=IntPtr.Zero; }
    public static bool Ready(IntPtr w) {
        Rect rect;IntPtr output;
        return w != IntPtr.Zero && GetClientRect(w,out rect) && rect.right > 500 && rect.bottom > 380 &&
            SendMessageTimeout(w,0,IntPtr.Zero,IntPtr.Zero,2,300,out output) != IntPtr.Zero;
    }
}
'@
function Measure-LoaderProcess([string]$Program,[string]$Kind) {
    $data = [IO.Path]::GetFullPath((Join-Path $root $Kind))
    $null = [IO.Directory]::CreateDirectory($data)
    [IO.File]::WriteAllText((Join-Path $data 'settings.json'),'{"CloseToTray":false,"IntegrationNoticeShown":true,"LanguagePreference":"ko"}')
    [IO.File]::WriteAllText((Join-Path $data 'preferences.json'),'{"quit_on_close":true,"language":"ko"}')
    $info = [Diagnostics.ProcessStartInfo]::new($Program)
    $info.UseShellExecute = $false
    foreach ($arg in @('--data-dir',$data,'--account-data-dir',(Join-Path $data 'account'))) { $info.ArgumentList.Add($arg) }
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $child=[Diagnostics.Process]::Start($info)
    try {
        do {
            if ($child.HasExited -or $watch.Elapsed.TotalSeconds -gt 20){throw "Could not observe $Kind window."}
            $child.Refresh()
            if ([MeasureLoader]::Ready($child.MainWindowHandle)) { break }
            [Threading.Thread]::Sleep(3)
        } while ($true)
        $ready=$watch.Elapsed.TotalMilliseconds
        $hwnd = $child.MainWindowHandle
        [Threading.Thread]::Sleep(4200)
        $child.Refresh()
        $cpu=$child.TotalProcessorTime.TotalMilliseconds
        [Threading.Thread]::Sleep(1000)
        $child.Refresh()
        [PSCustomObject]@{type=$Kind; readyMs=[Math]::Round($ready,1)
            workingSetMiB=[Math]::Round($child.WorkingSet64/1MB,2)
            privateMiB=[Math]::Round($child.PrivateMemorySize64/1MB,2)
            idleCpuMs=$child.TotalProcessorTime.TotalMilliseconds-$cpu}
        if ($Kind -eq 'rust') {
            if (![MeasureLoader]::Send($hwnd,256,40)) { throw 'Keyboard selection failed' }
            $prefs=Get-Content -LiteralPath (Join-Path $data 'preferences.json') -Raw | ConvertFrom-Json
            if (!$prefs.last.Contains('e4b')) { throw 'Unexpected selected model' }
        }
        $null=[MeasureLoader]::Send($hwnd,16,0)
        if (!$child.WaitForExit(3000) -and $Kind -eq 'rust') {throw "Close timed out for $Kind."}
    } finally {
        if (!$child.HasExited) {$child.Kill();$child.WaitForExit()}
        $child.Dispose()
    }
}
$null=[MeasureLoader]::Ready([IntPtr]::Zero)
$rows=@()
for ($i=0;$i -lt $Runs;$i++) {
    foreach ($k in $(if ($i%2) {'rust','dotnet'} else {'dotnet','rust'})) {
        $row=Measure-LoaderProcess $(if ($k -eq 'dotnet') {$base} else {$rust}) $k
        $rows+=$row
        $rows | ConvertTo-Json -AsArray | Set-Content -LiteralPath (Join-Path $root 'samples.json') -Encoding utf8
        Write-Output ($row | ConvertTo-Json -Compress)
    }
}
