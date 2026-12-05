//! Detecção do jogo pelo nome do processo.
//!
//! No Windows usa um snapshot do Toolhelp, que só LÊ a lista de nomes e PIDs:
//! não abre handle de nenhum processo (nem o do jogo), ao contrário de bibliotecas
//! que consultam CPU/memória de cada processo.
use crate::base::events::Game;

/// Jogos reconhecidos só pelo processo: (nome do .exe sem extensão, em minúsculas; nome/pasta).
/// Nomes genéricos (como javaw.exe) ficam de fora, para não gravar um programa qualquer.
pub const OTHER_GAMES: &[(&str, &str)] = &[
    ("tftclient-win64-shipping", "Teamfight Tactics"),
    ("valorant-win64-shipping", "VALORANT"),
    ("fortniteclient-win64-shipping", "Fortnite"),
    ("r5apex", "Apex Legends"),
    ("r5apex_dx12", "Apex Legends"),
    ("overwatch", "Overwatch 2"),
    ("marvel-win64-shipping", "Marvel Rivals"),
    ("rocketleague", "Rocket League"),
    ("dota2", "Dota 2"),
    ("rainbowsix", "Rainbow Six Siege"),
    ("rainbowsix_vulkan", "Rainbow Six Siege"),
    ("cod", "Call of Duty"),
    ("escapefromtarkov", "Escape from Tarkov"),
    ("rustclient", "Rust"),
    ("dayz_x64", "DayZ"),
    ("squadgame", "Squad"),
    ("huntgame", "Hunt Showdown"),
    ("helldivers2", "Helldivers 2"),
    ("destiny2", "Destiny 2"),
    ("warframe.x64", "Warframe"),
    ("deadbydaylight-win64-shipping", "Dead by Daylight"),
    ("fallguys_client_game", "Fall Guys"),
    ("among us", "Among Us"),
    ("robloxplayerbeta", "Roblox"),
    ("minecraft.windows", "Minecraft"),
    ("gta5", "GTA V"),
    ("gta5_enhanced", "GTA V"),
    ("rdr2", "Red Dead Redemption 2"),
    ("eldenring", "Elden Ring"),
    ("bg3", "Baldurs Gate 3"),
    ("bg3_dx11", "Baldurs Gate 3"),
    ("cyberpunk2077", "Cyberpunk 2077"),
    ("hades2", "Hades II"),
    ("palworld-win64-shipping", "Palworld"),
    ("pathofexile", "Path of Exile"),
    ("wow", "World of Warcraft"),
    ("genshinimpact", "Genshin Impact"),
    ("starrail", "Honkai Star Rail"),
    ("fc25", "EA FC 25"),
    ("fc26", "EA FC 26"),
];

pub fn match_game(exe: &str) -> Option<Game> {
    let lower = exe.to_ascii_lowercase();
    if let Some(stem) = lower.strip_suffix(".exe") {
        if let Some((_, name)) = OTHER_GAMES.iter().find(|(e, _)| *e == stem) {
            return Some(Game::Other(name));
        }
    }
    match lower.as_str() {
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
        assert_eq!(match_game("TFTClient-Win64-Shipping.exe"), Some(Game::Other("Teamfight Tactics")));
        assert_eq!(match_game("TFTClient.exe"), None, "o cliente/lançador não é o jogo");
        assert!(OTHER_GAMES.iter().all(|(e, n)| *e == e.to_ascii_lowercase() && crate::base::config::valid_folder_name(n)));
    }
}
