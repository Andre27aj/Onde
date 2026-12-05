<div align="center">

<img src="docs/icon.png" width="112" alt="Icône d'Onde">

# Onde

**Égaliseur et effets audio pour tout le son de ton ordinateur.**<br>
Spotify, YouTube, jeux, appels : tout passe par Onde, sur Mac comme sur Windows.

<a href="https://github.com/Andre27aj/Onde/releases/latest/download/Onde-Mac.dmg"><img src="https://img.shields.io/badge/T%C3%A9l%C3%A9charger-macOS-4fd1c5?style=for-the-badge&logo=apple&logoColor=white&labelColor=171a21" alt="Télécharger pour macOS"></a>
&nbsp;
<a href="https://github.com/Andre27aj/Onde/releases/latest/download/Onde-Windows-Setup.exe"><img src="https://img.shields.io/badge/T%C3%A9l%C3%A9charger-Windows-4fd1c5?style=for-the-badge&logo=windows&logoColor=white&labelColor=171a21" alt="Télécharger pour Windows"></a>

<sub>macOS 14.2 ou plus récent (Apple Silicon et Intel) · Windows 10 / 11 (64 bits) · gratuit</sub>

<br><br>

<img src="docs/screenshot.png" width="760" alt="Fenêtre d'Onde : égaliseur 10 bandes et effets">

</div>

## Ce que fait Onde

| | |
|---|---|
| 🎛️ **Modes en un clic** | Normal, Musique, MacBook (réglé pour les petits haut-parleurs), Ampli (le plus fort possible) et Film. |
| 📊 **Niveaux en direct** | Deux barres montrent le son reçu et le son envoyé : tu vois tout de suite si Onde travaille. |
| 📢 **Volume jusqu’à +30 dB** | Monte le son bien au-delà du maximum de l’ordi. Un limiteur qui anticipe les pics de 3 ms évite la saturation ; tout en haut, le son devient plus compressé. |
| 🎚️ **Égaliseur 10 bandes** | De 31 Hz à 16 kHz, ±12 dB, avec 8 préréglages : Basses, Voix, Clarté, Rock, Électro, Cinéma, Podcast. |
| 🎧 **Effet 3D** | Élargit la scène stéréo. Les basses restent au centre, le reste s'ouvre autour de toi. |
| 🏛️ **Ambiance** | Une réverbération douce qui donne de l'air au son. |
| 🔊 **Basses** | Un renfort des graves propre, sans rendre le son boueux. |
| ✨ **Clarté** | Des aigus plus nets, avec une légère brillance. |
| 🌙 **Dynamique (mode nuit)** | Rapproche les passages calmes et forts : plus besoin de toucher au volume pendant un film. |
| ⭐ **Tes préréglages** | Enregistre ton propre son en un clic, retrouve-le quand tu veux. |
| ↔️ **Balance et mono** | Pour un casque à une oreille ou des enceintes mal placées. |
| 🛡️ **Jamais de saturation** | Un limiteur protège tes oreilles et tes haut-parleurs, même avec tous les curseurs à fond. |
| 🪶 **Léger** | Environ 5 Mo, se range dans la barre des menus et se lance avec ta session. |

## Installation

### macOS
1. Télécharge **Onde-Mac.dmg**, ouvre-le et glisse Onde dans **Applications**.
2. Lance Onde. Il s'allume tout seul et macOS te demande une fois l'autorisation
   **« Enregistrement audio du système »** : accepte.

> Onde n'est pas encore signé par Apple. Au premier lancement, si macOS bloque l'app :
> **Réglages Système › Confidentialité et sécurité › Ouvrir quand même**.

### Windows
1. Télécharge **Onde-Windows-Setup.exe** et lance-le.
2. À la fin, l'installateur récupère et installe **[VB-CABLE](https://vb-audio.com/Cable/)**,
   le pilote audio gratuit de VB-Audio qui permet de capter le son du PC. Accepte la demande
   d'autorisation de Windows.
3. Onde démarre allumé. VB-Audio conseille de redémarrer le PC une fois après l'installation du pilote.

> Windows SmartScreen peut afficher « Windows a protégé votre ordinateur » :
> **Informations complémentaires › Exécuter quand même**.

## Comment ça marche

```mermaid
flowchart LR
    A["🎵 Tes apps"] --> B{"Capture"}
    B -->|"macOS : tap Core Audio"| C["Onde<br/>égaliseur · 3D · ambiance · limiteur"]
    B -->|"Windows : VB-CABLE"| C
    C --> D["🔈 Haut-parleurs / casque"]
```

- **macOS** : Onde utilise les *taps* de Core Audio (macOS 14.2+). Ils captent le son de toutes
  les apps et les rendent muettes, pour que tu n'entendes que la version traitée. Aucun pilote
  à installer. Si Onde s'arrête, macOS rend le son normal immédiatement.
- **Windows** : VB-CABLE devient la sortie de Windows. Onde lit l'autre bout du câble, applique
  les effets et joue le résultat sur ta vraie sortie (≈ 30 ms de latence). Quand tu éteins Onde,
  ta sortie habituelle revient.

Le traitement du son est le même code Rust sur les deux systèmes, sans allocation ni verrou dans
le fil audio.

## Onde ou autre chose ?

| | Onde | [Equalizer APO](https://sourceforge.net/projects/equalizerapo/) + Peace | [FxSound](https://github.com/fxsound2/fxsound-app) |
|---|---|---|---|
| Systèmes | macOS + Windows | Windows | Windows |
| Installation | tout automatique | choisir la sortie à la main, redémarrer | automatique |
| Latence ajoutée (Windows) | ≈ 30 ms | aucune (intégré à Windows) | passe par son pilote virtuel |
| Réglages | 5 modes, volume +30 dB, 10 bandes, 3D, ambiance, clarté, mode nuit, préréglages perso | illimité, profils par appli | égaliseur + effets |
| Pour qui | réglage simple, même app sur Mac et PC | audiophiles, réglages très fins | réglage simple sur PC |

Si tu es sur Windows et que tu veux zéro latence et des centaines de bandes, Equalizer APO est la
référence. Onde vise la simplicité et le même outil sur tes deux ordinateurs.

## Développer

Prérequis : [Rust](https://rustup.rs) et Node.js.

```sh
npm install
npm run dev                    # lance Onde en mode développement
npm run build                  # Onde.app + .dmg (Mac) ou installateur .exe (Windows)
cd src-tauri && cargo test     # tests du traitement audio
```

Pousser un tag `vX.Y.Z` lance [GitHub Actions](.github/workflows/build.yml), qui fabrique les
deux installateurs et les publie dans une release.

```
ui/                          interface (HTML, CSS, JS, sans outil de build)
src-tauri/src/dsp/           égaliseur, 3D, ambiance, limiteur
src-tauri/src/platform/mac/  capture Core Audio (Objective-C) + pont Rust
src-tauri/src/platform/win/  VB-CABLE, WASAPI, sortie par défaut
src-tauri/windows/           étapes de l'installateur Windows (VB-CABLE)
```

## Limites connues

- macOS : si ta sortie a aussi un micro (casque USB), l'indicateur micro orange peut s'allumer.
- Windows : pour changer de sortie quand Onde tourne, choisis-la dans Onde (menu **Sortie**),
  pas dans les réglages de Windows.

---

<div align="center"><sub>Fait par <a href="https://ajoaquim.com">André</a> · VB-CABLE est un logiciel de VB-Audio Software, téléchargé depuis son site officiel</sub></div>
