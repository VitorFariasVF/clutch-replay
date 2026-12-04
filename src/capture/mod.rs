//! Captura de vídeo (Windows Graphics Capture + encoder por hardware), GPU e detecção do jogo.
pub mod detect;
pub mod gpu;
#[cfg(windows)]
pub mod win;
