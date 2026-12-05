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
const BOOST: usize = 4;
const CLARITY: usize = 5;
const DYNAMICS: usize = 6;
const BALANCE: usize = 7;
const MONO: usize = 8;
const EQ: usize = 9;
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
    /// Booster de volume final, 0 à +30 dB.
    pub boost_db: f32,
    /// Clarté (aigus + brillance), 0 à 1.
    pub clarity: f32,
    /// Compression « mode nuit », 0 à 1.
    pub dynamics: f32,
    /// Balance, -1 (gauche) à 1 (droite).
    pub balance: f32,
    pub mono: bool,
    pub eq_db: [f32; BANDS],
}

pub struct Params {
    generation: AtomicU64,
    values: [AtomicU32; COUNT],
    // Crêtes mesurées par le fil audio depuis la dernière lecture (bits f32 ≥ 0,
    // qui se comparent comme des entiers).
    in_peak: AtomicU32,
    out_peak: AtomicU32,
}

impl Params {
    pub fn new() -> Self {
        Self {
            generation: AtomicU64::new(1),
            values: std::array::from_fn(|_| AtomicU32::new(0f32.to_bits())),
            in_peak: AtomicU32::new(0),
            out_peak: AtomicU32::new(0),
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
        self.set(BOOST, s.boost_db);
        self.set(CLARITY, s.clarity);
        self.set(DYNAMICS, s.dynamics);
        self.set(BALANCE, s.balance);
        self.set(MONO, if s.mono { 1.0 } else { 0.0 });
        for (b, v) in s.eq_db.iter().enumerate() {
            self.set(EQ + b, *v);
        }
        self.generation.fetch_add(1, Ordering::Release);
    }

    /// Fil audio : note les crêtes d'un bloc (entrée, sortie).
    pub fn report_levels(&self, input: f32, output: f32) {
        self.in_peak.fetch_max(input.max(0.0).to_bits(), Ordering::Relaxed);
        self.out_peak.fetch_max(output.max(0.0).to_bits(), Ordering::Relaxed);
    }

    /// Interface : crêtes depuis la dernière lecture, puis remise à zéro.
    pub fn take_levels(&self) -> (f32, f32) {
        (
            f32::from_bits(self.in_peak.swap(0, Ordering::Relaxed)),
            f32::from_bits(self.out_peak.swap(0, Ordering::Relaxed)),
        )
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            preamp_db: self.get(PREAMP),
            bass_db: self.get(BASS),
            width: self.get(WIDTH),
            ambience: self.get(AMBIENCE),
            boost_db: self.get(BOOST),
            clarity: self.get(CLARITY),
            dynamics: self.get(DYNAMICS),
            balance: self.get(BALANCE),
            mono: self.get(MONO) > 0.5,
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
        let s = Snapshot {
            bass_db: 4.5,
            boost_db: 9.0,
            clarity: 0.5,
            balance: -0.25,
            mono: true,
            eq_db: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -3.0],
            ..Snapshot::default()
        };
        p.store(&s);
        assert!(p.generation() > g);
        assert_eq!(p.snapshot(), s);
    }
}
