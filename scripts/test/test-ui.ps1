param([Parameter(Mandatory)][string]$Executable,
  [ValidateSet('battery','settings','tray','compact','navigation','charging','updates','notification')][string[]]$Pages=@('battery','settings','tray','compact','navigation','charging','updates','notification'))
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot '../lib/Common.ps1')
foreach($theme in @('light','dark')){
  foreach($page in $Pages){
    $scenarios = if ($page -ne 'notification') {
        @{}
    } elseif ($theme -eq 'light') {
        @{ Position = 'bottom-left'; Transparency = 20 }
    } else {
        @{ Position = 'top-right'; Transparency = 50 }
        @{ Position = 'bottom-right'; Transparency = 20 }
        @{ Position = 'top-left'; Transparency = 0 }
        @{ Position = 'bottom-left'; Transparency = 20 }
        @{ Position = 'top-right'; Transparency = 100 }
    }
    foreach($scenario in $scenarios){
    $position = $scenario.Position
    $mode=if($page -eq 'navigation'){'--smoke-navigation'}elseif($page -eq 'charging'){'--smoke-charging'}elseif($page -eq 'compact'){'--smoke-compact'}elseif($page -eq 'updates'){'--smoke-updates'}else{'--smoke-test'}
    $launchPage=if($page -eq 'navigation'){'tray'}elseif($page -eq 'charging'){'battery'}elseif($page -eq 'updates'){'settings'}else{$page}
    $notificationTitle='PowerDock 提醒测试'
    $notificationBody='Mouse · 15% / 设备低电量。请连接充电。'
    if($page -eq 'notification' -and $position -eq 'bottom-right'){
        $notificationTitle='PowerDock · 多设备低电量提醒 / Low battery'
        $notificationBody='Long Device Name · 15%。请连接充电。Very Long Wireless Headphones Name · 10%. Connect your devices to power. 长设备名称和中英文文案应自动换行。'
    }
    if ($scenario.Transparency -eq 100) {
        $notificationTitle = 'PowerDock · 全透明背景测试'
    }
    $launchArguments=if($page -eq 'notification'){@('--notification','--smoke-test','--title',$notificationTitle,'--body',$notificationBody)}else{@('--preview',$mode,'--theme',$theme,'--page',$launchPage)}
    if($page -eq 'notification'){
        $launchArguments+=@('--position',$position,'--transparency',[string]$scenario.Transparency)
    }
    if($page -eq 'notification' -and ($position -eq 'bottom-right' -or $scenario.Transparency -eq 100)){
        $pixels = [byte[]]::new(64 * 64 * 4)
        for ($offset = 0; $offset -lt $pixels.Length; $offset += 4) {
            $pixels[$offset + 2] = 255
            $pixels[$offset + 3] = 255
        }
        $launchArguments += @('--device-icon', [Convert]::ToBase64String($pixels), '--device-type', 'Mouse')
        if($scenario.Transparency -eq 100){$launchArguments += '--numbered-device-icon'}
    }
    if($page -eq 'notification' -and $theme -eq 'light'){$launchArguments+=@('--reduce-motion','--primary-monitor')}
    $command=Invoke-NativeCommand -FilePath ([IO.Path]::GetFullPath($Executable)) -Arguments $launchArguments -TimeoutSeconds 15 -Name "WinUI $theme $page"
    $output=$command.Output
    if($page -eq 'notification'){Write-Output ($output.Trim())}
    if($output -notmatch 'WinUI (startup|navigation|charging|compact|updates|notification) passed'){throw "WinUI $theme $page startup failed: $output $($command.Error)"}
    if($page -eq 'compact'){
        $lightweight=Invoke-NativeCommand -FilePath ([IO.Path]::GetFullPath($Executable)) -Arguments @('--preview','--smoke-test','--theme',$theme,'--page','compact') -TimeoutSeconds 15 -Name "WinUI $theme lightweight compact"
        if($lightweight.Output -notmatch 'WinUI compact lightweight passed'){throw "WinUI $theme lightweight compact failed: $($lightweight.Output) $($lightweight.Error)"}
    }
    if($page -eq 'notification' -and $scenario.Transparency -eq 100 -and $output -notmatch 'Numbered icon backing: alpha=255'){
        throw 'Fully transparent notification lost the numbered icon backing.'
    }
    if($page -eq 'notification' -and $position -eq 'bottom-right'){
        if($output -notmatch 'Notification layout: [\d.]+ x ([\d.]+)' -or [double]$Matches[1] -le 80){
            throw 'Long notification did not expand its compact layout.'
        }
    }
    }
  }
}
Write-Output "Native WinUI light/dark scenarios passed: $($Pages -join ', ')."
