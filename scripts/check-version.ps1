<#
.SYNOPSIS
  核对各处版本号是否与 src-tauri/tauri.conf.json 一致，一致时输出版本号，否则列出全部不一致的地方。
  PR 检查、云端发布和 package-release.ps1 共用。
#>
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
function Read-Text([string]$file) { [IO.File]::ReadAllText((Join-Path $repo $file)) }

$version = (Read-Text 'src-tauri/tauri.conf.json' | ConvertFrom-Json).version
# 文件 → 匹配版本号的正则。文件里所有匹配到的版本号都必须一致
$checks = [ordered]@{
  'package.json'                   = '"version":\s*"([^"]+)"'
  'package-lock.json'              = '"name":\s*"spt-mod-manager",\s*"version":\s*"([^"]+)"'
  'src-tauri/Cargo.toml'           = '(?m)^version\s*=\s*"([^"]+)"'
  'src-tauri/Cargo.lock'           = 'name = "spt-mod-manager"\s+version = "([^"]+)"'
  'src-tauri/src/util.rs'          = 'APP_VERSION:\s*&str\s*=\s*"([^"]+)"'
  'public/index.html'              = '\?v=([\d.]+)"'
  'README.md'                      = '(?:releases/download/v|SPTModManager-|\| v)(\d+\.\d+\.\d+)'
  'docs/QuickStart-zh-CN.txt'      = 'SPT 模组管理器 v(\d+\.\d+\.\d+)'
  'packaging/portable/使用说明.txt' = '(?:SPT 模组管理器 |【)v(\d+\.\d+\.\d+)'
}
$problems = @()
foreach ($file in $checks.Keys) {
  $found = @([regex]::Matches((Read-Text $file), $checks[$file]) | ForEach-Object { $_.Groups[1].Value } | Select-Object -Unique)
  if ($found.Count -eq 0) { $problems += "$file 里找不到版本号" }
  foreach ($other in $found) { if ($other -ne $version) { $problems += "$file 里是 $other" } }
}
if (-not (Test-Path -LiteralPath (Join-Path $repo "docs/changelog/v$version.md"))) { $problems += "缺少更新日志 docs/changelog/v$version.md" }
if ($problems.Count -gt 0) { throw "版本号不一致，tauri.conf.json 为 ${version}：`n  $($problems -join "`n  ")" }
$version
