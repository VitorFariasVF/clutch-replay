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

/// Abre ou fecha a partida do jogo sem reconhecimento. `None` = não há um desses aberto;
/// senão, se a partida ficou aberta.
pub fn toggle_match(game: &SharedGame, tx: &Sender<TriggerEvent>, open: &AtomicBool) -> Option<bool> {
    use crate::base::events::{Game, Kind};
    let Some(g @ Game::Other(_)) = *game.lock().unwrap() else { return None };
    // Muda aqui para dois toques seguidos não mandarem dois inícios.
    let started = !open.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
    let _ = tx.send(TriggerEvent::now(g, if started { Kind::MatchStart } else { Kind::MatchEnd }));
    Some(started)
}

/// A tecla de partida só vale com um jogo sem reconhecimento aberto, para não tomar a tecla
/// dos outros programas. A tecla do clip tem prioridade se forem iguais.
fn match_key(cfg: &SharedCfg, game: &SharedGame) -> Option<i32> {
    let c = cfg.read().unwrap();
    let other = matches!(*game.lock().unwrap(), Some(crate::base::events::Game::Other(_)));
    (other && c.match_hotkey_vk != 0 && !(c.manual_enabled && c.match_hotkey_vk == c.hotkey_vk)).then_some(c.match_hotkey_vk)
}

/// Som curto: dentro do jogo é o único retorno quando os avisos na tela estão desligados.
#[cfg(windows)]
fn fire_match(game: &SharedGame, tx: &Sender<TriggerEvent>, open: &AtomicBool) {
    use windows::Win32::{System::Diagnostics::Debug::MessageBeep, UI::WindowsAndMessaging::{MB_ICONASTERISK, MB_ICONHAND}};
    if let Some(started) = toggle_match(game, tx, open) {
        unsafe {
            let _ = MessageBeep(if started { MB_ICONASTERISK } else { MB_ICONHAND });
        }
    }
}

/// (tecla, atalho ligado, modo "sistema"?) lidos da configuração atual.
fn settings(cfg: &SharedCfg) -> (i32, bool, bool) {
    let c = cfg.read().unwrap();
    (c.hotkey_vk, c.manual_enabled, c.hotkey_mode == "sistema")
}

#[cfg(windows)]
pub fn run(cfg: SharedCfg, game: SharedGame, tx: Sender<TriggerEvent>, freeze: Arc<AtomicBool>, stop: Arc<AtomicBool>, open: Arc<AtomicBool>) {
    use std::sync::atomic::Ordering::Relaxed;
    // Cada modo roda até a configuração pedir o outro (ou o motor parar); aí voltamos para cá e trocamos.
    while !stop.load(Relaxed) {
        if settings(&cfg).2 {
            run_system(&cfg, &game, &tx, &freeze, &stop, &open);
        } else {
            run_polling(&cfg, &game, &tx, &freeze, &stop, &open);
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
fn run_system(cfg: &SharedCfg, game: &SharedGame, tx: &Sender<TriggerEvent>, freeze: &AtomicBool, stop: &AtomicBool, open: &AtomicBool) {
    use windows::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    const ID: i32 = 1;
    const MATCH_ID: i32 = 2;
    unsafe {
        // Acorda a cada 0,5 s para reaplicar mudanças da tela de configuração;
        // fora isso a thread dorme esperando mensagens.
        let timer = SetTimer(None, 0, 500, None);
        let mut attempted: Option<i32> = None; // última tecla que tentamos registrar
        let mut registered = false;
        let mut match_registered: Option<i32> = None;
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
            let want_match = match_key(cfg, game);
            if want_match != match_registered {
                if match_registered.is_some() {
                    let _ = UnregisterHotKey(None, MATCH_ID);
                }
                if let Some(vk) = want_match {
                    if let Err(e) = RegisterHotKey(None, MATCH_ID, MOD_NOREPEAT, vk as u32) {
                        crate::clog!("[hotkey] não consegui registrar a tecla de partida: {e}");
                    }
                }
                match_registered = want_match;
            }
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                break;
            }
            if msg.message == WM_HOTKEY {
                if msg.wParam.0 == MATCH_ID as usize {
                    fire_match(game, tx, open);
                } else {
                    fire(game, tx, freeze);
                }
            }
        }
        if registered {
            let _ = UnregisterHotKey(None, ID);
        }
        if match_registered.is_some() {
            let _ = UnregisterHotKey(None, MATCH_ID);
        }
        let _ = KillTimer(None, timer);
    }
}

/// Modo "leitura": consulta o estado da tecla. Retorna quando o modo muda.
#[cfg(windows)]
fn run_polling(cfg: &SharedCfg, game: &SharedGame, tx: &Sender<TriggerEvent>, freeze: &AtomicBool, stop: &AtomicBool, open: &AtomicBool) {
    use std::{thread::sleep, time::Duration};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let mut down = false;
    let mut match_down = false;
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
        let held = match_key(cfg, game).is_some_and(|vk| unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000 != 0);
        if held && !match_down {
            fire_match(game, tx, open);
        }
        match_down = held;
        sleep(Duration::from_millis(30));
    }
}

#[cfg(not(windows))]
pub fn run(cfg: SharedCfg, _: SharedGame, _: Sender<TriggerEvent>, _: Arc<AtomicBool>, _: Arc<AtomicBool>, _: Arc<AtomicBool>) {
    let _ = settings(&cfg);
    crate::clog!("[hotkey] só disponível no Windows");
}
