# Sentier : archives de livraison conformes à la GPL-3.0 (REPRISE.md, section 8 « Licence »).
#
# Produit dans dist\ (ignoré par git) :
#   sentier-<version>-windows-x64.zip : sentier.exe (sans chemin local : tools\build-release.ps1),
#       LICENSE, NOTICE, THIRD-PARTY-NOTICES.txt, README.md, README.en-US.md ;
#   sentier-<version>-source.zip      : source correspondante (GPL-3.0 §6), `git archive` du commit
#       courant (fichiers suivis seulement : aucun fichier local, aucun historique).
# Refuse de livrer si : arbre de travail modifié (fichiers suivis), THIRD-PARTY-NOTICES.txt pas à jour
# de Cargo.lock (test `third_party_notices`), exe avec chemin local (vérifié par build-release.ps1).
# La version est celle de `git describe --tags` (tag conseillé sur le commit livré).
#
# Usage, depuis la racine du dépôt :
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\package-release.ps1
# Joindre AUSSI l'archive source à la release (obligatoire tant que le dépôt est privé ;
# une fois public, le tag suffit, mais l'archive reste conseillée).

$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)

if (git status --porcelain --untracked-files=no) { Write-Error 'Fichiers suivis modifiés : commiter avant de livrer.'; exit 1 }
$version = (git describe --tags --always).Trim()
if ($version -notmatch '^[A-Za-z0-9._-]+$') { Write-Error "Version inattendue : $version"; exit 1 }

# Toolchain MSVC de rustup en tête du PATH de ce processus (voir build-release.ps1).
$cargoBin = Join-Path ([Environment]::GetFolderPath('UserProfile')) '.cargo\bin'
if ($env:CARGO_HOME) { $cargoBin = Join-Path $env:CARGO_HOME 'bin' }
if (Test-Path -LiteralPath (Join-Path $cargoBin 'cargo.exe')) { $env:PATH = "$cargoBin;$env:PATH" }

& cargo test --locked -q -p sshclient --test third_party_notices
if ($LASTEXITCODE -ne 0) { Write-Error 'THIRD-PARTY-NOTICES.txt à régénérer (voir app\tests\third_party_notices.rs).'; exit 1 }

& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'build-release.ps1')
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$dist = 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$bin = Join-Path $dist "sentier-$version-windows-x64.zip"
$src = Join-Path $dist "sentier-$version-source.zip"
foreach ($f in @($bin, $src)) { if (Test-Path -LiteralPath $f) { Write-Error "$f existe déjà : le déplacer avant de relivrer."; exit 1 } }

Compress-Archive -LiteralPath @('target\release\sentier.exe', 'LICENSE', 'NOTICE', 'THIRD-PARTY-NOTICES.txt', 'README.md', 'README.en-US.md') -DestinationPath $bin
& git archive --format=zip --prefix="sentier-$version/" -o $src HEAD
if ($LASTEXITCODE -ne 0) { Write-Error 'git archive a échoué.'; exit 1 }

Write-Host "OK : $bin"
Write-Host "OK : $src (source correspondante : à joindre à la release)"
exit 0
