//! Atalho global do clip manual, com dois modos escolhidos na tela de configuração:
//!
//! - "sistema": `RegisterHotKey`, a API do Windows feita para atalhos. O app não lê o
//!   teclado; o sistema avisa. Mais discreto para anticheat, mas a tecla escolhida
//!   deixa de chegar ao jogo enquanto o atalho estiver ativo.
//! - "leitura": consulta `GetAsyncKeyState` a cada 30 ms. A tecla continua chegando ao
//!   jogo, mas é o mesmo padrão de leitura de teclado que keyloggers usam.
use crate::{
    base::config::SharedCfg,
    base::events::{SharedGame, TriggerEvent},
};
use std::sync::{atomic::AtomicBool, mpsc::Sender, Arc};

/// (tecla, atalho ligado, modo "sistema"?) lidos da configuração atual.
fn settings(cfg: &SharedCfg) -> (i32, bool, bool) {
    let c = cfg.read().unwrap();
    (c.hotkey_vk, c.manual_enabled, c.hotkey_mode == "sistema")
}

#[cfg(windows)]
pub fn run(cfg: SharedCfg, game: SharedGame, tx: Sender<TriggerEvent>, freeze: Arc<AtomicBool>, stop: Arc<AtomicBool>) {
    use std::sync::atomic::Ordering::Relaxed;
    // Cada modo roda até a configuração pedir o outro (ou o motor parar); aí voltamos para cá e trocamos.
    while !stop.load(Relaxed) {
        if settings(&cfg).2 {
            run_system(&cfg, &game, &tx, &freeze, &stop);
        } else {
            run_polling(&cfg, &game, &tx, &freeze, &stop);
        }
    }
}

#[cfg(windows)]
fn fire(game: &SharedGame, tx: &Sender<TriggerEvent>, freeze: &AtomicBool) {
    use crate::base::events::{Game, Kind};
    // O clip manual vai para a pasta do jogo que estiver aberto.
    let g = game.lock().unwrap().unwrap_or(Game::Manual);
    // No PUBG, o mesmo atalho pede ao reconhecimento de tela para guardar os últimos quadros
    // (usados para calibrar os avisos na tela de configuração).
    if g == Game::Pubg {
        freeze.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let _ = tx.send(TriggerEvent::now(g, Kind::Manual));
}

/// Modo "sistema": RegisterHotKey + loop de mensagens. Retorna quando o modo muda.
#[cfg(windows)]
fn run_system(cfg: &SharedCfg, game: &SharedGame, tx: &Sender<TriggerEvent>, freeze: &AtomicBool, stop: &AtomicBool) {
    use windows::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    const ID: i32 = 1;
    unsafe {
        // Acorda a cada 0,5 s para reaplicar mudanças da tela de configuração;
        // fora isso a thread dorme esperando mensagens.
        let timer = SetTimer(None, 0, 500, None);
        let mut attempted: Option<i32> = None; // última tecla que tentamos registrar
        let mut registered = false;
        let mut msg = MSG::default();
        loop {
            let (vk, enabled, system) = settings(cfg);
            if !system || stop.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let want = enabled.then_some(vk);
            if want != attempted {
                if registered {
                    let _ = UnregisterHotKey(None, ID);
                    registered = false;
                }
                if let Some(vk) = want {
                    match RegisterHotKey(None, ID, MOD_NOREPEAT, vk as u32) {
                        Ok(()) => registered = true,
                        Err(e) => crate::clog!("[hotkey] não consegui registrar a tecla (já em uso por outro app?): {e}"),
                    }
                }
                attempted = want;
            }
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                break;
            }
            if msg.message == WM_HOTKEY {
                fire(game, tx, freeze);
            }
        }
        if registered {
            let _ = UnregisterHotKey(None, ID);
        }
        let _ = KillTimer(None, timer);
    }
}

/// Modo "leitura": consulta o estado da tecla. Retorna quando o modo muda.
#[cfg(windows)]
fn run_polling(cfg: &SharedCfg, game: &SharedGame, tx: &Sender<TriggerEvent>, freeze: &AtomicBool, stop: &AtomicBool) {
    use std::{thread::sleep, time::Duration};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let mut down = false;
    loop {
        let (vk, enabled, system) = settings(cfg);
        if system || stop.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let pressed = enabled && unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000 != 0;
        if pressed && !down {
            fire(game, tx, freeze);
        }
        down = pressed;
        sleep(Duration::from_millis(30));
    }
}

#[cfg(not(windows))]
pub fn run(cfg: SharedCfg, _: SharedGame, _: Sender<TriggerEvent>, _: Arc<AtomicBool>, _: Arc<AtomicBool>) {
    let _ = settings(&cfg);
    crate::clog!("[hotkey] só disponível no Windows");
}
