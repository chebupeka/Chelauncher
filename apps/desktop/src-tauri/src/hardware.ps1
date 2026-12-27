# Run in Windows PowerShell, without elevation, for the current machine only.
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$cpu = @(Get-CimInstance Win32_Processor)
$os = Get-CimInstance Win32_OperatingSystem
$ram = (Get-CimInstance Win32_PhysicalMemory | Measure-Object -Property Capacity -Sum).Sum
$gpuClass = 'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}'
$cards = @(foreach ($adapter in Get-CimInstance Win32_VideoController) {
    $driver = (Get-ItemProperty -LiteralPath ('HKLM:\SYSTEM\CurrentControlSet\Enum\' + $adapter.PNPDeviceID) -Name Driver).Driver
    $vram = $null
    if ($driver -match '^\{4d36e968-e325-11ce-bfc1-08002be10318\}\\\d{4}$') {
        $key = Join-Path $gpuClass ($driver.Split('\')[-1])
        $bytes = (Get-ItemProperty -LiteralPath $key -Name 'HardwareInformation.qwMemorySize').'HardwareInformation.qwMemorySize'
        if ($bytes -is [byte[]] -and $bytes.Length -eq 8) { $bytes = [BitConverter]::ToUInt64($bytes,0) }
        if ($bytes -gt 0 -and $bytes -le 1TB) { $vram = [int64]($bytes / 1MB) }
    }
    # AdapterRAM is a 32 bit value and can wrap on GPUs with >4 GiB. Never
    # substitute shared system memory or present a truncated value as dedicated.
    [ordered]@{
        name = $adapter.Name
        vramMib = $vram
        width = $adapter.CurrentHorizontalResolution
        height = $adapter.CurrentVerticalResolution
        hz = if ($adapter.CurrentRefreshRate -gt 1 -and $adapter.CurrentRefreshRate -lt 2000) { $adapter.CurrentRefreshRate } else { $null }
    }
})
$battery = Get-CimInstance Win32_Battery | Select-Object -First 1
[ordered]@{
    cpu = ($cpu.Name -join ', ').Trim()
    cores = ($cpu | Measure-Object NumberOfCores -Sum).Sum -as [int]
    threads = ($cpu | Measure-Object NumberOfLogicalProcessors -Sum).Sum -as [int]
    installedMib = [int64]($ram/1MB)
    totalMib = [int64]($os.TotalVisibleMemorySize/1024)
    freeMib = [int64]($os.FreePhysicalMemory/1024)
    laptop = ($null -ne $battery)
    onBattery = ($battery.BatteryStatus -eq 1)
    gpus = $cards
} | ConvertTo-Json -Depth 3 -Compress
