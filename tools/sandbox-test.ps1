# Sentier 7.1.2 : essai de l'exe dans Windows Sandbox avec Smart App Control DÉSACTIVÉ DANS LA
# SANDBOX SEULEMENT (jetable : tout est effacé à sa fermeture ; jamais sur ce poste).
# Raison : Smart App Control bloque un exe non signé encore inconnu de Windows (CodeIntegrity 3077,
# 3118) et Windows Sandbox n'a pas l'application « Sécurité Windows » pour le couper.
# Lancé sur le poste, sans droits d'administrateur, ce script :
#  1. crée un dossier temporaire (%TEMP%) avec la configuration .wsb et le script de démarrage ;
#  2. monte en LECTURE SEULE le dossier de l'exe (C:\Sentier) et ce dossier temporaire (C:\SentierOutils) ;
#  3. au démarrage de la Sandbox, en administrateur : vérifie qu'il tourne bien DANS la Sandbox (compte
#     WDAGUtilityAccount), met Smart App Control sur « désactivé » (registre CI\Policy,
#     VerifiedAndReputablePolicyState = 0 ; réglage réservé aux essais selon Microsoft), recharge les
#     stratégies (CiTool -r), écrit un compte rendu sur le Bureau, puis lance C:\Sentier\sentier.exe ;
#  4. ouvre la Sandbox (sauf -SansLancer : fichiers créés et vérifiés seulement, utilisé par la CI).
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\sandbox-test.ps1 -Exe <chemin\sentier.exe>

param(
    [Parameter(Mandatory = $true)][string]$Exe,
    [switch]$SansLancer
)

$ErrorActionPreference = 'Stop'
$full = (Resolve-Path -LiteralPath $Exe).ProviderPath
if ($full.StartsWith('\\')) { throw 'chemin réseau refusé' }
if ((Split-Path -Leaf $full) -ne 'sentier.exe') { throw 'fichier attendu : sentier.exe' }
$exeDir = Split-Path -Parent $full

$work = Join-Path ([IO.Path]::GetTempPath()) ('sentier-sandbox-' + [Guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Path $work | Out-Null
$utf8Bom = New-Object Text.UTF8Encoding $true

# Exécuté DANS la Sandbox, en administrateur (jamais sur le poste : refus hors du compte de la Sandbox).
$payload = @'
$ErrorActionPreference = 'Stop'
$log = Join-Path $env:USERPROFILE 'Desktop\sentier-sandbox.txt'
try {
    if ($env:USERNAME -ne 'WDAGUtilityAccount') { throw 'pas dans Windows Sandbox : rien modifié' }
    $k = 'HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy'
    Set-ItemProperty -LiteralPath $k -Name VerifiedAndReputablePolicyState -Value 0 -Type DWord
    $r = & "$env:SystemRoot\System32\CiTool.exe" -r 2>&1 | Out-String
    $v = (Get-ItemProperty -LiteralPath $k).VerifiedAndReputablePolicyState
    "Smart App Control (Sandbox seulement) : $v (0 = désactivé)`r`nCiTool -r : $r" | Out-File -LiteralPath $log
    Start-Process -FilePath 'C:\Sentier\sentier.exe'
} catch {
    "Échec : $($_.Exception.Message)" | Out-File -LiteralPath $log
    exit 1
}
'@
$payloadPath = Join-Path $work 'demarrage.ps1'
[IO.File]::WriteAllText($payloadPath, $payload, $utf8Bom)

$esc = { param($s) [Security.SecurityElement]::Escape($s) }
$logon = "powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -Command " +
    "Start-Process powershell.exe -Verb RunAs -ArgumentList '-NoProfile -ExecutionPolicy Bypass -File C:\SentierOutils\demarrage.ps1'"
$wsb = @"
<Configuration>
  <MappedFolders>
    <MappedFolder>
      <HostFolder>$(& $esc $exeDir)</HostFolder>
      <SandboxFolder>C:\Sentier</SandboxFolder>
      <ReadOnly>true</ReadOnly>
    </MappedFolder>
    <MappedFolder>
      <HostFolder>$(& $esc $work)</HostFolder>
      <SandboxFolder>C:\SentierOutils</SandboxFolder>
      <ReadOnly>true</ReadOnly>
    </MappedFolder>
  </MappedFolders>
  <LogonCommand>
    <Command>$(& $esc $logon)</Command>
  </LogonCommand>
</Configuration>
"@
$wsbPath = Join-Path $work 'sentier.wsb'
[IO.File]::WriteAllText($wsbPath, $wsb, $utf8Bom)

# Contrôles : configuration XML lisible, script de démarrage sans erreur de syntaxe.
$xml = [xml](Get-Content -LiteralPath $wsbPath -Raw)
if ($xml.Configuration.MappedFolders.MappedFolder.Count -ne 2) { throw 'configuration .wsb invalide' }
$tokens = $null; $errors = $null
[void][Management.Automation.Language.Parser]::ParseFile($payloadPath, [ref]$tokens, [ref]$errors)
if ($errors.Count -gt 0) { throw "script de démarrage invalide : $($errors[0].Message)" }

Write-Output "Configuration : $wsbPath"
if (-not $SansLancer) {
    Start-Process -FilePath $wsbPath
}
