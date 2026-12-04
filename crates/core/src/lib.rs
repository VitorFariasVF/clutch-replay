//! # clutch-core: o motor do Clutch Replay, sem interface de usuário
//!
//! Captura (Windows Graphics Capture + encoder por hardware), buffer em RAM, áudio, gatilhos
//! (LoL, CS2, PUBG, tecla, voz), partidas e clips. Qualquer aplicativo pode usar este motor
//! com a própria interface:
//!
//! ```no_run
//! use clutch_core::{base::config::{config_path, Config}, Engine};
//! let path = config_path();
//! let engine = Engine::start(Config::load(&path).unwrap(), path, None);
//! engine.clip_now();                      // pede um clip manual
//! let lib = clutch_core::library::scan(&engine.config()); // lista partidas e clips
//! # let _ = lib;
//! engine.wait();                          // bloqueia até `engine.shutdown()`
//! ```
//!
//! - [`engine`]: `Engine`, `Notice` (avisos para a sua interface).
//! - [`overlay`]: avisos na tela ("Partida iniciada", "Partida encerrada").
//! - [`setup`]: a API de configuração (estado, presets, voz, PUBG, GPU, CS2).
//!
//! Guia completo: `docs/EMBUTIR.md`.
//! - [`library`]: ler, abrir e apagar partidas e clips gravados.
//! - [`base`]: configuração, saúde das fontes, dados crus.
//! - `capture`, `clips`, `audio`, `triggers`: peças internas do motor, sem garantia de estabilidade.
//!   Use `Engine` em vez delas.
//! - A captura e o áudio só existem no Windows; no resto o motor compila, mas não grava.
#[doc(hidden)]
pub mod audio;
pub mod base;
#[doc(hidden)]
pub mod capture;
#[doc(hidden)]
pub mod clips;
pub mod engine;
pub mod library;
pub mod overlay;
pub mod setup;
#[doc(hidden)]
pub mod triggers;

pub use engine::{Engine, Notice};
