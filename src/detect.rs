use crate::events::Game;
use sysinfo::System;

/// Procura um jogo suportado entre os processos em execução. Devolve também o PID
/// (usado para capturar só o áudio do jogo).
pub fn running_game(sys: &mut System) -> Option<(Game, u32)> {
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes().values().find_map(|p| {
        let pid = p.pid().as_u32();
        match p.name().to_string_lossy().to_ascii_lowercase().as_str() {
            "cs2.exe" | "cs2" => Some((Game::Cs2, pid)),
            "league of legends.exe" => Some((Game::Lol, pid)),
            "tslgame.exe" => Some((Game::Pubg, pid)),
            _ => None,
        }
    })
}
