# Publishes the version in Cargo.toml as a GitHub release, which the installed apps pick up
# (they look once a day, or from the tray's "Buscar actualizaciones").
#   1. bump `version` in Cargo.toml and commit
#   2. .\scripts\publish-release.ps1 -Notes "Qué cambió"
# Needs: gh (logged in), a clean working tree pushed to GitHub.
param([Parameter(Mandatory)][string]$Notes)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Set-Location $root

$ver = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
$tag = "v$ver"
if (git status --porcelain) { throw "uncommitted changes: commit them first" }
# (PowerShell 5.1 turns a native command's stderr into an error under 'Stop')
$ErrorActionPreference = 'Continue'
gh release view $tag *> $null
$exists = $LASTEXITCODE -eq 0
$ErrorActionPreference = 'Stop'
if ($exists) { throw "release $tag already exists: bump the version in Cargo.toml" }

# the installer, built (and checked for personal paths) the usual way
& (Join-Path $PSScriptRoot 'build-installer.ps1')
$setup = Join-Path $root "dist\YTMusic-Setup-$ver.exe"
if (-not (Test-Path $setup)) { throw "build-installer.ps1 didn't produce $setup" }

$ErrorActionPreference = 'Continue'   # git/gh write progress to stderr
git push origin HEAD
if ($LASTEXITCODE) { throw "git push failed" }
gh release create $tag $setup --title "YT Music $ver" --notes $Notes
if ($LASTEXITCODE) { throw "gh release create failed" }

# the app refuses an installer whose SHA-256 GitHub doesn't report: check it's there
$digest = gh release view $tag --json assets --jq '.assets[0].digest'
$local = 'sha256:' + (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
if ($digest -ne $local) { Write-Warning "GitHub's digest '$digest' doesn't match the local file's '$local'" }
else { "published $tag, digest $digest" }
