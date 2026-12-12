# 生成文章截图用的演示环境（合成数据，不含任何真实游戏文件）。
param([string]$Root = (Join-Path $PSScriptRoot '..\.work\demo'))
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath($Root)
Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue

function New-GameTree([string]$base, [bool]$fika, [bool]$headless) {
    foreach ($dir in @(
        "$base\EscapeFromTarkov_Data",
        "$base\BepInEx\plugins\spt",
        "$base\BepInEx\config",
        "$base\SPT_Runtime\user\mods",
        "$base\SPT_Runtime\user\configs",
        "$base\SPT_Runtime\user\logs"
    )) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }

    New-Item -ItemType File -Force -Path "$base\EscapeFromTarkov.exe" | Out-Null
    Set-Content -Path "$base\SPT_Runtime\SPT.Server.exe" -Value 'stub' -NoNewline
    Set-Content -Path "$base\SPT_Runtime\SPT.Launcher.exe" -Value 'stub' -NoNewline
    Set-Content -Path "$base\SPT_Runtime\SPT.Server.deps.json" -Value '{"libraries":{"SPT.Server/4.1.5":{"type":"package"}}}' -NoNewline
    Set-Content -Path "$base\SPT_Runtime\user\configs\http.json" -Value '{ "ip": "127.0.0.1", "port": 6969 }' -NoNewline

    # 服务端模组（含 package.json 与无 package.json 两种）
    foreach ($mod in @(
        @{ name = 'SAIN';        json = '{"name":"SAIN Server","version":"4.4.3","sptVersion":"~4.1.0","author":"Solarint"}' },
        @{ name = 'ServerValueModifier'; json = '{"name":"Server Value Modifier","version":"1.6.6","sptVersion":"4.1.x","author":"GhostFenixx"}' },
        @{ name = 'BigBrain';    json = '{"name":"BigBrain","version":"1.3.1","sptVersion":"~4.0.0","author":"DrakiaXYZ"}' }
    )) {
        $dir = Join-Path $base "SPT_Runtime\user\mods\$($mod.name)"
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        Set-Content -Path (Join-Path $dir 'package.json') -Value $mod.json -NoNewline
        Set-Content -Path (Join-Path $dir "$($mod.name).dll") -Value ('x' * 2048) -NoNewline
    }

    # 客户端插件
    foreach ($dll in @('SAIN.dll', 'AmandsGraphics.dll', 'Waypoints.dll', 'DrakiaXYZ-BigBrain.dll')) {
        Set-Content -Path (Join-Path $base "BepInEx\plugins\$dll") -Value ('x' * 4096) -NoNewline
    }
    Set-Content -Path "$base\BepInEx\config\BepInEx.cfg" -Value '[Logging]' -NoNewline

    # 服务端日志（用于演示"日志来源"的模组信息解析）
    $log = @(
        '[Info] Loading server mods...',
        '模组：SAIN 版本4.4.3 (GUID: me.sol.sain | targets SPT: ~4.0.0) 作者：Solarint 已加载',
        '模组：BigBrain 版本1.3.1 (GUID: com.drakia.bigbrain | targets SPT: ~4.0.0) 作者：DrakiaXYZ 已加载',
        '[Info] Server started, happy playing!'
    ) -join "`r`n"
    Set-Content -Path "$base\SPT_Runtime\user\logs\server.log" -Value $log -NoNewline

    if ($fika) {
        $dir = Join-Path $base 'SPT_Runtime\user\mods\fika-server'
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        Set-Content -Path (Join-Path $dir 'package.json') -Value '{"name":"Fika Server","version":"2.3.4","sptVersion":"~4.1.0","author":"Fika Team"}' -NoNewline
        Set-Content -Path (Join-Path $dir 'FikaServer.dll') -Value ('x' * 4096) -NoNewline
    }
    if ($headless) {
        New-Item -ItemType File -Force -Path "$base\FikaHeadlessManager.exe" | Out-Null
        $dir = Join-Path $base 'BepInEx\plugins\fika.headless'
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        Set-Content -Path (Join-Path $dir 'Fika.Headless.dll') -Value ('x' * 4096) -NoNewline
        Set-Content -Path "$base\BepInEx\LogOutput.log" -Value "[Info   :   BepInEx] BepInEx 5.4.23`r`n[Info   :Fika.Headless] Setting graphics and volume`r`n" -NoNewline
    }
}

New-GameTree (Join-Path $root 'game') $false $false
New-GameTree (Join-Path $root 'headless') $true $true

# 压缩包目录：两个待安装模组包
$dl = Join-Path $root 'downloads'
New-Item -ItemType Directory -Force -Path $dl | Out-Null
foreach ($mod in @(
    @{ name = 'Waypoints'; spt = '4.1.5'; server = '';          client = 'Waypoints' },
    @{ name = 'MoreBots';  spt = '4.1.5'; server = 'morebots';  client = 'MoreBots' }
)) {
    $src = Join-Path $root "pack\$($mod.name)"
    New-Item -ItemType Directory -Force -Path "$src\BepInEx\plugins\$($mod.client)" | Out-Null
    Set-Content -Path "$src\BepInEx\plugins\$($mod.client)\$($mod.client).dll" -Value ('x' * 8192) -NoNewline
    if ($mod.server) {
        New-Item -ItemType Directory -Force -Path "$src\SPT_Runtime\user\mods\$($mod.server)" | Out-Null
        Set-Content -Path "$src\SPT_Runtime\user\mods\$($mod.server)\package.json" -Value ('{"name":"' + $mod.name + '","version":"1.0.0","sptVersion":"' + $mod.spt + '"}') -NoNewline
    }
    Compress-Archive -Path $src -DestinationPath (Join-Path $dl "$($mod.name)-spt$($mod.spt).zip") -Force
    Remove-Item -Recurse -Force $src
}
Remove-Item -Recurse -Force (Join-Path $root 'pack') -ErrorAction SilentlyContinue

Write-Output "演示环境: $root"
Get-ChildItem $root | Select-Object Name
