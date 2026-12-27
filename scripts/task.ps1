param([string]$Action)
$ErrorActionPreference='Stop'
$me=[Security.Principal.WindowsIdentity]::GetCurrent()
$name="CodexFast-$($me.User.Value)"
if($Action -eq 'auto-on'){
    $exe=Join-Path $PSScriptRoot 'bin\codex-fast.exe'
    $shell="$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe"
    $arguments='-WindowStyle Hidden -NonInteractive -NoProfile -Command "& .\bin\codex-fast.exe --fast-auto; exit $LASTEXITCODE"'
    $act=New-ScheduledTaskAction -Execute $shell -Argument $arguments -WorkingDirectory $PSScriptRoot
    $when=New-ScheduledTaskTrigger -Daily -At '04:20'
    $principal=New-ScheduledTaskPrincipal -UserId $me.Name -LogonType Interactive -RunLevel Limited
    $opts=New-ScheduledTaskSettingsSet -StartWhenAvailable -MultipleInstances IgnoreNew -ExecutionTimeLimit (New-TimeSpan -Hours 5) -Priority 7 -DontStopIfGoingOnBatteries
    Register-ScheduledTask -TaskName $name -Action $act -Trigger $when -Principal $principal -Settings $opts -Force | Out-Null
}elseif($Action -eq 'auto-off'){
    if(Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue){Unregister-ScheduledTask -TaskName $name -Confirm:$false}
}
$t=Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue
if($t){
    $info=Get-ScheduledTaskInfo -TaskName $name
    "Scheduled: $($t.State), $($t.Principal.RunLevel), next $($info.NextRunTime), last result $($info.LastTaskResult)"
}else{'Scheduled: off'}
