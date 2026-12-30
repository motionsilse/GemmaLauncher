# Invoke with the isolated desktop harness, never against a user's running app.
param([Parameter(Mandatory)][string]$Executable,[switch]$Isolated)
$ErrorActionPreference='Stop'
if(!$Isolated) {
    if(Get-Process -Name 'CatLoader*','cat-loader' -ErrorAction SilentlyContinue){throw 'A loader is already running'}
    $program=(Resolve-Path -LiteralPath $Executable).Path
    $output=[IO.Directory]::CreateDirectory((Join-Path $PSScriptRoot '..\artifacts\hub-smoke')).FullName
    & "$PSScriptRoot\..\scripts\run-isolated-ui-tests.ps1" -Executable (Get-Command pwsh).Source -Arguments ('-NoLogo -NoProfile -NonInteractive -File "' + $PSCommandPath + '" -Isolated -Executable "'+$program+'"') -LogPath (Join-Path $output 'add-gguf.log') -TimeoutSeconds 50
    return
}
$output=[IO.Directory]::CreateDirectory((Join-Path $PSScriptRoot '..\artifacts\hub-smoke\profile')).FullName
[Console]::OutputEncoding=[Text.Encoding]::UTF8
Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class ModelImportSmoke {
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr w,int id);
    [DllImport("user32.dll")] public static extern IntPtr SendDlgItemMessage(IntPtr w,int id,uint m,int wp,int lp);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern int GetDlgItemText(IntPtr w,int id,System.Text.StringBuilder text,int len);

    [StructLayout(LayoutKind.Sequential)] public struct Rect {public int left,top,right,bottom;}
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr hwnd, uint msg, int w, int l);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string cls, string name);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr hwnd, uint msg, int w, int l);
    [DllImport("user32.dll")] public static extern int GetMenuItemCount(IntPtr menu);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr context);
}
"@
$null=[ModelImportSmoke]::SetProcessDpiAwarenessContext([IntPtr](-4))
$path=Join-Path $output 'preferences.json'
[IO.File]::WriteAllText($path,'{"quit_on_close":true,"language":"ko"}')
$start=[Diagnostics.ProcessStartInfo]::new($Executable)
$start.UseShellExecute=$false
$start.ArgumentList.Add('--data-dir')
$start.ArgumentList.Add($output)
$proc=[Diagnostics.Process]::Start($start)
try {
    $null=$proc.WaitForInputIdle(4000)
    $proc.Refresh()
    $win=$proc.MainWindowHandle
    if($win -eq 0){throw 'No window'}
    $rc=New-Object 'ModelImportSmoke+Rect'
    $null=[ModelImportSmoke]::GetClientRect($win,[ref]$rc)
    $scale=[ModelImportSmoke]::GetDpiForWindow($win)/96
    $xy=(($rc.bottom-[int]($scale*70)) -shl 16) + [int]($scale*86)
    Start-Sleep -Milliseconds 200
    $null=[ModelImportSmoke]::PostMessage($win,513,1,$xy)
    $null=[ModelImportSmoke]::PostMessage($win,514,0,$xy)
    for($i=0;$i -lt 40;$i++) {
        Start-Sleep -Milliseconds 30
        $popup=[ModelImportSmoke]::FindWindow('#32768',$null)
        if($popup -ne 0){break}
    }
    if($popup -eq 0){throw 'No popup on isolated desktop'}
    $menu=[ModelImportSmoke]::SendMessage($popup,0x1e1,0,0)
    $count=[ModelImportSmoke]::GetMenuItemCount($menu)
    Write-Output "Add menu count $count"
    if($count -ne 2){throw "Add menu"}
    foreach ($key in 40,40,13){$null=[ModelImportSmoke]::PostMessage($popup,256,$key,1);Start-Sleep -Milliseconds 100}
    Start-Sleep -Milliseconds 260
    $dlg=[ModelImportSmoke]::FindWindow('#32770','Hugging Face')
    if($dlg -eq 0){throw 'Hugging Face dialog missing'}
    $url='https://huggingface.co/pfnet/plamo-3-translate-2b-GGUF'
    $edit=[ModelImportSmoke]::GetDlgItem($dlg,11)
    if(!$edit){throw "Missing address box"}
    foreach ($ch in $url.ToCharArray()) { $null=[ModelImportSmoke]::SendMessage($edit,258,[int]$ch,1) }
    $length=[ModelImportSmoke]::SendMessage($edit,14,0,0)
    if($length.ToInt32() -ne $url.Length){throw "Repository input failed"}
    $null=[ModelImportSmoke]::PostMessage($dlg,273,12,0)
    for($i=0;$i -lt 130;$i++) {
        Start-Sleep -Milliseconds 100
        $n=[ModelImportSmoke]::SendDlgItemMessage($dlg,14,0x18b,0,0)
        if($n.ToInt32() -gt 0){break}
    }
    $txt=[Text.StringBuilder]::new(256)
    $null=[ModelImportSmoke]::GetDlgItemText($dlg,13,$txt,256)
    Write-Output "file list count $n, status $txt"
    if($n.ToInt32() -lt 1){throw 'No GGUF entries'}
    $null=[ModelImportSmoke]::PostMessage($dlg,273,1,0)
    for($i=0;$i -lt 100;$i++) {
        Start-Sleep -Milliseconds 100
        $saved=Get-Content -LiteralPath $path -Raw|ConvertFrom-Json
        if($saved.last -like 'hf-*'){break}
    }
    if($saved.last -notlike 'hf-*'){throw 'Not registered'}
    Write-Output "$($saved.last) $($saved.remote[0].path)"
    if($saved.disable_llama_update -or !$saved.auto_update){throw 'Both updates should default to on'}
    $settings=([int]($scale*32) -shl 16) + $rc.right - [int]($scale*220)
    $step=[Math]::Clamp([int][Math]::Floor(($rc.bottom/$scale-256)/6),54,76)
    $toggle=([int]($scale*(167+$step*4.5)) -shl 16) + [int]($rc.right/2)
    foreach ($point in @($settings,$toggle,$toggle)) {
        $null=[ModelImportSmoke]::PostMessage($win,513,1,$point)
        $null=[ModelImportSmoke]::PostMessage($win,514,0,$point)
        Start-Sleep -Milliseconds 280
        if($point -eq $toggle) {
            $prev=$saved.disable_llama_update
            $saved=Get-Content -LiteralPath $path -Raw | ConvertFrom-Json
            if($saved.disable_llama_update -eq $prev -or !$saved.auto_update){throw 'Independent update switch failed'}
            Write-Output "Vulkan auto-update enabled = $(!$saved.disable_llama_update)"
        }
    }
    $appToggle=([int]($scale*(167+$step*3.5)) -shl 16) + [int]($rc.right/2)
    foreach ($expected in @($false,$true)) {
        $null=[ModelImportSmoke]::PostMessage($win,513,1,$appToggle)
        $null=[ModelImportSmoke]::PostMessage($win,514,0,$appToggle)
        Start-Sleep -Milliseconds 280
        $saved=Get-Content -LiteralPath $path -Raw | ConvertFrom-Json
        if($saved.auto_update -ne $expected -or $saved.disable_llama_update){throw 'App update switch failed'}
        Write-Output "Cat Loader auto-update enabled = $($saved.auto_update)"
    }
} finally {
    if($dlg){$null=[ModelImportSmoke]::PostMessage($dlg,16,0,0);Start-Sleep -Milliseconds 150}
    if(!$proc.HasExited) {
        $null=[ModelImportSmoke]::PostMessage($win,256,27,0)
        $null=[ModelImportSmoke]::PostMessage($win,16,0,0)
        if(!$proc.WaitForExit(3500)){throw "Test window did not close"}
    }
    $proc.Dispose()
}
