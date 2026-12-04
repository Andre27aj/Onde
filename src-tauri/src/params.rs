//! Réglages partagés entre l'interface et le fil audio, sans verrou.
//! L'interface écrit des valeurs puis incrémente `generation` ; le fil audio
//! relit tout quand la génération change.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

pub const BANDS: usize = 10;
pub const BAND_FREQS: [f32; BANDS] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

const PREAMP: usize = 0;
const BASS: usize = 1;
const WIDTH: usize = 2;
const AMBIENCE: usize = 3;
const EQ: usize = 4;
const COUNT: usize = EQ + BANDS;

/// Valeurs déjà bornées, prêtes pour le traitement.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub preamp_db: f32,
    pub bass_db: f32,
    /// Effet 3D, 0 à 1.
    pub width: f32,
    /// Ambiance (réverbération), 0 à 1.
    pub ambience: f32,
    pub eq_db: [f32; BANDS],
}

pub struct Params {
    generation: AtomicU64,
    values: [AtomicU32; COUNT],
}

impl Params {
    pub fn new() -> Self {
        Self {
            generation: AtomicU64::new(1),
            values: std::array::from_fn(|_| AtomicU32::new(0f32.to_bits())),
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    fn get(&self, i: usize) -> f32 {
        f32::from_bits(self.values[i].load(Ordering::Relaxed))
    }

    fn set(&self, i: usize, v: f32) {
        self.values[i].store(v.to_bits(), Ordering::Relaxed);
    }

    pub fn store(&self, s: &Snapshot) {
        self.set(PREAMP, s.preamp_db);
        self.set(BASS, s.bass_db);
        self.set(WIDTH, s.width);
        self.set(AMBIENCE, s.ambience);
        for (b, v) in s.eq_db.iter().enumerate() {
            self.set(EQ + b, *v);
        }
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            preamp_db: self.get(PREAMP),
            bass_db: self.get(BASS),
            width: self.get(WIDTH),
            ambience: self.get(AMBIENCE),
            eq_db: std::array::from_fn(|b| self.get(EQ + b)),
        }
    }
}

impl Default for Params {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_bumps_generation_and_round_trips() {
        let p = Params::new();
        let g = p.generation();
        let mut s = Snapshot::default();
        s.bass_db = 4.5;
        s.eq_db[9] = -3.0;
        p.store(&s);
        assert!(p.generation() > g);
        assert_eq!(p.snapshot(), s);
    }
}
