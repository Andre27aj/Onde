# Installe VB-CABLE (pilote audio virtuel gratuit de VB-Audio, https://vb-audio.com/Cable/)
# s'il n'est pas déjà présent. Lancé en administrateur par l'installateur d'Onde,
# ou par le bouton « Installer VB-CABLE » de l'app.
#
# Codes de sortie : 0 = VB-CABLE prêt ; 2 = installé mais redémarrage nécessaire ; 1 = échec.

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

function Test-Cable {
    [bool](Get-CimInstance Win32_SoundDevice | Where-Object { $_.Name -like '*VB-Audio Virtual Cable*' })
}

try {
    if (Test-Cable) { exit 0 }

    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $work = Join-Path $env:TEMP 'onde-vbcable'
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory $work | Out-Null

    # Dernière version publiée sur la page officielle ; à défaut, une version connue.
    $url = 'https://download.vb-audio.com/Download_CABLE/VBCABLE_Driver_Pack46.zip'
    try {
        $page = Invoke-WebRequest 'https://vb-audio.com/Cable/' -UseBasicParsing
        $packs = [regex]::Matches($page.Content, 'https://download\.vb-audio\.com/Download_CABLE/VBCABLE_Driver_Pack(\d+)\.zip') |
            Sort-Object { [int]$_.Groups[1].Value } -Descending
        if ($packs.Count -gt 0) { $url = $packs[0].Value }
    } catch { }

    $zip = Join-Path $work 'vbcable.zip'
    Invoke-WebRequest $url -OutFile $zip -UseBasicParsing
    Expand-Archive $zip -DestinationPath $work -Force

    $name = if ([Environment]::Is64BitOperatingSystem) { 'VBCABLE_Setup_x64.exe' } else { 'VBCABLE_Setup.exe' }
    $setup = Get-ChildItem $work -Recurse -Filter $name | Select-Object -First 1
    if (-not $setup) { throw "Installateur $name absent de l'archive." }

    # On ne lance que l'installateur signé par VB-Audio (V. Burel).
    $sig = Get-AuthenticodeSignature $setup.FullName
    if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch 'Burel|VB-Audio') {
        throw "Signature de l'installateur VB-CABLE non valide."
    }

    # -i : installer, -h : sans fenêtre. Windows peut quand même demander de confirmer le pilote.
    Start-Process $setup.FullName -ArgumentList '-i', '-h' -WorkingDirectory $setup.DirectoryName -Wait

    for ($i = 0; $i -lt 10; $i++) {
        if (Test-Cable) { exit 0 }
        Start-Sleep -Seconds 1
    }
    exit 2
} catch {
    Write-Error $_
    exit 1
}
