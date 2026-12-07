//! Atalhos globais, com dois modos escolhidos na tela de configuração:
//!
//! - "sistema": `RegisterHotKey`, a API do Windows feita para atalhos. O app não lê o
//!   teclado; o sistema avisa. Mais discreto para anticheat, mas a tecla escolhida
//!   deixa de chegar ao jogo enquanto o atalho estiver ativo.
//! - "leitura": consulta `GetAsyncKeyState` a cada 30 ms. A tecla continua chegando ao
//!   jogo, mas é o mesmo padrão de leitura de teclado que keyloggers usam.
//!
//! As teclas: clip manual (sempre), início e fim de partida (jogo sem reconhecimento aberto),
//! clip longo e marcador (qualquer jogo aberto). Só ficam registradas quando valem, para não
//! tomar a tecla dos outros programas.
use crate::{
    base::config::SharedCfg,
    base::events::{Game, Kind, SharedGame, TriggerEvent},
};
use std::sync::{atomic::AtomicBool, mpsc::Sender, Arc};

const CLIP: i32 = 1;
const MATCH: i32 = 2;
const LONG: i32 = 3;
const MARKER: i32 = 4;

/// Abre ou fecha a partida do jogo sem reconhecimento. `None` = não há um desses aberto;
/// senão, se a partida ficou aberta.
pub fn toggle_match(game: &SharedGame, tx: &Sender<TriggerEvent>, open: &AtomicBool) -> Option<bool> {
    let Some(g @ Game::Other(_)) = *game.lock().unwrap() else { return None };
    // Muda aqui para dois toques seguidos não mandarem dois inícios.
    let started = !open.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
    let _ = tx.send(TriggerEvent::now(g, if started { Kind::MatchStart } else { Kind::MatchEnd }));
    Some(started)
}

/// (modo "sistema"?) lido da configuração atual.
fn system_mode(cfg: &SharedCfg) -> bool {
    cfg.read().unwrap().hotkey_mode == "sistema"
}

/// As teclas que valem agora: (função, tecla). Uma tecla repetida fica só com a primeira função.
fn wanted(cfg: &SharedCfg, game: &SharedGame) -> Vec<(i32, i32)> {
    let c = cfg.read().unwrap();
    let g = *game.lock().unwrap();
    let candidates = [
        (CLIP, if c.manual_enabled { c.hotkey_vk } else { 0 }),
        (MATCH, if matches!(g, Some(Game::Other(_))) { c.match_hotkey_vk } else { 0 }),
        (LONG, if g.is_some() { c.long_hotkey_vk } else { 0 }),
        (MARKER, if g.is_some() { c.marker_hotkey_vk } else { 0 }),
    ];
    let mut keys: Vec<(i32, i32)> = Vec::new();
    for (id, vk) in candidates {
        if vk != 0 && !keys.iter().any(|k| k.1 == vk) {
            keys.push((id, vk));
        }
    }
    keys
}

#[cfg(windows)]
pub fn run(cfg: SharedCfg, game: SharedGame, tx: Sender<TriggerEvent>, freeze: Arc<AtomicBool>, stop: Arc<AtomicBool>, open: Arc<AtomicBool>) {
    use std::sync::atomic::Ordering::Relaxed;
    // Cada modo roda até a configuração pedir o outro (ou o motor parar); aí voltamos para cá e trocamos.
    while !stop.load(Relaxed) {
        if system_mode(&cfg) {
            run_system(&cfg, &game, &tx, &freeze, &stop, &open);
        } else {
            run_polling(&cfg, &game, &tx, &freeze, &stop, &open);
        }
    }
}

/// Som curto: dentro do jogo é o único retorno quando os avisos na tela estão desligados.
#[cfg(windows)]
fn beep(kind: u32) {
    use windows::Win32::{System::Diagnostics::Debug::MessageBeep, UI::WindowsAndMessaging::MESSAGEBOX_STYLE};
    unsafe {
        let _ = MessageBeep(MESSAGEBOX_STYLE(kind));
    }
}

#[cfg(windows)]
fn press(id: i32, game: &SharedGame, tx: &Sender<TriggerEvent>, freeze: &AtomicBool, open: &AtomicBool) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONASTERISK, MB_ICONHAND, MB_OK};
    // O clip vai para a pasta do jogo que estiver aberto.
    let g = game.lock().unwrap().unwrap_or(Game::Manual);
    match id {
        CLIP => {
            // No PUBG, o mesmo atalho pede ao reconhecimento de tela para guardar os últimos quadros
            // (usados para calibrar os avisos na tela de configuração).
            if g == Game::Pubg {
                freeze.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            let _ = tx.send(TriggerEvent::now(g, Kind::Manual));
        }
        MATCH => {
            if let Some(started) = toggle_match(game, tx, open) {
                beep(if started { MB_ICONASTERISK.0 } else { MB_ICONHAND.0 });
            }
        }
        LONG => {
            let _ = tx.send(TriggerEvent::now(g, Kind::ManualLong));
        }
        MARKER => {
            let _ = tx.send(TriggerEvent::now(g, Kind::Marker));
            beep(MB_OK.0);
        }
        _ => {}
    }
}

/// Modo "sistema": RegisterHotKey + loop de mensagens. Retorna quando o modo muda.
#[cfg(windows)]
fn run_system(cfg: &SharedCfg, game: &SharedGame, tx: &Sender<TriggerEvent>, freeze: &AtomicBool, stop: &AtomicBool, open: &AtomicBool) {
    use windows::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    unsafe {
        // Acorda a cada 0,5 s para reaplicar mudanças da tela de configuração;
        // fora isso a thread dorme esperando mensagens.
        let timer = SetTimer(None, 0, 500, None);
        let mut attempted: Vec<(i32, i32)> = Vec::new();
        let mut registered: Vec<i32> = Vec::new();
        let mut msg = MSG::default();
        loop {
            if !system_mode(cfg) || stop.load(std::sync::atomic::Ordering::Relaxed) {
                break;
            }
            let want = wanted(cfg, game);
            if want != attempted {
                for id in registered.drain(..) {
                    let _ = UnregisterHotKey(None, id);
                }
                for &(id, vk) in &want {
                    match RegisterHotKey(None, id, MOD_NOREPEAT, vk as u32) {
                        Ok(()) => registered.push(id),
                        Err(e) => crate::clog!("[hotkey] não consegui registrar a tecla {vk} (já em uso por outro app?): {e}"),
                    }
                }
                attempted = want;
            }
            if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                break;
            }
            if msg.message == WM_HOTKEY {
                press(msg.wParam.0 as i32, game, tx, freeze, open);
            }
        }
        for id in registered {
            let _ = UnregisterHotKey(None, id);
        }
        let _ = KillTimer(None, timer);
    }
}

/// Modo "leitura": consulta o estado das teclas. Retorna quando o modo muda.
#[cfg(windows)]
fn run_polling(cfg: &SharedCfg, game: &SharedGame, tx: &Sender<TriggerEvent>, freeze: &AtomicBool, stop: &AtomicBool, open: &AtomicBool) {
    use std::{collections::HashSet, thread::sleep, time::Duration};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    let mut down: HashSet<i32> = HashSet::new();
    loop {
        if system_mode(cfg) || stop.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let mut now = HashSet::new();
        for (id, vk) in wanted(cfg, game) {
            if unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000 != 0 {
                now.insert(id);
                if !down.contains(&id) {
                    press(id, game, tx, freeze, open);
                }
            }
        }
        down = now;
        sleep(Duration::from_millis(30));
    }
}

#[cfg(not(windows))]
pub fn run(cfg: SharedCfg, _: SharedGame, _: Sender<TriggerEvent>, _: Arc<AtomicBool>, _: Arc<AtomicBool>, _: Arc<AtomicBool>) {
    let _ = system_mode(&cfg);
    crate::clog!("[hotkey] só disponível no Windows");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::base::config::Config;
    use std::sync::{Mutex, RwLock};

    #[test]
    fn so_valem_as_teclas_do_momento_e_repetida_fica_com_a_primeira() {
        let mut c = Config::default();
        c.match_hotkey_vk = 0x78;
        c.long_hotkey_vk = 0x79;
        c.marker_hotkey_vk = 0x79; // repetida: perde para o clip longo
        let cfg: SharedCfg = Arc::new(RwLock::new(c));
        let game: SharedGame = Arc::new(Mutex::new(None));
        assert_eq!(wanted(&cfg, &game), vec![(CLIP, 0x77)], "sem jogo, só o clip");
        *game.lock().unwrap() = Some(Game::Lol);
        assert_eq!(wanted(&cfg, &game), vec![(CLIP, 0x77), (LONG, 0x79)]);
        *game.lock().unwrap() = Some(Game::Other("x"));
        assert_eq!(wanted(&cfg, &game), vec![(CLIP, 0x77), (MATCH, 0x78), (LONG, 0x79)]);
    }
}
