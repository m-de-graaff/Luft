<#
.SYNOPSIS
Builds Luft as it was at a git ref and prints the path of the binary.

.DESCRIPTION
Checks the ref out into a temporary worktree, builds it in release mode, and
copies the binary to target\match\<short sha>.exe. A binary that already
exists is reused. The working tree you are in is not touched.

.EXAMPLE
./scripts/build-ref.ps1 main
#>
param(
    [Parameter(Mandatory)][string]$Ref
)
$ErrorActionPreference = 'Stop'

$root = (git rev-parse --show-toplevel).Trim()
$sha = (git rev-parse --short=10 "$Ref^{commit}" 2>$null)
if ($LASTEXITCODE -ne 0 -or -not $sha) { throw "Unknown git ref '$Ref'." }
$sha = $sha.Trim()

$out = Join-Path $root "target/match/$sha.exe"
if (Test-Path $out) { return $out }

$tree = Join-Path ([IO.Path]::GetTempPath()) "luft-build-$sha"
$buildDir = Join-Path $root 'target/match-build'
git worktree add --detach $tree $sha 2>$null | Out-Null
if ($LASTEXITCODE -ne 0) { throw "Could not create a worktree for $sha." }
try {
    cargo build --release --quiet --manifest-path (Join-Path $tree 'Cargo.toml') --target-dir $buildDir
    if ($LASTEXITCODE -ne 0) { throw "Build of $sha failed." }
    New-Item -ItemType Directory -Force (Split-Path $out) | Out-Null
    Copy-Item (Join-Path $buildDir 'release/luft.exe') $out
}
finally {
    git worktree remove --force $tree 2>$null | Out-Null
}
return $out
