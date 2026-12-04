//! Dispositivos de áudio para a tela de configuração.
use serde::Serialize;

pub mod mixer;
#[cfg(windows)]
pub mod win;

#[derive(Debug, Clone, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
}

#[cfg(windows)]
pub fn list_capture_devices() -> Vec<Device> {
    crate::audio::win::list_capture_devices()
}

#[cfg(not(windows))]
pub fn list_capture_devices() -> Vec<Device> {
    vec![]
}

/// Grava `secs` do microfone e devolve mono 16 kHz (formato do detector de voz).
#[cfg(windows)]
pub fn record_voice_sample(device: &str, secs: f32) -> anyhow::Result<Vec<f32>> {
    crate::audio::win::record_mic(device, secs)
}

#[cfg(not(windows))]
pub fn record_voice_sample(_device: &str, _secs: f32) -> anyhow::Result<Vec<f32>> {
    Err(anyhow::anyhow!("a gravação do microfone só existe no Windows"))
}
