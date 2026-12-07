<#
.SYNOPSIS
Plays a match between two Luft binaries with fastchess and reports Elo with error bars.

.DESCRIPTION
Each opening is played twice with colours swapped. Without -Games the match is
an SPRT between -Elo0 and -Elo1 and stops as soon as either is accepted (or
after -MaxGames). With -Games it plays exactly that many games. fastchess
prints the Elo difference, its error bars and the pentanomial counts as it
goes; the games are saved to target\match\<time>.pgn.

UCI options are passed as Name=Value, for example -BaseOptions NullMove=false.

.EXAMPLE
./scripts/match.ps1 -New target/release/luft.exe -Base target/release/luft.exe -BaseOptions Lmr=false

.EXAMPLE
./scripts/match.ps1 -New target/release/luft.exe -Base target/release/luft.exe -BaseOptions Random=true -Games 200
#>
param(
    [Parameter(Mandatory)][string]$New,
    [Parameter(Mandatory)][string]$Base,
    [string[]]$NewOptions = @(),
    [string[]]$BaseOptions = @(),
    [string]$Tc = '10+0.1',
    [int]$Concurrency = 14,
    [int]$Games = 0,
    [double]$Elo0 = 0,
    [double]$Elo1 = 10,
    [int]$MaxGames = 40000,
    [string]$Book = $env:LUFT_BOOK,
    [string]$Fastchess = $(if ($env:LUFT_FASTCHESS) { $env:LUFT_FASTCHESS } else { 'fastchess' }),
    [switch]$DryRun
)
$ErrorActionPreference = 'Stop'

if (-not $Book) { throw 'No opening book: pass -Book or set LUFT_BOOK.' }
if ($Games % 2 -ne 0) { throw '-Games must be even: every opening is played twice.' }
$format = switch ([IO.Path]::GetExtension($Book).ToLowerInvariant()) {
    '.epd' { 'epd' }
    '.pgn' { 'pgn' }
    default { throw "Opening book must be .epd or .pgn, got '$Book'." }
}
$rounds = if ($Games -gt 0) { $Games / 2 } else { [int][math]::Ceiling($MaxGames / 2) }

$root = (git rev-parse --show-toplevel).Trim()
$pgn = Join-Path $root ("target/match/{0:yyyyMMdd-HHmmss}.pgn" -f (Get-Date))

$arguments = @('-engine', "cmd=$New", 'name=new') + ($NewOptions | ForEach-Object { "option.$_" })
$arguments += @('-engine', "cmd=$Base", 'name=base') + ($BaseOptions | ForEach-Object { "option.$_" })
$arguments += @('-each', 'proto=uci', "tc=$Tc", 'option.Hash=16')
$arguments += @('-openings', "file=$Book", "format=$format", 'order=random')
$arguments += @('-repeat', '-games', '2', '-rounds', "$rounds", '-concurrency', "$Concurrency")
$arguments += @('-recover', '-ratinginterval', '50', '-pgnout', "file=$pgn")
if ($Games -eq 0) {
    $arguments += @('-sprt', "elo0=$Elo0", "elo1=$Elo1", 'alpha=0.05', 'beta=0.05')
}

if ($DryRun) {
    return "$Fastchess $($arguments -join ' ')"
}

foreach ($path in @($New, $Base, $Book)) {
    if (-not (Test-Path $path)) { throw "Not found: $path" }
}
if (-not (Get-Command $Fastchess -ErrorAction SilentlyContinue)) {
    throw "fastchess not found: pass -Fastchess or set LUFT_FASTCHESS."
}
New-Item -ItemType Directory -Force (Split-Path $pgn) | Out-Null
& $Fastchess @arguments
if ($LASTEXITCODE -ne 0) { throw "fastchess exited with code $LASTEXITCODE." }
