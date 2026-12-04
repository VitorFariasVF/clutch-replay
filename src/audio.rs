//! Dispositivos de áudio para a tela de configuração.
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
}

#[cfg(windows)]
pub fn list_capture_devices() -> Vec<Device> {
    crate::win_audio::list_capture_devices()
}

#[cfg(not(windows))]
pub fn list_capture_devices() -> Vec<Device> {
    vec![]
}
