# Sentier : archives de livraison conformes à la GPL-3.0 (REPRISE.md, section 8 « Licence »).
#
# Produit dans dist\ (ignoré par git) :
#   sentier-<version>-windows-<arch>.zip : sentier.exe (sans chemin local : tools\build-release.ps1),
#       LICENSE, NOTICE, THIRD-PARTY-NOTICES.txt, README.md, README.en-US.md ; <arch> = x64 ou arm64
#       (7.1.0 : même contenu, même forme ; THIRD-PARTY-NOTICES.txt couvre les deux architectures) ;
#   sentier-<version>-source.zip      : source correspondante (GPL-3.0 §6), `git archive` du commit
#       courant (fichiers suivis seulement : aucun fichier local, aucun historique).
# Refuse de livrer si : arbre de travail modifié (fichiers suivis), THIRD-PARTY-NOTICES.txt pas à jour
# de Cargo.lock (test `third_party_notices`), exe avec chemin local (vérifié par build-release.ps1).
# Version : celle de `git describe --tags` (tag conseillé sur le commit livré) ; ou -Version vX.Y.Z,
# qui doit alors être celle de Cargo.toml (workflow de release : le tag n'existe pas encore,
# il n'est créé qu'à la publication du brouillon). -SkipSource : archive binaire seule (l'archive
# source, identique pour les deux architectures, n'est produite qu'une fois).
#
# Usage, depuis la racine du dépôt :
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\package-release.ps1 [-Arch arm64] [-Version v7.1.0] [-SkipSource]
# Joindre AUSSI l'archive source à la release (obligatoire tant que le dépôt est privé ;
# une fois public, le tag suffit, mais l'archive reste conseillée).

param(
    [ValidateSet('x64', 'arm64')][string]$Arch = 'x64',
    [string]$Version = '',
    [switch]$SkipSource
)

$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)

if (git status --porcelain --untracked-files=no) { Write-Error 'Fichiers suivis modifiés : commiter avant de livrer.'; exit 1 }
if ($Version) {
    # Version imposée : format strict ET égale à celle du workspace (Cargo.toml).
    if ($Version -cnotmatch '^v\d{1,3}\.\d{1,3}\.\d{1,3}$') { Write-Error "Version refusée : $Version"; exit 1 }
    $line = Select-String -LiteralPath 'Cargo.toml' -CaseSensitive -Pattern '^version = "([0-9.]+)"$' | Select-Object -First 1
    if (-not $line) { Write-Error 'Version absente de Cargo.toml.'; exit 1 }
    $cargoVersion = $line.Matches[0].Groups[1].Value
    if ($Version -cne "v$cargoVersion") { Write-Error "Version $Version différente de Cargo.toml ($cargoVersion)."; exit 1 }
    # (PowerShell : $Version et $version sont la MÊME variable : rien à recopier.)
} else {
    $version = (git describe --tags --always).Trim()
}
if ($version -notmatch '^[A-Za-z0-9._-]+$') { Write-Error "Version inattendue : $version"; exit 1 }

# Toolchain MSVC de rustup en tête du PATH de ce processus (voir build-release.ps1).
$cargoBin = Join-Path ([Environment]::GetFolderPath('UserProfile')) '.cargo\bin'
if ($env:CARGO_HOME) { $cargoBin = Join-Path $env:CARGO_HOME 'bin' }
if (Test-Path -LiteralPath (Join-Path $cargoBin 'cargo.exe')) { $env:PATH = "$cargoBin;$env:PATH" }

& cargo test --locked -q -p sshclient --test third_party_notices
if ($LASTEXITCODE -ne 0) { Write-Error 'THIRD-PARTY-NOTICES.txt à régénérer (voir app\tests\third_party_notices.rs).'; exit 1 }

& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'build-release.ps1') -Arch $Arch
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$dist = 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$bin = Join-Path $dist "sentier-$version-windows-$Arch.zip"
$src = Join-Path $dist "sentier-$version-source.zip"
$outputs = @($bin)
if (-not $SkipSource) { $outputs += $src }
foreach ($f in $outputs) { if (Test-Path -LiteralPath $f) { Write-Error "$f existe déjà : le déplacer avant de relivrer."; exit 1 } }

Compress-Archive -LiteralPath @('target\release\sentier.exe', 'LICENSE', 'NOTICE', 'THIRD-PARTY-NOTICES.txt', 'README.md', 'README.en-US.md') -DestinationPath $bin
Write-Host "OK : $bin"
if (-not $SkipSource) {
    & git archive --format=zip --prefix="sentier-$version/" -o $src HEAD
    if ($LASTEXITCODE -ne 0) { Write-Error 'git archive a échoué.'; exit 1 }
    Write-Host "OK : $src (source correspondante : à joindre à la release)"
}
exit 0
