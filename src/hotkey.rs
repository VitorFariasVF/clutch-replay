//! Atalho global do clip manual via `RegisterHotKey`, a API do Windows feita para isso.
//! O sistema avisa quando a tecla é pressionada; o app não lê o teclado nem consulta
//! o estado das teclas (como faria um keylogger). Efeito: a tecla escolhida deixa de
//! chegar ao jogo/outros apps enquanto o atalho estiver ativo.
use crate::{config::SharedCfg, events::{SharedGame, TriggerEvent}};
use std::sync::mpsc::Sender;

#[cfg(windows)]
pub fn run(cfg: SharedCfg, game: SharedGame, tx: Sender<TriggerEvent>) {
    use crate::events::{Game, Kind};
    use windows::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    const ID: i32 = 1;
    unsafe {
        // Acorda a cada 0,5 s para reaplicar mudanças da tela de configuração;
        // fora isso a thread dorme esperando mensagens.
        SetTimer(None, 0, 500, None);
        let mut attempted: Option<i32> = None; // última tecla que tentamos registrar
        let mut registered = false;
        let mut msg = MSG::default();
        loop {
            let want = { let c = cfg.read().unwrap(); c.manual_enabled.then_some(c.hotkey_vk) };
            if want != attempted {
                if registered {
                    let _ = UnregisterHotKey(None, ID);
                    registered = false;
                }
                if let Some(vk) = want {
                    match RegisterHotKey(None, ID, MOD_NOREPEAT, vk as u32) {
                        Ok(()) => registered = true,
                        Err(e) => eprintln!("[hotkey] não consegui registrar a tecla (já em uso por outro app?): {e}"),
                    }
                }
                attempted = want;
            }
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                break;
            }
            if msg.message == WM_HOTKEY {
                // O clip manual vai para a pasta do jogo que estiver aberto.
                let g = game.lock().unwrap().unwrap_or(Game::Manual);
                let _ = tx.send(TriggerEvent::now(g, Kind::Manual));
            }
        }
    }
}

#[cfg(not(windows))]
pub fn run(_: SharedCfg, _: SharedGame, _: Sender<TriggerEvent>) {
    eprintln!("[hotkey] só disponível no Windows");
}
