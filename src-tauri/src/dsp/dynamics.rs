//! Compression (« mode nuit ») et limiteur à anticipation.
//! Toutes les mémoires sont allouées à la création, jamais dans le fil audio.

const MAX_RATE: f32 = 192_000.0;
/// Le limiteur regarde 3 ms en avance : le gain baisse en douceur avant un pic.
const LOOKAHEAD_S: f32 = 0.003;

fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

// ---------------------------------------------------------------- Compresseur

/// Rapproche les passages faibles et forts. `amount` 0 = neutre ; 1 = seuil
/// à -30 dB, taux 4:1, avec gain de compensation (les passages calmes remontent).
pub struct Compressor {
    amount: f32,
    threshold_db: f32,
    slope: f32,
    makeup_db: f32,
    env_db: f32,
    attack: f32,
    release: f32,
}

impl Compressor {
    pub fn new() -> Self {
        Self { amount: 0.0, threshold_db: 0.0, slope: 0.0, makeup_db: 0.0, env_db: -120.0, attack: 0.0, release: 0.0 }
    }

    pub fn set(&mut self, sr: f32, amount: f32) {
        self.amount = amount;
        self.threshold_db = -30.0 * amount;
        let ratio = 1.0 + 3.0 * amount;
        self.slope = 1.0 - 1.0 / ratio;
        self.makeup_db = -self.threshold_db * self.slope * 0.6;
        self.attack = 1.0 - (-1.0 / (0.010 * sr)).exp();
        self.release = 1.0 - (-1.0 / (0.200 * sr)).exp();
    }

    pub fn reset(&mut self) {
        self.env_db = -120.0;
    }

    #[inline]
    pub fn run(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.amount < 0.005 {
            return (l, r);
        }
        let level_db = 20.0 * l.abs().max(r.abs()).max(1e-6).log10();
        let coef = if level_db > self.env_db { self.attack } else { self.release };
        self.env_db += (level_db - self.env_db) * coef;
        let over = self.env_db - self.threshold_db;
        let reduction = if over > 0.0 { over * self.slope } else { 0.0 };
        let g = db_to_gain(self.makeup_db - reduction);
        (l * g, r * g)
    }
}

// ---------------------------------------------------------------- Limiteur

/// Limiteur à anticipation : le son est retardé de 3 ms, ce qui laisse le temps
/// de baisser le gain en douceur avant chaque pic. On peut ainsi pousser le volume
/// sans saturation audible. Une dernière sécurité écrête ce qui dépasserait encore.
pub struct Limiter {
    ceiling: f32,
    delay: [Vec<f32>; 2],
    lookahead: usize,
    pos: usize,
    // Maximum glissant sur la fenêtre d'anticipation (file monotone).
    dq_val: Vec<f32>,
    dq_idx: Vec<u64>,
    head: u64,
    tail: u64,
    t: u64,
    env: f32,
    attack: f32,
    release: f32,
}

impl Limiter {
    pub fn new() -> Self {
        let cap = (MAX_RATE * LOOKAHEAD_S) as usize + 4;
        Self {
            ceiling: 0.966, // -0,3 dBFS
            delay: [vec![0.0; cap], vec![0.0; cap]],
            lookahead: 1,
            pos: 0,
            dq_val: vec![0.0; cap],
            dq_idx: vec![0; cap],
            head: 0,
            tail: 0,
            t: 0,
            env: 1.0,
            attack: 1.0,
            release: 0.0,
        }
    }

    pub fn set(&mut self, sr: f32) {
        let cap = self.delay[0].len();
        let n = ((sr * LOOKAHEAD_S) as usize).clamp(1, cap - 3);
        if n != self.lookahead {
            self.lookahead = n;
            self.reset();
        }
        // Atteint 99 % de la baisse nécessaire pendant la fenêtre d'anticipation.
        self.attack = 1.0 - 0.01f32.powf(1.0 / n as f32);
        self.release = 1.0 - (-1.0 / (0.150 * sr)).exp();
    }

    pub fn reset(&mut self) {
        self.delay[0].fill(0.0);
        self.delay[1].fill(0.0);
        self.pos = 0;
        self.head = 0;
        self.tail = 0;
        self.t = 0;
        self.env = 1.0;
    }

    #[inline]
    fn window_max(&mut self, v: f32) -> f32 {
        let cap = self.dq_val.len() as u64;
        while self.tail > self.head && self.dq_val[((self.tail - 1) % cap) as usize] <= v {
            self.tail -= 1;
        }
        let slot = (self.tail % cap) as usize;
        self.dq_val[slot] = v;
        self.dq_idx[slot] = self.t;
        self.tail += 1;
        let oldest = self.t.saturating_sub(self.lookahead as u64);
        while self.dq_idx[(self.head % cap) as usize] < oldest {
            self.head += 1;
        }
        self.t += 1;
        self.dq_val[(self.head % cap) as usize]
    }

    #[inline]
    pub fn run(&mut self, l: f32, r: f32) -> (f32, f32) {
        let peak = self.window_max(l.abs().max(r.abs()));
        let target = if peak > self.ceiling { self.ceiling / peak } else { 1.0 };
        let coef = if target < self.env { self.attack } else { self.release };
        self.env += (target - self.env) * coef;

        let cap = self.delay[0].len();
        let read = (self.pos + cap - self.lookahead) % cap;
        let (dl, dr) = (self.delay[0][read], self.delay[1][read]);
        self.delay[0][self.pos] = l;
        self.delay[1][self.pos] = r;
        self.pos = (self.pos + 1) % cap;

        let c = self.ceiling;
        ((dl * self.env).clamp(-c, c), (dr * self.env).clamp(-c, c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limiter_never_exceeds_ceiling() {
        let mut lim = Limiter::new();
        lim.set(48_000.0);
        let mut x = 12345u32;
        for i in 0..96_000 {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let noise = (x >> 8) as f32 / (1u32 << 24) as f32 - 0.5;
            let burst = if (i / 4000) % 2 == 0 { 4.0 } else { 0.3 };
            let (l, r) = lim.run(noise * burst, -noise * burst);
            assert!(l.abs() <= 0.9661 && r.abs() <= 0.9661);
        }
    }

    #[test]
    fn limiter_is_transparent_below_ceiling() {
        let mut lim = Limiter::new();
        lim.set(48_000.0);
        let n = lim.lookahead;
        let input: Vec<f32> = (0..2000).map(|i| (i as f32 * 0.01).sin() * 0.5).collect();
        let out: Vec<f32> = input.iter().map(|&v| lim.run(v, v).0).collect();
        for i in n..2000 {
            assert!((out[i] - input[i - n]).abs() < 1e-6);
        }
    }

    #[test]
    fn compressor_narrows_the_gap_between_loud_and_quiet() {
        let mut c = Compressor::new();
        c.set(48_000.0, 1.0);
        let level = |c: &mut Compressor, amp: f32| {
            let mut out = 0.0f32;
            for i in 0..48_000 {
                let v = (i as f32 * 0.05).sin() * amp;
                let y = c.run(v, v).0.abs();
                if i >= 24_000 {
                    out = out.max(y); // régime établi seulement (après l'attaque)
                }
            }
            out
        };
        let quiet = level(&mut c, 0.02);
        let loud = level(&mut c, 0.8);
        // Entrée : 32 dB d'écart. Sortie : nettement moins.
        assert!(20.0 * (loud / quiet).log10() < 20.0);
    }
}
