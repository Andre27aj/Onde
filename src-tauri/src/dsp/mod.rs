//! Chaîne de traitement : préampli → égaliseur 10 bandes → basses → 3D → ambiance → limiteur.

mod biquad;
mod effects;

use std::sync::Arc;

use crate::params::{Params, BANDS, BAND_FREQS};
use biquad::{Coefs, State};
use effects::{Limiter, Reverb, Spatial};

const EQ_Q: f32 = 1.41;
const BASS_FREQ: f32 = 90.0;

fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Traite un son stéréo entrelacé (G, D, G, D…). Vit dans le fil audio :
/// aucune allocation ni verrou dans `process`.
pub struct Processor {
    params: Arc<Params>,
    generation: u64,
    sample_rate: f32,
    eq: [Coefs; BANDS],
    eq_state: [[State; BANDS]; 2],
    bass: Coefs,
    bass_state: [State; 2],
    preamp_target: f32,
    preamp: f32,
    spatial: Spatial,
    reverb: Reverb,
    limiter: Limiter,
}

impl Processor {
    pub fn new(params: Arc<Params>) -> Self {
        Self {
            params,
            generation: 0,
            sample_rate: 0.0,
            eq: [Coefs::identity(); BANDS],
            eq_state: [[State::default(); BANDS]; 2],
            bass: Coefs::identity(),
            bass_state: [State::default(); 2],
            preamp_target: 1.0,
            preamp: 1.0,
            spatial: Spatial::new(),
            reverb: Reverb::new(),
            limiter: Limiter::new(),
        }
    }

    fn refresh(&mut self, sr: f32) {
        let s = self.params.snapshot();
        self.sample_rate = sr;
        for b in 0..BANDS {
            self.eq[b] = Coefs::peaking(sr, BAND_FREQS[b], EQ_Q, s.eq_db[b]);
        }
        self.bass = Coefs::low_shelf(sr, BASS_FREQ, s.bass_db);
        self.preamp_target = db_to_gain(s.preamp_db);
        self.spatial.set(sr, s.width);
        self.reverb.set(sr, s.ambience);
        self.limiter.set(sr);
    }

    fn reset(&mut self) {
        self.eq_state = [[State::default(); BANDS]; 2];
        self.bass_state = [State::default(); 2];
        self.spatial.reset();
        self.reverb.reset();
        self.limiter.reset();
    }

    pub fn process(&mut self, stereo: &mut [f32], sample_rate: f32) {
        if sample_rate <= 0.0 {
            return;
        }
        let generation = self.params.generation();
        if generation != self.generation || sample_rate != self.sample_rate {
            self.generation = generation;
            self.refresh(sample_rate);
        }

        for frame in stereo.chunks_exact_mut(2) {
            self.preamp += (self.preamp_target - self.preamp) * 0.002;
            let mut l = frame[0] * self.preamp;
            let mut r = frame[1] * self.preamp;

            for b in 0..BANDS {
                l = self.eq_state[0][b].run(&self.eq[b], l);
                r = self.eq_state[1][b].run(&self.eq[b], r);
            }
            l = self.bass_state[0].run(&self.bass, l);
            r = self.bass_state[1].run(&self.bass, r);

            (l, r) = self.spatial.run(l, r);
            (l, r) = self.reverb.run(l, r);
            (l, r) = self.limiter.run(l, r);

            if !l.is_finite() || !r.is_finite() {
                // Ne devrait jamais arriver ; si un filtre s'emballe, on repart de zéro
                // plutôt que d'envoyer du bruit dans les oreilles.
                self.reset();
                l = 0.0;
                r = 0.0;
            }
            frame[0] = l;
            frame[1] = r;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::Snapshot;

    fn sine(sr: f32, f: f32, frames: usize, amp: f32) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let v = (2.0 * std::f32::consts::PI * f * i as f32 / sr).sin() * amp;
                [v, v]
            })
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn flat_settings_pass_audio_through() {
        let params = Arc::new(Params::new());
        let mut p = Processor::new(params);
        let input = sine(48_000.0, 440.0, 4800, 0.5);
        let mut buf = input.clone();
        p.process(&mut buf, 48_000.0);
        for (a, b) in input.iter().zip(&buf) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    #[test]
    fn eq_band_changes_level() {
        let params = Arc::new(Params::new());
        let mut s = Snapshot::default();
        s.eq_db[5] = -12.0; // 1 kHz
        params.store(&s);
        let mut p = Processor::new(params);
        let mut buf = sine(48_000.0, 1000.0, 48_000, 0.5);
        p.process(&mut buf, 48_000.0);
        let tail = &buf[48_000..];
        let ratio = rms(tail) / (0.5 / 2f32.sqrt());
        assert!((20.0 * ratio.log10() + 12.0).abs() < 0.5, "ratio {ratio}");
    }

    #[test]
    fn loud_boost_never_clips() {
        let params = Arc::new(Params::new());
        let s = Snapshot { preamp_db: 6.0, bass_db: 12.0, width: 1.0, ambience: 1.0, eq_db: [12.0; BANDS] };
        params.store(&s);
        let mut p = Processor::new(params);
        let mut buf = sine(44_100.0, 60.0, 44_100, 0.9);
        p.process(&mut buf, 44_100.0);
        assert!(buf.iter().all(|v| v.is_finite() && v.abs() <= 0.9661));
    }
}
