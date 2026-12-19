# Sentier 7.1.1 (audit R1-4) : durcissement PE d'un exe Windows, miroir de platform/tests/pe_flags.rs
# (ce test ne contrôle que l'exe de TEST ; ce script contrôle l'exe LIVRÉ, appelé par build-release.ps1,
# et par la CI sur l'exe debug pour que sa logique soit elle-même vérifiée sur x64 et ARM64).
# Contrôles : signature PE, type de machine, PE32+, DllCharacteristics HIGHENTROPYVA (0x20),
# DYNAMICBASE/ASLR (0x40), NXCOMPAT (0x100), GUARD_CF (0x4000) ; en x64, CETCOMPAT (bit 0x1 de
# l'entrée EX_DLLCHARACTERISTICS, type 20, du répertoire de débogage) ; 7.1.2 : bibliothèque C liée
# statiquement (aucune DLL vcruntime*, msvcp*, ucrtbase, api-ms-win-crt-* importée) ; 7.1.3 : DLL
# importées cherchées dans System32 seulement (DependentLoadFlags 0x800). Lecture seule.
# Échec (drapeau absent, fichier tronqué ou mal formé) = code de sortie 1.
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\check-pe.ps1 -Exe <chemin> [-Arch arm64]

param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [ValidateSet('x64', 'arm64')][string]$Arch = 'x64'
)

$ErrorActionPreference = 'Stop'
$bytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $Exe))

# Lectures bornées : hors du fichier = exception (fichier mal formé), donc échec.
function U16([long]$at) {
    if ($at -lt 0 -or $at + 2 -gt $bytes.Length) { throw "lecture hors du fichier ($at)" }
    [long][BitConverter]::ToUInt16($bytes, [int]$at)
}
function U32([long]$at) {
    if ($at -lt 0 -or $at + 4 -gt $bytes.Length) { throw "lecture hors du fichier ($at)" }
    [long][BitConverter]::ToUInt32($bytes, [int]$at)
}

# Position dans le fichier d'une adresse virtuelle relative (-1 : hors des sections).
function RvaToOffset([long]$rva) {
    for ($i = 0; $i -lt $sectionsCount; $i++) {
        $s = $opt + $optSize + 40 * $i
        $va = U32 ($s + 12)
        $span = [Math]::Max((U32 ($s + 8)), (U32 ($s + 16)))
        if ($rva -ge $va -and $rva -lt $va + $span) { return (U32 ($s + 20)) + ($rva - $va) }
    }
    return -1
}

$errors = @()
try {
    $pe = U32 0x3C
    if ((U32 $pe) -ne 0x00004550) { throw 'signature PE absente' }
    $coff = $pe + 4
    $machine = U16 $coff
    $want = @{ x64 = 0x8664; arm64 = 0xAA64 }[$Arch]
    if ($machine -ne $want) { $errors += ('type de machine 0x{0:X4} (attendu 0x{1:X4})' -f $machine, $want) }
    $sectionsCount = U16 ($coff + 2)
    $optSize = U16 ($coff + 16)
    $opt = $coff + 20
    if ((U16 $opt) -ne 0x20B) { throw 'en-tête optionnel non PE32+' }
    $dll = U16 ($opt + 70)
    foreach ($f in @(@(0x0020, 'HIGHENTROPYVA'), @(0x0040, 'DYNAMICBASE'), @(0x0100, 'NXCOMPAT'), @(0x4000, 'GUARD_CF'))) {
        if (($dll -band $f[0]) -eq 0) { $errors += ('{0} absent (DllCharacteristics 0x{1:X4})' -f $f[1], $dll) }
    }
    # 7.1.2 (retour de test : « VCRUNTIME140.dll introuvable » dans Windows Sandbox) : table
    # d'import (répertoire de données 1) sans DLL de la bibliothèque d'exécution C.
    $imp = RvaToOffset (U32 ($opt + 112 + 8))
    if ($imp -lt 0) { throw "table d'import introuvable" }
    $dlls = @()
    for ($d = $imp; ; $d += 20) {
        $nameRva = U32 ($d + 12)
        if ($nameRva -eq 0) { break }
        if ($dlls.Count -ge 512) { throw "table d'import trop longue" }
        $at = RvaToOffset $nameRva
        if ($at -lt 0) { throw 'nom de DLL hors des sections' }
        $end = $at
        while ($end -lt $bytes.Length -and $end -lt $at + 260 -and $bytes[$end] -ne 0) { $end++ }
        if ($end -ge $bytes.Length -or $bytes[$end] -ne 0) { throw 'nom de DLL non terminé' }
        $dlls += [Text.Encoding]::ASCII.GetString($bytes, [int]$at, [int]($end - $at))
    }
    if (-not ($dlls | Where-Object { $_ -ieq 'kernel32.dll' })) { $errors += "table d'import illisible : $($dlls -join ', ')" }
    $crt = @($dlls | Where-Object { $_ -match '^(vcruntime|msvcp|ucrtbase|api-ms-win-crt-)' })
    if ($crt.Count -gt 0) {
        $errors += ('bibliothèque C liée dynamiquement : {0} (`-C target-feature=+crt-static` de .cargo/config.toml)' -f ($crt -join ', '))
    }
    # 7.1.3 (audit Rb-2) : DependentLoadFlags (WORD à l'octet 78 du LoadConfig, répertoire 10)
    # contient LOAD_LIBRARY_SEARCH_SYSTEM32 (0x800) : DLL importées cherchées dans System32 seulement.
    $lcRva = U32 ($opt + 112 + 10 * 8)
    $lc = if ($lcRva -ne 0) { RvaToOffset $lcRva } else { -1 }
    $dlf = if ($lc -ge 0 -and (U32 $lc) -ge 80) { U16 ($lc + 78) } else { 0 }
    if (($dlf -band 0x800) -eq 0) {
        $errors += ('DependentLoadFlags 0x{0:X4} sans 0x800 (`-C link-arg=/DEPENDENTLOADFLAG:0x800` de .cargo/config.toml)' -f $dlf)
    }
    if ($Arch -eq 'x64') {
        # Répertoire de débogage : index 6 des répertoires de données (PE32+ : à opt + 112).
        $dir = $opt + 112 + 6 * 8
        $rva = U32 $dir
        $size = U32 ($dir + 4)
        $start = -1
        for ($i = 0; $i -lt $sectionsCount; $i++) {
            $s = $opt + $optSize + 40 * $i
            $va = U32 ($s + 12)
            $span = [Math]::Max((U32 ($s + 8)), (U32 ($s + 16)))
            if ($rva -ge $va -and $rva -lt $va + $span) { $start = (U32 ($s + 20)) + ($rva - $va); break }
        }
        $cet = $false
        if ($rva -ne 0 -and $start -ge 0) {
            for ($e = $start; $e + 28 -le $start + $size; $e += 28) {
                if ((U32 ($e + 12)) -eq 20) { $cet = $cet -or (((U32 (U32 ($e + 24))) -band 0x1) -ne 0) }
            }
        }
        if (-not $cet) { $errors += 'CETCOMPAT absent (`-C link-arg=/CETCOMPAT` de .cargo/config.toml)' }
    }
} catch {
    $errors += "en-tête PE illisible : $($_.Exception.Message)"
}

if ($errors.Count -gt 0) {
    foreach ($m in $errors) { Write-Host "ÉCHEC : $m ($Exe)" }
    exit 1
}
Write-Host "OK : $Exe ($Arch) : machine, ASLR, HIGHENTROPYVA, NX, CFG$(if ($Arch -eq 'x64') { ', CETCOMPAT' }), CRT statique, DLL depuis System32."
exit 0
