<#
.SYNOPSIS
  把最新发布的版本拉回本地：更新代码，下载 GitHub Release 的附件到 dist\，核对校验值后解压便携版。
  需要已登录的 GitHub CLI（gh auth login）。便携版文件夹已存在时只替换程序，不动其中的 data。

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\pull-release.ps1
  powershell -ExecutionPolicy Bypass -File scripts\pull-release.ps1 -Tag v2.17.0
#>
[CmdletBinding()]
param(
  # 要下载的版本，默认为 main 当前的版本
  [string]$Tag,
  # 输出目录（相对仓库根目录或绝对路径）
  [string]$OutDir = 'dist'
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

# ---- 1. 更新代码 ----
if ((git branch --show-current) -eq 'main') {
  git pull --ff-only
  if ($LASTEXITCODE -ne 0) { throw '更新代码失败，请先处理本地改动' }
} else {
  Write-Host '当前不在 main 分支，跳过代码更新'
}

# ---- 2. 下载并核对 ----
if (-not $Tag) { $Tag = 'v' + (Get-Content -Raw -Encoding UTF8 'src-tauri/tauri.conf.json' | ConvertFrom-Json).version }
$published = @(gh release list --limit 100 --exclude-drafts --json tagName --jq '.[].tagName')
if ($LASTEXITCODE -ne 0) { throw '读取 Release 列表失败，请检查网络，或先运行 gh auth login' }
if ($published -notcontains $Tag) { throw "$Tag 还没有发布。云端可能还在编译（约 15 分钟），可在仓库的 Actions 页查看进度" }

$temp = Join-Path ([IO.Path]::GetTempPath()) ('spt-release-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temp | Out-Null
try {
  gh release download $Tag --dir $temp
  if ($LASTEXITCODE -ne 0) { throw "下载 $Tag 失败" }
  $sums = @(Get-Content -Encoding UTF8 (Join-Path $temp 'SHA256SUMS.txt') | Where-Object { $_.Trim() })
  if ($sums.Count -eq 0) { throw 'SHA256SUMS.txt 是空的' }
  foreach ($line in $sums) {
    $expected, $name = $line -split '\s+', 2
    $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $temp $name)).Hash
    if ($actual -ne $expected) { throw "校验失败：$name 与 SHA256SUMS.txt 不一致，没有改动 $OutDir" }
  }

  # ---- 3. 放进输出目录 ----
  $out = if ([IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $repo $OutDir }
  New-Item -ItemType Directory -Force -Path $out | Out-Null
  $files = @(Get-ChildItem -LiteralPath $temp -File)
  $zip = $files | Where-Object { $_.Name -like '*-portable.zip' } | Select-Object -First 1
  if (-not $zip) { throw "$Tag 没有便携版压缩包" }

  Add-Type -AssemblyName System.IO.Compression.FileSystem
  $stage = Join-Path $temp 'portable'
  [IO.Compression.ZipFile]::ExtractToDirectory($zip.FullName, $stage)
  $folder = Get-ChildItem -LiteralPath $stage -Directory | Select-Object -First 1
  $target = Join-Path $out $folder.Name
  if (Test-Path -LiteralPath $target) {
    $items = @(Get-ChildItem -LiteralPath $folder.FullName -Force | Where-Object { $_.Name -ne 'data' })
    try { $items | ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $target -Recurse -Force } }
    catch { throw "无法更新 ${target}：$($_.Exception.Message.TrimEnd('。'))。请先退出管理器再试" }
  } else {
    Copy-Item -LiteralPath $folder.FullName -Destination $out -Recurse
  }
  $files | ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $out -Force }
} finally {
  Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host ''
Write-Host "$Tag 已拉回本地，校验一致：$out"
Write-Host "便携版：$target"
Write-Host '要沿用旧便携版的配置和安装记录，请退出管理器后把旧文件夹里的 data 复制过来'
