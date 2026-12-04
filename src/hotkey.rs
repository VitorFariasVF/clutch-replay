//! Hotkey global por polling de GetAsyncKeyState (30 ms, custo desprezível).
//! Não precisa de hook nem de loop de mensagens e funciona com o jogo em foco.
use crate::{config::SharedCfg, events::{SharedGame, TriggerEvent}};
use std::sync::mpsc::Sender;

#[cfg(windows)]
pub fn run(cfg: SharedCfg, game: SharedGame, tx: Sender<TriggerEvent>) {
    use crate::events::{Game, Kind};
    use std::{thread::sleep, time::Duration};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let mut down = false;
    loop {
        let (vk, enabled) = { let c = cfg.read().unwrap(); (c.hotkey_vk, c.manual_enabled) };
        let pressed = enabled && unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000 != 0;
        if pressed && !down {
            // O clip manual vai para a pasta do jogo que estiver aberto.
            let g = game.lock().unwrap().unwrap_or(Game::Manual);
            let _ = tx.send(TriggerEvent::now(g, Kind::Manual));
        }
        down = pressed;
        sleep(Duration::from_millis(30));
    }
}

#[cfg(not(windows))]
pub fn run(_: SharedCfg, _: SharedGame, _: Sender<TriggerEvent>) {
    eprintln!("[hotkey] só disponível no Windows");
}
