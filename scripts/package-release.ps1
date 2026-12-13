<#
.SYNOPSIS
  构建并组装发布文件：安装版 EXE、便携版 ZIP、SHA256SUMS.txt、QuickStart-zh-CN.txt。
  本地和 GitHub Actions（.github/workflows/release.yml）共用这一个脚本，保证两边产物一致。

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\package-release.ps1
  powershell -ExecutionPolicy Bypass -File scripts\package-release.ps1 -SkipBuild -OutDir dist
#>
[CmdletBinding()]
param(
  # 输出目录（相对仓库根目录或绝对路径）
  [string]$OutDir = 'dist',
  # 跳过 npm run build，直接用已有的 release 构建产物组装
  [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

# ---- 1. 版本号：四处必须一致 ----
$version = (Get-Content -Raw -Encoding UTF8 'src-tauri/tauri.conf.json' | ConvertFrom-Json).version
$checks = @{
  'package.json'          = (Get-Content -Raw -Encoding UTF8 'package.json' | ConvertFrom-Json).version
  'src-tauri/Cargo.toml'  = ([regex]::Match((Get-Content -Raw -Encoding UTF8 'src-tauri/Cargo.toml'), '(?m)^version\s*=\s*"([^"]+)"')).Groups[1].Value
  'src-tauri/src/util.rs' = ([regex]::Match((Get-Content -Raw -Encoding UTF8 'src-tauri/src/util.rs'), 'APP_VERSION:\s*&str\s*=\s*"([^"]+)"')).Groups[1].Value
}
foreach ($file in $checks.Keys) {
  if ($checks[$file] -ne $version) {
    throw "版本号不一致：tauri.conf.json 为 $version，$file 为 $($checks[$file])"
  }
}
Write-Host "版本 $version"

# ---- 2. 构建 ----
if (-not $SkipBuild) {
  npm run build -- --bundles nsis
  if ($LASTEXITCODE -ne 0) { throw "npm run build 失败（退出码 $LASTEXITCODE）" }
}
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $repo 'src-tauri/target' }
$exe = Join-Path $target 'release/spt-mod-manager.exe'
$setup = Join-Path $target "release/bundle/nsis/SPT Mod Manager_${version}_x64-setup.exe"
foreach ($f in @($exe, $setup)) {
  if (-not (Test-Path -LiteralPath $f)) { throw "找不到构建产物：$f" }
}

# ---- 3. 输出目录 ----
$out = if ([IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $repo $OutDir }
New-Item -ItemType Directory -Force -Path $out | Out-Null
$setupName = "SPTModManager-$version-windows-x64-setup.exe"
$zipName = "SPTModManager-$version-windows-x64-portable.zip"
Copy-Item -LiteralPath $setup -Destination (Join-Path $out $setupName) -Force

# ---- 4. 便携版 ZIP ----
# 逐项 CreateEntry 写入，条目名统一用 '/'；不用 Compress-Archive（PS 5.1 会写出反斜杠路径）。
$folder = "SPT模组管理器-$version-便携版"
$stage = Join-Path ([IO.Path]::GetTempPath()) ("spt-portable-" + [guid]::NewGuid().ToString('N'))
$root = Join-Path $stage $folder
try {
  New-Item -ItemType Directory -Force -Path $root | Out-Null
  Copy-Item -Path (Join-Path $repo 'packaging/portable/*') -Destination $root -Recurse -Force
  foreach ($d in 'forge-cache', 'library', 'manifests', 'temp') {
    New-Item -ItemType Directory -Force -Path (Join-Path $root "data/$d") | Out-Null
  }
  Copy-Item -LiteralPath $exe -Destination (Join-Path $root 'SPT模组管理器.exe') -Force

  Add-Type -AssemblyName System.IO.Compression
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  $zipPath = Join-Path $out $zipName
  if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
  $stream = [IO.File]::Open($zipPath, [IO.FileMode]::CreateNew)
  $zip = New-Object IO.Compression.ZipArchive($stream, [IO.Compression.ZipArchiveMode]::Create, $false, [Text.Encoding]::UTF8)
  try {
    $items = Get-ChildItem -LiteralPath $root -Recurse -Force | Sort-Object FullName
    $zip.CreateEntry("$folder/") | Out-Null
    foreach ($item in $items) {
      $rel = $folder + '/' + $item.FullName.Substring($root.Length + 1).Replace('\', '/')
      if ($item.PSIsContainer) {
        $zip.CreateEntry("$rel/") | Out-Null   # 保留 data 下的空目录
      } else {
        $entry = $zip.CreateEntry($rel, [IO.Compression.CompressionLevel]::Optimal)
        $entry.LastWriteTime = $item.LastWriteTime
        $dst = $entry.Open()
        try {
          $src = [IO.File]::OpenRead($item.FullName)
          try { $src.CopyTo($dst) } finally { $src.Dispose() }
        } finally { $dst.Dispose() }
      }
    }
  } finally {
    $zip.Dispose()
    $stream.Dispose()
  }
} finally {
  Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
}

# ---- 5. 快速入门与校验文件 ----
Copy-Item -LiteralPath (Join-Path $repo 'docs/QuickStart-zh-CN.txt') -Destination (Join-Path $out 'QuickStart-zh-CN.txt') -Force
$lines = foreach ($name in @($setupName, $zipName)) {
  $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $out $name)).Hash.ToLowerInvariant()
  "$hash  $name"
}
[IO.File]::WriteAllText((Join-Path $out 'SHA256SUMS.txt'), (($lines -join "`n") + "`n"), (New-Object Text.UTF8Encoding($false)))

Write-Host ''
Write-Host "发布文件已生成：$out"
foreach ($name in @($setupName, $zipName, 'SHA256SUMS.txt', 'QuickStart-zh-CN.txt')) {
  $len = (Get-Item -LiteralPath (Join-Path $out $name)).Length
  Write-Host ("  {0,-48} {1,12:N0} 字节" -f $name, $len)
}
