[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$ErrorActionPreference='SilentlyContinue'
$os=Get-CimInstance Win32_OperatingSystem
$board=Get-CimInstance Win32_BaseBoard | Select-Object -First 1
$p=Get-CimInstance Win32_PnPEntity -Filter "PNPClass='MEDIA' OR PNPClass='Monitor' OR PNPClass='AudioEndpoint' OR PNPClass='Mouse' OR PNPClass='Keyboard'" | Where-Object {$_.Present -and $_.Status -eq 'OK'}
function Names($class,$pattern='.') { ($p | Where-Object {$_.PNPClass -eq $class -and $_.PNPDeviceID -match $pattern} | Select-Object -ExpandProperty Name -Unique) -join ', ' }
# Match audio endpoints to the physical USB device by container, never by list order.
function Property($device,$key) {
 (Invoke-CimMethod -InputObject $device -MethodName GetDeviceProperties -Arguments @{devicePropertyKeys=[string[]]@($key)}).deviceProperties.Data
}
$audioModels=@{}
foreach($dev in $p | Where-Object {$_.PNPClass -eq 'MEDIA' -and $_.PNPDeviceID -like 'USB\*'}){
 $cid=Property $dev 'DEVPKEY_Device_ContainerId'
 $bus=Property $dev 'DEVPKEY_Device_BusReportedDeviceDesc'
 if($cid -and $bus -and $bus -notmatch '^(USB Audio Device|USB PnP Audio Device|USB Device)$'){$audioModels[$cid]=$bus}
}
foreach($dev in $p | Where-Object PNPClass -eq 'AudioEndpoint'){
 $cid=Property $dev 'DEVPKEY_Device_ContainerId'
 if($cid -and $audioModels[$cid] -and !$dev.Name.Contains($audioModels[$cid])){$dev.Name="$($dev.Name) · $($audioModels[$cid])"}
}
$drives=@{}
foreach($d in Get-CimInstance Win32_DiskDrive){
 foreach($part in Get-CimAssociatedInstance $d -Association Win32_DiskDriveToDiskPartition){
  foreach($v in Get-CimAssociatedInstance $part -Association Win32_LogicalDiskToPartition){$drives[$v.DeviceID]=$d.Model}
 }
}
$edidMap=@{}
$edid=(Get-CimInstance -Namespace root/wmi WmiMonitorID | Where-Object Active | ForEach-Object {
 $label=(-join ($_.UserFriendlyName | Where-Object {$_} | ForEach-Object {[char]$_})).Trim()
 if($label){$edidMap[$_.InstanceName.Split('\')[1].ToUpper()]=$label;$label}
} | Where-Object {$_}) -join ', '
$cards=@{}
Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0*' | ForEach-Object {
 if($_.DriverDesc -and $_.'HardwareInformation.qwMemorySize' -gt 0){$cards[$_.DriverDesc]=$_.'HardwareInformation.qwMemorySize'}
}
@{
 sensors=[bool](Get-CimInstance -Namespace root -ClassName __Namespace | Where-Object {$_.Name -in 'LibreHardwareMonitor','OpenHardwareMonitor'})
 edid=$edidMap
 cards=$cards
 physical=(Get-CimInstance Win32_PhysicalMemory | Measure-Object Capacity -Sum).Sum
 os=("$($os.Caption)" -replace '^Microsoft ','')
 ver=(Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion').DisplayVersion
 build=$os.BuildNumber
 board=("$($board.Manufacturer) $($board.Product)").Trim()
 drives=$drives
 monitor=$(if($edid){$edid}else{Names 'Monitor'})
 mouse=Names 'Mouse'
 keyboard=Names 'Keyboard'
 mic=Names 'AudioEndpoint' '\{0\.0\.1\.'
 audio=Names 'AudioEndpoint' '\{0\.0\.0\.'
} | ConvertTo-Json -Compress

