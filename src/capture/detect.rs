//! Detecção do jogo pelo nome do processo.
//!
//! No Windows usa um snapshot do Toolhelp, que só LÊ a lista de nomes e PIDs:
//! não abre handle de nenhum processo (nem o do jogo), ao contrário de bibliotecas
//! que consultam CPU/memória de cada processo.
use crate::base::events::Game;

pub fn match_game(exe: &str) -> Option<Game> {
    match exe.to_ascii_lowercase().as_str() {
        "cs2.exe" | "cs2" => Some(Game::Cs2),
        "league of legends.exe" => Some(Game::Lol),
        "tslgame.exe" => Some(Game::Pubg),
        _ => None,
    }
}

pub struct Detector {
    #[cfg(not(windows))]
    sys: sysinfo::System,
}

impl Detector {
    pub fn new() -> Self {
        Self {
            #[cfg(not(windows))]
            sys: sysinfo::System::new(),
        }
    }

    /// Jogo suportado em execução + PID (usado para capturar só o áudio do jogo).
    #[cfg(windows)]
    pub fn running_game(&mut self) -> Option<(Game, u32)> {
        use windows::Win32::{Foundation::CloseHandle, System::Diagnostics::ToolHelp::*};
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut found = None;
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                    if let Some(g) = match_game(&String::from_utf16_lossy(&e.szExeFile[..len])) {
                        found = Some((g, e.th32ProcessID));
                        break;
                    }
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
            found
        }
    }

    #[cfg(not(windows))]
    pub fn running_game(&mut self) -> Option<(Game, u32)> {
        self.sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        self.sys.processes().values().find_map(|p| {
            match_game(&p.name().to_string_lossy()).map(|g| (g, p.pid().as_u32()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_supported_games_case_insensitive() {
        assert_eq!(match_game("cs2.exe"), Some(Game::Cs2));
        assert_eq!(match_game("CS2.EXE"), Some(Game::Cs2));
        assert_eq!(match_game("League of Legends.exe"), Some(Game::Lol));
        assert_eq!(match_game("TslGame.exe"), Some(Game::Pubg));
        assert_eq!(match_game("LeagueClient.exe"), None, "o cliente não é a partida");
        assert_eq!(match_game("notepad.exe"), None);
    }
}
