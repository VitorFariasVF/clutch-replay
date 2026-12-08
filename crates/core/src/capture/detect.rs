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

/// Programas que costumam ficar em tela cheia e não são jogos: nem perguntamos.
const NOT_GAMES: &[&str] = &["explorer.exe", "msedge.exe", "chrome.exe", "firefox.exe", "brave.exe", "opera.exe", "vlc.exe", "mpc-hc64.exe", "powerpnt.exe", "obs64.exe", "discord.exe", "code.exe", "applicationframehost.exe", "searchhost.exe", "lockapp.exe", "clutch-replay.exe", "claude.exe", "windowsterminal.exe", "chatgpt.exe", "whatsapp.exe", "stremio.exe", "ts3client_win64.exe", "leagueclientux.exe", "riot client.exe", "tftclient.exe", "steam.exe", "steamwebhelper.exe"];

/// Programa em tela cheia esperando você dizer se é um jogo.
static CANDIDATE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn candidate() -> Option<String> {
    CANDIDATE.lock().unwrap().clone()
}

pub fn set_candidate(exe: Option<String>) {
    *CANDIDATE.lock().unwrap() = exe;
}

fn listed(list: &[String], exe: &str) -> bool {
    list.iter().any(|x| x.eq_ignore_ascii_case(exe))
}

/// Nome mostrado e da pasta de um jogo adicionado: o do executável, sem ".exe".
pub fn exe_stem(exe: &str) -> &str {
    if exe.to_ascii_lowercase().ends_with(".exe") { &exe[..exe.len() - 4] } else { exe }
}

/// Vale perguntar sobre este executável?
pub fn worth_asking(exe: &str, added: &[String], ignored: &[String]) -> bool {
    match_game(exe).is_none()
        && !listed(added, exe)
        && !listed(ignored, exe)
        && !NOT_GAMES.iter().any(|x| x.eq_ignore_ascii_case(exe))
        && crate::base::config::valid_folder_name(exe_stem(exe))
}

/// `Game::Other` guarda um texto fixo; cada nome novo é alocado uma vez só.
fn intern(name: &str) -> &'static str {
    static NAMES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap();
    if let Some(n) = names.iter().find(|n| **n == name) {
        return n;
    }
    let n: &'static str = Box::leak(name.to_string().into_boxed_str());
    names.push(n);
    n
}

/// Jogo da lista fixa ou um que você adicionou.
fn identify(exe: &str, added: &[String]) -> Option<Game> {
    match_game(exe).or_else(|| listed(added, exe).then(|| Game::Other(intern(exe_stem(exe)))))
}

/// Programas abertos agora que poderiam ser jogos (sem os que já têm tratamento próprio ou são comuns).
/// O nome é o do executável. Só lê a lista de nomes, como o resto da detecção.
pub fn open_programs() -> Vec<String> {
    let mut names = running_names();
    names.retain(|n| n.to_ascii_lowercase().ends_with(".exe") && (match_game(n).is_some() || worth_asking(n, &[], &[])));
    names.sort_by_key(|n| n.to_ascii_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    names
}

#[cfg(windows)]
fn running_names() -> Vec<String> {
    use windows::{core::BOOL, Win32::{Foundation::{CloseHandle, HWND, LPARAM}, System::Diagnostics::ToolHelp::*, UI::WindowsAndMessaging::*}};
    // Só processos com janela visível: a lista crua tem centenas de serviços e drivers.
    unsafe extern "system" fn visible(window: HWND, lparam: LPARAM) -> BOOL {
        if IsWindowVisible(window).as_bool() && GetWindowTextLengthW(window) > 0 {
            let mut pid = 0;
            GetWindowThreadProcessId(window, Some(&mut pid));
            (*(lparam.0 as *mut Vec<u32>)).push(pid);
        }
        true.into()
    }
    let mut names = Vec::new();
    let mut pids: Vec<u32> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(visible), LPARAM(&mut pids as *mut Vec<u32> as isize));
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return names };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            if pids.contains(&e.th32ProcessID) {
                names.push(String::from_utf16_lossy(&e.szExeFile[..len]));
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    names
}

#[cfg(not(windows))]
fn running_names() -> Vec<String> {
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    sys.processes().values().map(|p| p.name().to_string_lossy().into_owned()).collect()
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
    pub fn running_game(&mut self, added: &[String]) -> Option<(Game, u32)> {
        use windows::Win32::{Foundation::CloseHandle, System::Diagnostics::ToolHelp::*};
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut found = None;
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                    if let Some(g) = identify(&String::from_utf16_lossy(&e.szExeFile[..len]), added) {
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

    /// Executável da janela em foco, se ela cobre o monitor inteiro. Só lê a janela e a lista
    /// de nomes do Toolhelp: não abre o processo.
    #[cfg(windows)]
    pub fn fullscreen_exe(&self) -> Option<String> {
        use windows::Win32::{Foundation::{CloseHandle, RECT}, Graphics::Gdi::*, System::Diagnostics::ToolHelp::*, UI::WindowsAndMessaging::*};
        unsafe {
            let window = GetForegroundWindow();
            let mut r = RECT::default();
            GetWindowRect(window, &mut r).ok()?;
            let mut monitor = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut monitor).as_bool() {
                return None;
            }
            let m = monitor.rcMonitor;
            if r.left > m.left || r.top > m.top || r.right < m.right || r.bottom < m.bottom {
                return None;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(window, Some(&mut pid));
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut name = None;
            let mut more = Process32FirstW(snap, &mut e).is_ok();
            while more {
                if e.th32ProcessID == pid {
                    let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                    name = Some(String::from_utf16_lossy(&e.szExeFile[..len]));
                    break;
                }
                more = Process32NextW(snap, &mut e).is_ok();
            }
            let _ = CloseHandle(snap);
            name
        }
    }

    #[cfg(not(windows))]
    pub fn fullscreen_exe(&self) -> Option<String> {
        None
    }

    #[cfg(not(windows))]
    pub fn running_game(&mut self, added: &[String]) -> Option<(Game, u32)> {
        self.sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        self.sys.processes().values().find_map(|p| {
            identify(&p.name().to_string_lossy(), added).map(|g| (g, p.pid().as_u32()))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_fullscreen_programs_are_asked_once_and_named_by_exe() {
        let none: [String; 0] = [];
        let added = vec!["Hollow_Knight.exe".to_string()];
        assert!(worth_asking("Hollow_Knight.exe", &none, &none));
        assert!(!worth_asking("hollow_knight.exe", &added, &none), "já adicionado");
        assert!(!worth_asking("foo.exe", &none, &["FOO.EXE".to_string()]), "já recusado");
        assert!(!worth_asking("chrome.exe", &none, &none) && !worth_asking("cs2.exe", &none, &none));
        assert_eq!(identify("hollow_knight.EXE", &added), Some(Game::Other("hollow_knight")));
        assert_eq!(identify("notepad.exe", &added), None);
    }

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

    #[test]
    fn programas_abertos_so_trazem_executaveis_candidatos() {
        let list = open_programs();
        println!("{} programas: {:?}", list.len(), &list[..list.len().min(8)]);
        assert!(list.iter().all(|n| n.to_ascii_lowercase().ends_with(".exe") && !n.eq_ignore_ascii_case("explorer.exe")));
    }
}
