//! Windows : le son de tout le PC passe par VB-CABLE (pilote gratuit de VB-Audio).
//!
//! 1. Onde choisit « CABLE Input » comme sortie par défaut de Windows : les apps
//!    y envoient leur son.
//! 2. Onde lit « CABLE Output » (l'autre bout du câble), applique les effets et
//!    joue le résultat sur la vraie sortie (haut-parleurs, casque…).
//! 3. À l'arrêt, Onde remet la vraie sortie par défaut.

mod endpoints;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::dsp::Processor;
use crate::params::Params;

const CABLE_RENDER: &str = "CABLE Input";
const CABLE_CAPTURE: &str = "CABLE Output";
const MAX_FRAMES: usize = 16_384;

fn is_cable(name: &str) -> bool {
    name.contains(CABLE_RENDER) || name.contains("VB-Audio")
}

pub struct Backend {
    params: Arc<Params>,
    worker: Option<(mpsc::Sender<()>, JoinHandle<()>)>,
    failed: Arc<AtomicBool>,
    output: String,
    restore_id: Option<String>,
}

impl Backend {
    pub const PLATFORM: &'static str = "windows";

    pub fn new(params: Arc<Params>) -> Self {
        let backend = Self {
            params,
            worker: None,
            failed: Arc::new(AtomicBool::new(false)),
            output: String::new(),
            restore_id: None,
        };
        // Si Onde s'est arrêté brutalement la dernière fois, Windows est resté sur
        // VB-CABLE (donc muet) : on remet une vraie sortie.
        backend.restore_real_default();
        backend
    }

    fn restore_real_default(&self) {
        let Ok(eps) = endpoints::render_endpoints() else { return };
        let Ok(default_id) = endpoints::default_render_id() else { return };
        let default_is_cable = eps.iter().any(|e| e.id == default_id && is_cable(&e.name));
        if default_is_cable {
            if let Some(real) = eps.iter().find(|e| !is_cable(&e.name)) {
                let _ = endpoints::set_default(&real.id);
            }
        }
    }

    pub fn start(&mut self, wanted: Option<&str>) -> Result<(), String> {
        if self.worker.is_some() {
            return Ok(());
        }
        let eps = endpoints::render_endpoints().map_err(|e| format!("Liste des sorties illisible : {e}"))?;
        let cable = eps
            .iter()
            .find(|e| e.name.contains(CABLE_RENDER))
            .ok_or("VB-CABLE n'est pas installé. Installe-le (vb-audio.com/Cable), redémarre le PC, puis rallume Onde.")?;
        let default_id = endpoints::default_render_id().ok();
        let real = wanted
            .and_then(|w| eps.iter().find(|e| e.name == w && !is_cable(&e.name)))
            .or_else(|| {
                default_id
                    .as_deref()
                    .and_then(|id| eps.iter().find(|e| e.id == id && !is_cable(&e.name)))
            })
            .or_else(|| eps.iter().find(|e| !is_cable(&e.name)))
            .ok_or("Aucune vraie sortie audio (haut-parleurs, casque) n'est branchée.")?
            .clone();

        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
        let params = self.params.clone();
        let failed = self.failed.clone();
        failed.store(false, Ordering::Relaxed);
        let out_name = real.name.clone();
        // Les flux cpal ne peuvent pas changer de fil : ils vivent tous dans celui-ci.
        let handle = std::thread::Builder::new()
            .name("onde-audio".into())
            .spawn(move || match open_streams(&out_name, params, failed) {
                Ok(streams) => {
                    let _ = ready_tx.send(Ok(()));
                    let _ = stop_rx.recv();
                    drop(streams);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            })
            .map_err(|e| e.to_string())?;

        match ready_rx.recv() {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                let _ = handle.join();
                return Err(e);
            }
            Err(_) => {
                let _ = handle.join();
                return Err("Le fil audio s'est arrêté au démarrage.".into());
            }
        }

        if let Err(e) = endpoints::set_default(&cable.id) {
            let _ = stop_tx.send(());
            let _ = handle.join();
            return Err(format!("Impossible de choisir VB-CABLE comme sortie : {e}"));
        }
        self.restore_id = Some(real.id);
        self.output = real.name;
        self.worker = Some((stop_tx, handle));
        Ok(())
    }

    pub fn stop(&mut self) {
        if let Some((stop_tx, handle)) = self.worker.take() {
            if let Some(id) = self.restore_id.take() {
                let _ = endpoints::set_default(&id);
            }
            let _ = stop_tx.send(());
            let _ = handle.join();
        }
    }

    pub fn running(&self) -> bool {
        self.worker.is_some() && !self.failed.load(Ordering::Relaxed)
    }

    pub fn error(&self) -> Option<String> {
        (self.worker.is_some() && self.failed.load(Ordering::Relaxed))
            .then(|| "La sortie audio a été débranchée. Éteins puis rallume Onde.".to_string())
    }

    pub fn output_name(&self) -> String {
        if self.worker.is_some() {
            return self.output.clone();
        }
        endpoints::default_render_id()
            .ok()
            .and_then(|id| {
                endpoints::render_endpoints()
                    .ok()?
                    .into_iter()
                    .find(|e| e.id == id)
                    .map(|e| e.name)
            })
            .unwrap_or_default()
    }

    pub fn outputs(&self) -> Vec<String> {
        endpoints::render_endpoints()
            .unwrap_or_default()
            .into_iter()
            .map(|e| e.name)
            .filter(|n| !is_cable(n))
            .collect()
    }

    pub fn cable_missing(&self) -> bool {
        match endpoints::render_endpoints() {
            Ok(eps) => !eps.iter().any(|e| e.name.contains(CABLE_RENDER)),
            Err(_) => false,
        }
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---------------------------------------------------------------- Installation de VB-CABLE

/// Lance `install-vbcable.ps1` en administrateur (Windows affiche sa demande
/// d'autorisation) et attend la fin.
pub fn install_cable(script: &std::path::Path) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    let verb = wide("runas");
    let file = wide("powershell.exe");
    let params = wide(&format!(
        "-NoProfile -ExecutionPolicy Bypass -File \"{}\"",
        script.display()
    ));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).map_err(|_| "Installation annulée.".to_string())?;
        if info.hProcess.is_invalid() {
            return Ok(());
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        match code {
            0 => Ok(()),
            2 => Err("VB-CABLE est installé : redémarre le PC pour terminer, puis rallume Onde.".into()),
            _ => Err("L'installation de VB-CABLE a échoué. Vérifie la connexion internet et réessaie.".into()),
        }
    }
}

// ---------------------------------------------------------------- Flux audio

/// Conversion de fréquence linéaire, si le câble et la sortie n'ont pas la même.
struct Resampler {
    step: f32,
    pos: f32,
    prev: (f32, f32),
}

impl Resampler {
    fn new(in_rate: f32, out_rate: f32) -> Self {
        Self { step: in_rate / out_rate, pos: 0.0, prev: (0.0, 0.0) }
    }

    #[inline]
    fn push(&mut self, l: f32, r: f32, mut emit: impl FnMut(f32, f32)) {
        if (self.step - 1.0).abs() < 1e-6 {
            emit(l, r);
            return;
        }
        while self.pos <= 1.0 {
            let t = self.pos;
            emit(self.prev.0 + (l - self.prev.0) * t, self.prev.1 + (r - self.prev.1) * t);
            self.pos += self.step;
        }
        self.pos -= 1.0;
        self.prev = (l, r);
    }
}

fn open_streams(
    out_name: &str,
    params: Arc<Params>,
    failed: Arc<AtomicBool>,
) -> Result<(cpal::Stream, cpal::Stream), String> {
    let host = cpal::default_host();
    let input = host
        .input_devices()
        .map_err(|e| e.to_string())?
        .find(|d| d.name().map(|n| n.contains(CABLE_CAPTURE)).unwrap_or(false))
        .ok_or("Entrée « CABLE Output » introuvable : réinstalle VB-CABLE.")?;
    let output = host
        .output_devices()
        .map_err(|e| e.to_string())?
        .find(|d| d.name().map(|n| n == out_name).unwrap_or(false))
        .ok_or_else(|| format!("Sortie « {out_name} » introuvable."))?;

    let in_cfg = input.default_input_config().map_err(|e| e.to_string())?;
    let out_cfg = output.default_output_config().map_err(|e| e.to_string())?;
    if in_cfg.sample_format() != cpal::SampleFormat::F32 || out_cfg.sample_format() != cpal::SampleFormat::F32 {
        return Err("Format audio non pris en charge (32 bits flottant attendu).".into());
    }
    let in_rate = in_cfg.sample_rate().0 as f32;
    let out_rate = out_cfg.sample_rate().0 as f32;
    let in_ch = in_cfg.channels() as usize;
    let out_ch = out_cfg.channels() as usize;

    // Une seconde de marge ; on vise ~30 ms de latence.
    let (mut producer, mut consumer) = rtrb::RingBuffer::<f32>::new(out_rate as usize * 2);
    let target = (out_rate * 0.03) as usize * 2;

    let mut resampler = Resampler::new(in_rate, out_rate);
    let failed_in = failed.clone();
    let in_stream = input
        .build_input_stream(
            &in_cfg.config(),
            move |data: &[f32], _| {
                for frame in data.chunks_exact(in_ch) {
                    let l = frame[0];
                    let r = if in_ch > 1 { frame[1] } else { l };
                    resampler.push(l, r, |a, b| {
                        if producer.slots() >= 2 {
                            let _ = producer.push(a);
                            let _ = producer.push(b);
                        }
                    });
                }
            },
            move |e| {
                eprintln!("onde: entrée VB-CABLE : {e}");
                failed_in.store(true, Ordering::Relaxed);
            },
            None,
        )
        .map_err(|e| e.to_string())?;

    let mut processor = Processor::new(params);
    let mut scratch = vec![0.0f32; MAX_FRAMES * 2];
    let mut primed = false;
    let out_stream = output
        .build_output_stream(
            &out_cfg.config(),
            move |data: &mut [f32], _| {
                let frames = (data.len() / out_ch).min(MAX_FRAMES);
                let wanted = frames * 2;

                // Dérive d'horloge : si trop de son s'accumule, on jette l'excédent.
                let available = consumer.slots();
                if available > target * 4 {
                    let excess = (available - target) & !1;
                    if let Ok(chunk) = consumer.read_chunk(excess) {
                        chunk.commit_all();
                    }
                }
                if !primed && consumer.slots() >= target {
                    primed = true;
                }

                let buf = &mut scratch[..wanted];
                let mut got = 0;
                if primed {
                    let n = consumer.slots().min(wanted) & !1;
                    if let Ok(chunk) = consumer.read_chunk(n) {
                        let (a, b) = chunk.as_slices();
                        buf[..a.len()].copy_from_slice(a);
                        buf[a.len()..a.len() + b.len()].copy_from_slice(b);
                        got = a.len() + b.len();
                        chunk.commit_all();
                    }
                    if got < wanted {
                        primed = false; // trou : on se recale sur ~30 ms
                    }
                }
                buf[got..].fill(0.0);

                processor.process(buf, out_rate);

                for (i, frame) in data.chunks_exact_mut(out_ch).enumerate() {
                    frame.fill(0.0);
                    if i >= frames {
                        continue;
                    }
                    if out_ch >= 2 {
                        frame[0] = buf[2 * i];
                        frame[1] = buf[2 * i + 1];
                    } else {
                        frame[0] = 0.5 * (buf[2 * i] + buf[2 * i + 1]);
                    }
                }
            },
            move |e| {
                eprintln!("onde: sortie : {e}");
                failed.store(true, Ordering::Relaxed);
            },
            None,
        )
        .map_err(|e| e.to_string())?;

    in_stream.play().map_err(|e| e.to_string())?;
    out_stream.play().map_err(|e| e.to_string())?;
    Ok((in_stream, out_stream))
}

#[cfg(test)]
mod tests {
    use super::Resampler;

    #[test]
    fn resampler_ratio_is_right() {
        let mut r = Resampler::new(48_000.0, 44_100.0);
        let mut n = 0;
        for _ in 0..48_000 {
            r.push(0.0, 0.0, |_, _| n += 1);
        }
        assert!((n as i32 - 44_100).abs() <= 2, "{n}");
    }
}
