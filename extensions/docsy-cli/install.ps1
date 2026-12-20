param(
  [string]$BinDir = "$env:LOCALAPPDATA\Docsy\bin",
  [string]$SkillDir = ""
)

$ErrorActionPreference = "Stop"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$BinSrc = Join-Path $ScriptDir "docsy-cli.exe"

if (-not (Test-Path $BinSrc)) {
  Write-Error "docsy-cli.exe not found at $BinSrc"
}

New-Item -ItemType Directory -Force -Path $BinDir | Out-Null
$BinDst = Join-Path $BinDir "docsy-cli.exe"
Copy-Item -Force $BinSrc $BinDst
Write-Host "Installed binary -> $BinDst"

if ($SkillDir) {
  New-Item -ItemType Directory -Force -Path $SkillDir | Out-Null
  $SkillDst = Join-Path $SkillDir "SKILL.md"
  Copy-Item -Force (Join-Path $ScriptDir "SKILL.md") $SkillDst
  Write-Host "Installed skill  -> $SkillDst"
}

$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($null -eq $UserPath) { $UserPath = "" }
$PathParts = $UserPath -split ';' | Where-Object { $_ -ne "" }
if ($PathParts -notcontains $BinDir) {
  $NextPath = ($PathParts + $BinDir) -join ';'
  [Environment]::SetEnvironmentVariable("Path", $NextPath, "User")
  Write-Host "Added $BinDir to User PATH (restart terminal to take effect)."
}
