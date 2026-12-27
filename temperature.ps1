$ErrorActionPreference='SilentlyContinue'
$ns=Get-CimInstance -Namespace root -ClassName __Namespace | Where-Object {$_.Name -in 'LibreHardwareMonitor','OpenHardwareMonitor'} | Select-Object -First 1 -ExpandProperty Name
if(!$ns){exit}
$ns="root\$ns"
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
[Console]::WriteLine('ready')
while($null -ne [Console]::ReadLine()){
 $s=Get-CimInstance -Namespace $ns -ClassName Sensor -Filter "SensorType='Temperature'"
 $cpu=$s | Where-Object {$_.Parent -match '/(intelcpu|amdcpu|cpu)/0$' -and $_.Name -match 'CPU Package|Tctl|Tdie|Core \(Tctl|CPU Core #|CPU Cores|Core Average'} | Sort-Object @{Expression={$_.Name -notmatch 'Package|Tctl|Tdie'}} ,@{Expression='Value';Descending=$true} | Select-Object -First 1
 $gpu=$s | Where-Object {$_.Name -eq 'GPU Core'} | Select-Object -First 1
 $name=if($gpu){(Get-CimInstance -Namespace $ns -ClassName Hardware | Where-Object Identifier -eq $gpu.Parent).Name}
 [Console]::WriteLine((@{cpu=$cpu.Value;gpu=$gpu.Value;name=$name}|ConvertTo-Json -Compress))
}
