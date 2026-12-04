//! Effet 3D (élargissement stéréo), ambiance (réverbération) et limiteur.
//! Toutes les mémoires sont allouées à la création, jamais dans le fil audio.

use super::biquad::{Coefs, State};

/// Fréquence d'échantillonnage maximale prise en charge pour les mémoires.
const MAX_RATE: f32 = 192_000.0;

// ---------------------------------------------------------------- Effet 3D

/// Élargit la stéréo : on renforce la différence gauche/droite (en laissant les
/// basses au centre) et on y ajoute un écho très court qui donne de la profondeur.
pub struct Spatial {
    width: f32,
    hp: Coefs,
    hp_state: State,
    delay: Vec<f32>,
    delay_len: usize,
    pos: usize,
}

impl Spatial {
    pub fn new() -> Self {
        Self {
            width: 0.0,
            hp: Coefs::identity(),
            hp_state: State::default(),
            delay: vec![0.0; (MAX_RATE * 0.02) as usize],
            delay_len: 1,
            pos: 0,
        }
    }

    pub fn set(&mut self, sr: f32, width: f32) {
        self.width = width;
        self.hp = Coefs::high_pass(sr, 160.0, 0.707);
        self.delay_len = ((sr * 0.011) as usize).clamp(1, self.delay.len() - 1);
    }

    pub fn reset(&mut self) {
        self.hp_state.reset();
        self.delay.fill(0.0);
    }

    #[inline]
    pub fn run(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.width <= 0.001 {
            return (l, r);
        }
        let w = self.width;
        let mid = (l + r) * 0.5;
        let side = (l - r) * 0.5;
        let side_hi = self.hp_state.run(&self.hp, side);

        let n = self.delay.len();
        let echo = self.delay[(self.pos + n - self.delay_len) % n];
        self.delay[self.pos] = side_hi;
        self.pos = (self.pos + 1) % n;

        let side = side + side_hi * (1.6 * w) + echo * (0.35 * w);
        let comp = 1.0 / (1.0 + 0.3 * w);
        ((mid + side) * comp, (mid - side) * comp)
    }
}

// ---------------------------------------------------------------- Ambiance

const COMB_TUNING: [usize; 4] = [1116, 1188, 1277, 1356];
const ALLPASS_TUNING: [usize; 2] = [556, 441];
const STEREO_SPREAD: usize = 23;

struct Comb {
    buf: Vec<f32>,
    len: usize,
    pos: usize,
    store: f32,
}

impl Comb {
    fn new(cap: usize) -> Self {
        Self { buf: vec![0.0; cap], len: cap, pos: 0, store: 0.0 }
    }

    #[inline]
    fn run(&mut self, x: f32, feedback: f32, damp: f32) -> f32 {
        let y = self.buf[self.pos];
        self.store = y * (1.0 - damp) + self.store * damp;
        if self.store.abs() < 1e-20 {
            self.store = 0.0;
        }
        self.buf[self.pos] = x + self.store * feedback;
        self.pos += 1;
        if self.pos >= self.len {
            self.pos = 0;
        }
        y
    }
}

struct Allpass {
    buf: Vec<f32>,
    len: usize,
    pos: usize,
}

impl Allpass {
    fn new(cap: usize) -> Self {
        Self { buf: vec![0.0; cap], len: cap, pos: 0 }
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let b = self.buf[self.pos];
        let mut stored = x + b * 0.5;
        if stored.abs() < 1e-20 {
            stored = 0.0;
        }
        self.buf[self.pos] = stored;
        self.pos += 1;
        if self.pos >= self.len {
            self.pos = 0;
        }
        b - x
    }
}

fn scaled(base: usize, sr: f32) -> usize {
    ((base as f32 * sr / 44_100.0) as usize).max(1)
}

/// Petite réverbération de type « Freeverb » (4 filtres en peigne + 2 passe-tout par côté).
pub struct Reverb {
    combs: [[Comb; 4]; 2],
    allpasses: [[Allpass; 2]; 2],
    wet: f32,
    current_wet: f32,
}

impl Reverb {
    pub fn new() -> Self {
        let comb = |ch: usize, i: usize| Comb::new(scaled(COMB_TUNING[i] + ch * STEREO_SPREAD, MAX_RATE) + 1);
        let ap = |ch: usize, i: usize| Allpass::new(scaled(ALLPASS_TUNING[i] + ch * STEREO_SPREAD, MAX_RATE) + 1);
        Self {
            combs: std::array::from_fn(|ch| std::array::from_fn(|i| comb(ch, i))),
            allpasses: std::array::from_fn(|ch| std::array::from_fn(|i| ap(ch, i))),
            wet: 0.0,
            current_wet: 0.0,
        }
    }

    pub fn set(&mut self, sr: f32, amount: f32) {
        self.wet = amount * 0.3;
        for ch in 0..2 {
            for (i, c) in self.combs[ch].iter_mut().enumerate() {
                let len = scaled(COMB_TUNING[i] + ch * STEREO_SPREAD, sr).min(c.buf.len());
                if len != c.len {
                    c.len = len;
                    c.pos = 0;
                    c.buf.fill(0.0);
                }
            }
            for (i, a) in self.allpasses[ch].iter_mut().enumerate() {
                let len = scaled(ALLPASS_TUNING[i] + ch * STEREO_SPREAD, sr).min(a.buf.len());
                if len != a.len {
                    a.len = len;
                    a.pos = 0;
                    a.buf.fill(0.0);
                }
            }
        }
    }

    pub fn reset(&mut self) {
        for ch in 0..2 {
            for c in &mut self.combs[ch] {
                c.buf.fill(0.0);
                c.store = 0.0;
            }
            for a in &mut self.allpasses[ch] {
                a.buf.fill(0.0);
            }
        }
    }

    #[inline]
    pub fn run(&mut self, l: f32, r: f32) -> (f32, f32) {
        self.current_wet += (self.wet - self.current_wet) * 0.001;
        if self.wet == 0.0 && self.current_wet < 1e-4 {
            self.current_wet = 0.0;
            return (l, r);
        }
        let input = (l + r) * 0.03;
        let mut out = [0.0f32; 2];
        for ch in 0..2 {
            let mut acc = 0.0;
            for c in &mut self.combs[ch] {
                acc += c.run(input, 0.84, 0.25);
            }
            for a in &mut self.allpasses[ch] {
                acc = a.run(acc);
            }
            out[ch] = acc;
        }
        (l + out[0] * self.current_wet, r + out[1] * self.current_wet)
    }
}

// ---------------------------------------------------------------- Limiteur

/// Empêche toute saturation : le gain baisse instantanément sur un pic,
/// puis remonte doucement (relâchement de 120 ms).
pub struct Limiter {
    env: f32,
    release: f32,
    ceiling: f32,
}

impl Limiter {
    pub fn new() -> Self {
        Self { env: 0.0, release: 0.0, ceiling: 0.966 }
    }

    pub fn set(&mut self, sr: f32) {
        self.release = (-1.0 / (0.12 * sr)).exp();
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
    }

    #[inline]
    pub fn run(&mut self, l: f32, r: f32) -> (f32, f32) {
        let peak = l.abs().max(r.abs());
        self.env = if peak > self.env { peak } else { self.env * self.release + peak * (1.0 - self.release) };
        if self.env > self.ceiling {
            let g = self.ceiling / self.env;
            (l * g, r * g)
        } else {
            (l, r)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limiter_never_exceeds_ceiling() {
        let mut lim = Limiter::new();
        lim.set(48_000.0);
        for i in 0..10_000 {
            let x = ((i as f32) * 0.05).sin() * 3.0;
            let (l, r) = lim.run(x, -x);
            assert!(l.abs() <= 0.9661 && r.abs() <= 0.9661);
        }
    }

    #[test]
    fn spatial_keeps_mono_untouched() {
        let mut s = Spatial::new();
        s.set(48_000.0, 1.0);
        for _ in 0..1000 {
            let (l, r) = s.run(0.5, 0.5);
            assert!((l - r).abs() < 1e-6);
        }
    }

    #[test]
    fn reverb_off_is_transparent() {
        let mut rv = Reverb::new();
        rv.set(44_100.0, 0.0);
        assert_eq!(rv.run(0.25, -0.5), (0.25, -0.5));
    }

    #[test]
    fn reverb_tail_rings_then_decays() {
        let mut rv = Reverb::new();
        rv.set(48_000.0, 1.0);
        for _ in 0..48_000 {
            rv.run(0.0, 0.0); // laisse le mélange monter
        }
        rv.run(1.0, 1.0);
        let mut energy_early = 0.0;
        for _ in 0..4800 {
            let (l, _) = rv.run(0.0, 0.0);
            energy_early += l * l;
        }
        for _ in 0..(48_000 * 5) {
            rv.run(0.0, 0.0);
        }
        let mut energy_late = 0.0;
        for _ in 0..4800 {
            let (l, _) = rv.run(0.0, 0.0);
            energy_late += l * l;
        }
        assert!(energy_early > 0.0);
        assert!(energy_late < energy_early * 1e-3);
    }
}
