//! Réglages enregistrés sur le disque (settings.json dans le dossier de config de l'app).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::params::{Snapshot, BANDS};

/// Un « son » enregistré : égaliseur et effets (pas le volume ni la sortie).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UserPreset {
    pub name: String,
    pub eq: [f32; BANDS],
    pub preamp_db: f32,
    pub bass_db: f32,
    pub width: f32,
    pub ambience: f32,
    pub clarity: f32,
    pub dynamics: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Onde actif (capte et traite le son).
    pub power: bool,
    pub preamp_db: f32,
    pub bass_db: f32,
    pub width: f32,
    pub ambience: f32,
    pub boost_db: f32,
    pub clarity: f32,
    pub dynamics: f32,
    pub balance: f32,
    pub mono: bool,
    pub eq: [f32; BANDS],
    pub preset: String,
    /// Préréglages enregistrés par l'utilisateur.
    pub user_presets: Vec<UserPreset>,
    /// Windows : nom de la vraie sortie choisie (None = automatique).
    pub output: Option<String>,
    /// Lancer Onde à l'ouverture de session.
    pub autostart: bool,
    /// Le premier lancement (allumage + démarrage auto) a déjà eu lieu.
    pub first_run_done: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            power: false,
            preamp_db: 0.0,
            bass_db: 0.0,
            width: 0.0,
            ambience: 0.0,
            boost_db: 0.0,
            clarity: 0.0,
            dynamics: 0.0,
            balance: 0.0,
            mono: false,
            eq: [0.0; BANDS],
            preset: "Plat".into(),
            user_presets: Vec::new(),
            output: None,
            autostart: true,
            first_run_done: false,
        }
    }
}

fn bounded(v: f32, lo: f32, hi: f32) -> f32 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        0.0f32.clamp(lo, hi)
    }
}

impl Settings {
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            preamp_db: bounded(self.preamp_db, -12.0, 6.0),
            bass_db: bounded(self.bass_db, 0.0, 12.0),
            width: bounded(self.width, 0.0, 1.0),
            ambience: bounded(self.ambience, 0.0, 1.0),
            boost_db: bounded(self.boost_db, 0.0, 30.0),
            clarity: bounded(self.clarity, 0.0, 1.0),
            dynamics: bounded(self.dynamics, 0.0, 1.0),
            balance: bounded(self.balance, -1.0, 1.0),
            mono: self.mono,
            eq_db: self.eq.map(|v| bounded(v, -12.0, 12.0)),
        }
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) {
        let Ok(json) = serde_json::to_vec_pretty(self) else { return };
        // Écriture atomique : un fichier temporaire puis un renommage.
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_clamps_bad_values() {
        let mut s = Settings::default();
        s.bass_db = 99.0;
        s.width = f32::NAN;
        s.eq[0] = -40.0;
        let snap = s.snapshot();
        assert_eq!(snap.bass_db, 12.0);
        assert_eq!(snap.width, 0.0);
        assert_eq!(snap.eq_db[0], -12.0);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{"bass_db": 3}"#).unwrap();
        assert_eq!(s.bass_db, 3.0);
        assert_eq!(s.preset, "Plat");
        assert!(!s.power);
    }
}
