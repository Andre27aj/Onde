//! Mac : pont vers tap.m (taps Core Audio + périphérique agrégé privé).

use std::ffi::{c_char, c_void, CStr};
use std::sync::Arc;

use crate::dsp::Processor;
use crate::params::Params;

type RenderFn = extern "C" fn(ctx: *mut c_void, stereo: *mut f32, frames: u32, sample_rate: f64);

extern "C" {
    fn onde_start(render: RenderFn, ctx: *mut c_void, error: *mut c_char, error_len: usize) -> i32;
    fn onde_stop();
    fn onde_is_active() -> i32;
    fn onde_output_name(buf: *mut c_char, len: usize);
    fn onde_last_error(buf: *mut c_char, len: usize);
}

/// Appelé par le fil audio de Core Audio.
extern "C" fn render(ctx: *mut c_void, stereo: *mut f32, frames: u32, sample_rate: f64) {
    // SAFETY : `ctx` est le Processor créé dans `start` ; il n'est libéré qu'après
    // `onde_stop`, qui arrête le fil audio avant de rendre la main.
    let processor = unsafe { &mut *(ctx as *mut Processor) };
    let buf = unsafe { std::slice::from_raw_parts_mut(stereo, frames as usize * 2) };
    processor.process(buf, sample_rate as f32);
}

fn read_c(f: unsafe extern "C" fn(*mut c_char, usize)) -> String {
    let mut buf = [0 as c_char; 256];
    unsafe {
        f(buf.as_mut_ptr(), buf.len());
        CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
    }
}

pub struct Backend {
    params: Arc<Params>,
    processor: *mut Processor,
}

// Le pointeur n'est touché que par le fil audio entre start et stop.
unsafe impl Send for Backend {}

impl Backend {
    pub const PLATFORM: &'static str = "mac";

    pub fn new(params: Arc<Params>) -> Self {
        Self { params, processor: std::ptr::null_mut() }
    }

    pub fn start(&mut self, _output: Option<&str>) -> Result<(), String> {
        if !self.processor.is_null() {
            return Ok(());
        }
        let processor = Box::into_raw(Box::new(Processor::new(self.params.clone())));
        let mut err = [0 as c_char; 256];
        let rc = unsafe { onde_start(render, processor as *mut c_void, err.as_mut_ptr(), err.len()) };
        if rc != 0 {
            unsafe { drop(Box::from_raw(processor)) };
            let msg = unsafe { CStr::from_ptr(err.as_ptr()) }.to_string_lossy().into_owned();
            return Err(if msg.is_empty() { "Démarrage impossible".into() } else { msg });
        }
        self.processor = processor;
        Ok(())
    }

    pub fn stop(&mut self) {
        if self.processor.is_null() {
            return;
        }
        unsafe {
            onde_stop();
            drop(Box::from_raw(self.processor));
        }
        self.processor = std::ptr::null_mut();
    }

    pub fn running(&self) -> bool {
        !self.processor.is_null() && unsafe { onde_is_active() } != 0
    }

    /// Erreur d'un redémarrage automatique (changement de sortie) s'il a échoué.
    pub fn error(&self) -> Option<String> {
        if self.processor.is_null() || self.running() {
            return None;
        }
        let e = read_c(onde_last_error);
        (!e.is_empty()).then_some(e)
    }

    pub fn output_name(&self) -> String {
        read_c(onde_output_name)
    }

    /// Sur Mac, Onde suit toujours la sortie choisie dans Réglages Système > Son.
    pub fn outputs(&self) -> Vec<String> {
        Vec::new()
    }

    pub fn cable_missing(&self) -> bool {
        false
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.stop();
    }
}
