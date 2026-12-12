# 生成 smoke-flows.js 使用的合成 SPT 目录与模组压缩包。
# 只操作 .work\smoke 下的临时文件，不接触真实游戏目录。
param([string]$Root = (Join-Path $PSScriptRoot '..\.work\smoke'))
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath($Root)
Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue

$game = Join-Path $root 'game'
foreach ($dir in @(
    "$game\EscapeFromTarkov_Data",
    "$game\BepInEx\plugins",
    "$game\SPT_Runtime\user\mods\testmod"
)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }

New-Item -ItemType File -Force -Path "$game\EscapeFromTarkov.exe" | Out-Null
Set-Content -Path "$game\BepInEx\plugins\SmokePlugin.dll" -Value 'stub' -NoNewline
Set-Content -Path "$game\SPT_Runtime\SPT.Server.exe" -Value 'stub' -NoNewline
Set-Content -Path "$game\SPT_Runtime\SPT.Launcher.exe" -Value 'stub' -NoNewline
Set-Content -Path "$game\SPT_Runtime\SPT.Server.deps.json" -Value '{"libraries":{"SPT.Server/4.1.5":{"type":"package"}}}' -NoNewline
Set-Content -Path "$game\SPT_Runtime\user\mods\testmod\package.json" -Value '{"name":"TestMod","version":"1.0.0","sptVersion":"~4.1.0"}' -NoNewline

$src = Join-Path $root 'src\SmokeMod'
New-Item -ItemType Directory -Force -Path "$src\BepInEx\plugins\SmokeMod","$src\SPT_Runtime\user\mods\smoke-server" | Out-Null
Set-Content -Path "$src\BepInEx\plugins\SmokeMod\SmokeMod.dll" -Value 'stub' -NoNewline
Set-Content -Path "$src\SPT_Runtime\user\mods\smoke-server\package.json" -Value '{"name":"Smoke Server","version":"2.0.0","sptVersion":"4.1.x"}' -NoNewline
Compress-Archive -Path $src -DestinationPath (Join-Path $root 'SmokeMod-spt4.1.5.zip') -Force

Write-Output "夹具已生成: $root"
Write-Output "游戏目录: $game"
Write-Output "压缩包:   $(Join-Path $root 'SmokeMod-spt4.1.5.zip')"
Write-Output "运行测试前把压缩包复制到应用数据目录的 downloads 下（默认与可执行文件同级）。"
