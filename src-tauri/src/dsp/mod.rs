//! Chaîne de traitement :
//! préampli → égaliseur 10 bandes → basses → clarté → dynamique → 3D → ambiance
//! → balance / mono → volume (booster) → limiteur à anticipation.

mod biquad;
mod dynamics;
mod effects;

use std::sync::Arc;

use crate::params::{Params, BANDS, BAND_FREQS};
use biquad::{Coefs, State};
use dynamics::{Compressor, Limiter};
use effects::{Clarity, Reverb, Spatial};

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
    boost_target: f32,
    boost: f32,
    balance: (f32, f32),
    mono: bool,
    clarity: Clarity,
    compressor: Compressor,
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
            boost_target: 1.0,
            boost: 1.0,
            balance: (1.0, 1.0),
            mono: false,
            clarity: Clarity::new(),
            compressor: Compressor::new(),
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
        self.boost_target = db_to_gain(s.boost_db);
        self.balance = ((1.0 - s.balance).min(1.0), (1.0 + s.balance).min(1.0));
        self.mono = s.mono;
        self.clarity.set(sr, s.clarity);
        self.compressor.set(sr, s.dynamics);
        self.spatial.set(sr, s.width);
        self.reverb.set(sr, s.ambience);
        self.limiter.set(sr);
    }

    fn reset(&mut self) {
        self.eq_state = [[State::default(); BANDS]; 2];
        self.bass_state = [State::default(); 2];
        self.clarity.reset();
        self.compressor.reset();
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

        let mut in_peak = 0f32;
        let mut out_peak = 0f32;
        for frame in stereo.chunks_exact_mut(2) {
            in_peak = in_peak.max(frame[0].abs()).max(frame[1].abs());
            self.preamp += (self.preamp_target - self.preamp) * 0.002;
            self.boost += (self.boost_target - self.boost) * 0.002;
            let mut l = frame[0] * self.preamp;
            let mut r = frame[1] * self.preamp;

            for b in 0..BANDS {
                l = self.eq_state[0][b].run(&self.eq[b], l);
                r = self.eq_state[1][b].run(&self.eq[b], r);
            }
            l = self.bass_state[0].run(&self.bass, l);
            r = self.bass_state[1].run(&self.bass, r);

            (l, r) = self.clarity.run(l, r);
            (l, r) = self.compressor.run(l, r);
            (l, r) = self.spatial.run(l, r);
            (l, r) = self.reverb.run(l, r);

            if self.mono {
                let m = (l + r) * 0.5;
                (l, r) = (m, m);
            }
            l *= self.balance.0 * self.boost;
            r *= self.balance.1 * self.boost;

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
            out_peak = out_peak.max(l.abs()).max(r.abs());
        }
        self.params.report_levels(in_peak, out_peak);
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

    fn processor(s: Snapshot) -> Processor {
        let params = Arc::new(Params::new());
        params.store(&s);
        Processor::new(params)
    }

    #[test]
    fn flat_settings_pass_audio_through_with_lookahead_delay() {
        let mut p = processor(Snapshot::default());
        let input = sine(48_000.0, 440.0, 4800, 0.5);
        let mut buf = input.clone();
        p.process(&mut buf, 48_000.0);
        let delay = (48_000.0 * 0.003) as usize * 2; // 3 ms d'anticipation, en échantillons entrelacés
        for (a, b) in input.iter().zip(&buf[delay..]) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    #[test]
    fn eq_band_changes_level() {
        let mut s = Snapshot::default();
        s.eq_db[5] = -12.0; // 1 kHz
        let mut p = processor(s);
        let mut buf = sine(48_000.0, 1000.0, 48_000, 0.5);
        p.process(&mut buf, 48_000.0);
        let tail = &buf[48_000..];
        let ratio = rms(tail) / (0.5 / 2f32.sqrt());
        assert!((20.0 * ratio.log10() + 12.0).abs() < 0.5, "ratio {ratio}");
    }

    #[test]
    fn boost_makes_it_louder_without_clipping() {
        let input = sine(48_000.0, 220.0, 48_000, 0.3);
        let mut flat = input.clone();
        processor(Snapshot::default()).process(&mut flat, 48_000.0);
        let mut boosted = input.clone();
        processor(Snapshot { boost_db: 12.0, ..Snapshot::default() }).process(&mut boosted, 48_000.0);
        let gain_db = 20.0 * (rms(&boosted[48_000..]) / rms(&flat[48_000..])).log10();
        assert!(gain_db > 8.0, "seulement +{gain_db:.1} dB");
        assert!(boosted.iter().all(|v| v.abs() <= 0.9661));
    }

    #[test]
    fn mono_and_balance() {
        let mut stereo: Vec<f32> = (0..2000).flat_map(|i| [(i as f32 * 0.03).sin() * 0.4, 0.0]).collect();
        processor(Snapshot { mono: true, ..Snapshot::default() }).process(&mut stereo, 48_000.0);
        assert!(stereo.chunks(2).all(|f| (f[0] - f[1]).abs() < 1e-6));

        let mut right_only = sine(48_000.0, 300.0, 2000, 0.4);
        processor(Snapshot { balance: 1.0, ..Snapshot::default() }).process(&mut right_only, 48_000.0);
        assert!(right_only.chunks(2).all(|f| f[0] == 0.0));
        assert!(rms(&right_only) > 0.1);
    }

    #[test]
    fn everything_at_max_never_clips() {
        let s = Snapshot {
            preamp_db: 6.0,
            bass_db: 12.0,
            width: 1.0,
            ambience: 1.0,
            boost_db: 30.0,
            clarity: 1.0,
            dynamics: 1.0,
            balance: 0.0,
            mono: false,
            eq_db: [12.0; BANDS],
        };
        let mut buf = sine(44_100.0, 60.0, 44_100, 0.9);
        processor(s).process(&mut buf, 44_100.0);
        assert!(buf.iter().all(|v| v.is_finite() && v.abs() <= 0.9661));
    }
}
