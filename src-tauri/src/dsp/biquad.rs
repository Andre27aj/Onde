//! Filtres biquad (formules du « Audio EQ Cookbook » de R. Bristow-Johnson).

use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coefs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Default for Coefs {
    fn default() -> Self {
        Self::identity()
    }
}

fn clamp_freq(sr: f32, f: f32) -> f32 {
    f.clamp(10.0, sr * 0.45)
}

impl Coefs {
    pub fn identity() -> Self {
        Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 }
    }

    fn normalized(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Self {
        Self { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }

    /// Bande d'égaliseur en cloche. À 0 dB le filtre est exactement neutre.
    pub fn peaking(sr: f32, f: f32, q: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 1e-3 {
            return Self::identity();
        }
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * clamp_freq(sr, f) / sr;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        Self::normalized(
            1.0 + alpha * a,
            -2.0 * cos,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos,
            1.0 - alpha / a,
        )
    }

    /// Plateau grave (pente S = 1).
    pub fn low_shelf(sr: f32, f: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 1e-3 {
            return Self::identity();
        }
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * clamp_freq(sr, f) / sr;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / 2.0 * 2f32.sqrt();
        let sa = 2.0 * a.sqrt() * alpha;
        Self::normalized(
            a * ((a + 1.0) - (a - 1.0) * cos + sa),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
            a * ((a + 1.0) - (a - 1.0) * cos - sa),
            (a + 1.0) + (a - 1.0) * cos + sa,
            -2.0 * ((a - 1.0) + (a + 1.0) * cos),
            (a + 1.0) + (a - 1.0) * cos - sa,
        )
    }

    /// Plateau aigu (pente S = 1).
    pub fn high_shelf(sr: f32, f: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 1e-3 {
            return Self::identity();
        }
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * clamp_freq(sr, f) / sr;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / 2.0 * 2f32.sqrt();
        let sa = 2.0 * a.sqrt() * alpha;
        Self::normalized(
            a * ((a + 1.0) + (a - 1.0) * cos + sa),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
            a * ((a + 1.0) + (a - 1.0) * cos - sa),
            (a + 1.0) - (a - 1.0) * cos + sa,
            2.0 * ((a - 1.0) - (a + 1.0) * cos),
            (a + 1.0) - (a - 1.0) * cos - sa,
        )
    }

    pub fn high_pass(sr: f32, f: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * clamp_freq(sr, f) / sr;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        Self::normalized(
            (1.0 + cos) / 2.0,
            -(1.0 + cos),
            (1.0 + cos) / 2.0,
            1.0 + alpha,
            -2.0 * cos,
            1.0 - alpha,
        )
    }

    /// Gain (amplitude) du filtre à la fréquence `f`, pour les tests.
    #[cfg(test)]
    pub fn magnitude(&self, sr: f32, f: f32) -> f32 {
        let w = 2.0 * PI * f / sr;
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        ((nr * nr + ni * ni) / (dr * dr + di * di)).sqrt()
    }
}

/// État d'un filtre (forme directe transposée II).
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    z1: f32,
    z2: f32,
}

impl State {
    #[inline]
    pub fn run(&mut self, c: &Coefs, x: f32) -> f32 {
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        // Évite les nombres dénormalisés (très lents) quand le son s'éteint.
        if self.z1.abs() < 1e-20 {
            self.z1 = 0.0;
        }
        if self.z2.abs() < 1e-20 {
            self.z2 = 0.0;
        }
        y
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db(x: f32) -> f32 {
        20.0 * x.log10()
    }

    #[test]
    fn peaking_hits_its_gain_at_center() {
        let c = Coefs::peaking(48_000.0, 1000.0, 1.41, 6.0);
        assert!((db(c.magnitude(48_000.0, 1000.0)) - 6.0).abs() < 0.05);
        assert!(db(c.magnitude(48_000.0, 20.0)).abs() < 0.1);
    }

    #[test]
    fn zero_gain_is_identity() {
        assert_eq!(Coefs::peaking(44_100.0, 125.0, 1.41, 0.0), Coefs::identity());
    }

    #[test]
    fn low_shelf_boosts_bass_only() {
        let c = Coefs::low_shelf(48_000.0, 90.0, 8.0);
        assert!((db(c.magnitude(48_000.0, 20.0)) - 8.0).abs() < 0.3);
        assert!(db(c.magnitude(48_000.0, 5000.0)).abs() < 0.1);
    }

    #[test]
    fn high_shelf_boosts_treble_only() {
        let c = Coefs::high_shelf(48_000.0, 5000.0, 6.0);
        assert!((db(c.magnitude(48_000.0, 18_000.0)) - 6.0).abs() < 0.5);
        assert!(db(c.magnitude(48_000.0, 100.0)).abs() < 0.1);
    }

    #[test]
    fn high_pass_cuts_low_end() {
        let c = Coefs::high_pass(48_000.0, 160.0, 0.707);
        assert!(db(c.magnitude(48_000.0, 20.0)) < -30.0);
        assert!(db(c.magnitude(48_000.0, 4000.0)).abs() < 0.1);
    }
}
