# Sentier : build release SANS chemin local embarqué (REPRISE.md, section 8 « Licence », point 5).
#
# rustc écrit dans l'exe les chemins absolus des sources compilées (crates du registre cargo,
# code généré par les scripts de build, dossier du projet), donc le chemin du profil Windows.
# Ce script ajoute `--remap-path-prefix=<profil>=~` (et `<CARGO_HOME>=~cargo` si CARGO_HOME est
# hors du profil) AUX drapeaux de .cargo/config.toml (Control Flow Guard, /CETCOMPAT en x64 : les
# tableaux `rustflags` se cumulent), puis VÉRIFIE l'exe : aucun chemin de profil (octets UTF-8
# et UTF-16), aucune trace de la feature de test `dev-fake-auth`, drapeaux PE de durcissement
# (tools\check-pe.ps1, 7.1.1). Échec = code de sortie 1.
# Aucun chemin personnel n'est écrit dans le dépôt : le profil est lu à l'exécution.
#
# Usage, depuis la racine du dépôt (7.1.0 : -Arch x64 par défaut, ou arm64 ; compilation NATIVE :
# la toolchain rustup doit être celle de l'architecture demandée, aucune compilation croisée) :
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\build-release.ps1 [-Arch arm64]
# Retour arrière : `cargo build --release --locked` (exe identique, chemins locaux compris).

param([ValidateSet('x64', 'arm64')][string]$Arch = 'x64')

$ErrorActionPreference = 'Stop'
# Cible Rust de l'architecture (liste fermée : ValidateSet ci-dessus).
$target = @{ x64 = 'x86_64-pc-windows-msvc'; arm64 = 'aarch64-pc-windows-msvc' }[$Arch]
Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)

$profileDir = [Environment]::GetFolderPath('UserProfile').TrimEnd('\')
if (-not $profileDir) { Write-Error 'Profil Windows introuvable.'; exit 1 }

# Valeurs TOML en chaînes littérales ('...') : une apostrophe dans un chemin est refusée.
$remaps = @("--remap-path-prefix=$profileDir=~")
$cargoHome = $env:CARGO_HOME
if ($cargoHome -and -not $cargoHome.StartsWith($profileDir, [StringComparison]::OrdinalIgnoreCase)) {
    $remaps += "--remap-path-prefix=$($cargoHome.TrimEnd('\'))=~cargo"
}
foreach ($r in $remaps) {
    if ($r.Contains("'")) { Write-Error 'Chemin contenant une apostrophe : non géré.'; exit 1 }
}
$list = ($remaps | ForEach-Object { "'$_'" }) -join ','
$config = "target.$target.rustflags=[$list]"

# Cargo ET rustc de rustup (toolchain MSVC) : leur dossier passe en tête du PATH de CE
# processus seulement (une Rust GNU placée avant ferait lier par ld.exe : échec /CETCOMPAT).
$cargoBin = Join-Path $profileDir '.cargo\bin'
if ($cargoHome) { $cargoBin = Join-Path $cargoHome 'bin' }
if (Test-Path -LiteralPath (Join-Path $cargoBin 'cargo.exe')) { $env:PATH = "$cargoBin;$env:PATH" }
$host_ = (& rustc -vV | Select-String '^host: ').ToString()
if ($host_ -ne "host: $target") { Write-Error "rustc n'est pas la toolchain MSVC $Arch ($host_)."; exit 1 }

# 7.1.1 (audit R1-4) : RUSTFLAGS ou CARGO_ENCODED_RUSTFLAGS hérités REMPLACERAIENT les drapeaux
# de .cargo/config.toml (CFG, /CETCOMPAT) ; CARGO_BUILD_RUSTFLAGS et CARGO_TARGET_<cible>_RUSTFLAGS
# pourraient les annuler. Retirés de CE processus seulement (noms affichés, jamais les valeurs).
$targetEnv = 'CARGO_TARGET_' + $target.ToUpperInvariant().Replace('-', '_') + '_RUSTFLAGS'
foreach ($v in @('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_BUILD_RUSTFLAGS', $targetEnv)) {
    if (Test-Path -LiteralPath "Env:$v") { Remove-Item -LiteralPath "Env:$v"; Write-Host "Variable $v ignorée pour ce build." }
}

& cargo build --release --locked --config $config
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

# --- Vérifications de l'exe ---
$exe = 'target\release\sentier.exe'
$bytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $exe))
# Latin-1 : un octet = un caractère ; les aiguilles sont converties de la même façon.
$latin1 = [Text.Encoding]::GetEncoding(28591)
$hay = $latin1.GetString($bytes)
function Get-Needle([string]$s, [Text.Encoding]$enc) { $latin1.GetString($enc.GetBytes($s)) }

$checks = @()
foreach ($p in @($profileDir, $profileDir.Replace('\', '/'), $profileDir.Replace('\', '\\'))) {
    $checks += , @('chemin du profil (UTF-8)', (Get-Needle $p ([Text.Encoding]::UTF8)))
    $checks += , @('chemin du profil (UTF-16)', (Get-Needle $p ([Text.Encoding]::Unicode)))
}
$checks += , @('feature de test dev-fake-auth', 'SSHCLIENT_FAKE_AUTH')

$failed = $false
foreach ($c in $checks) {
    $n = 0; $i = 0
    while (($i = $hay.IndexOf($c[1], $i, [StringComparison]::OrdinalIgnoreCase)) -ge 0) { $n++; $i += $c[1].Length }
    if ($n -gt 0) { $failed = $true; Write-Host "ÉCHEC : $($c[0]) : $n occurrence(s) dans $exe" }
}
# 7.1.1 (audit R1-4) : drapeaux de durcissement PE de l'exe LIVRÉ (tools\check-pe.ps1).
& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'check-pe.ps1') -Exe $exe -Arch $Arch
if ($LASTEXITCODE -ne 0) { $failed = $true }
if ($failed) { exit 1 }
Write-Host "OK : $exe ($($bytes.Length) octets) sans chemin de profil ni dev-fake-auth, durcissement PE vérifié."
exit 0
