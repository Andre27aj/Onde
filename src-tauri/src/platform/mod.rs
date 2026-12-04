//! Capture et restitution du son, une implémentation par système.
//! Chaque `Backend` expose la même interface : new, start, stop, running,
//! error, output_name, outputs, cable_missing.

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
pub use mac::Backend;

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::{install_cable, Backend};

/// VB-CABLE n'existe que sous Windows.
#[cfg(not(windows))]
pub fn install_cable(_script: &std::path::Path) -> Result<(), String> {
    Err("Rien à installer sur ce système.".into())
}

#[cfg(not(any(target_os = "macos", windows)))]
mod unsupported {
    use std::sync::Arc;

    use crate::params::Params;

    pub struct Backend;

    impl Backend {
        pub const PLATFORM: &'static str = "autre";
        pub fn new(_params: Arc<Params>) -> Self {
            Self
        }
        pub fn start(&mut self, _output: Option<&str>) -> Result<(), String> {
            Err("Onde fonctionne sur macOS et Windows uniquement.".into())
        }
        pub fn stop(&mut self) {}
        pub fn running(&self) -> bool {
            false
        }
        pub fn error(&self) -> Option<String> {
            None
        }
        pub fn output_name(&self) -> String {
            String::new()
        }
        pub fn outputs(&self) -> Vec<String> {
            Vec::new()
        }
        pub fn cable_missing(&self) -> bool {
            false
        }
    }
}
#[cfg(not(any(target_os = "macos", windows)))]
pub use unsupported::Backend;
