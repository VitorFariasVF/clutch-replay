//! CS2 via Game State Integration (GSI): o próprio jogo faz POST de JSON
//! para um servidor local. Zero custo de captura e seguro com VAC.
use crate::base::events::{Game, Kind, TriggerEvent};
use serde_json::Value;
use std::sync::mpsc::Sender;

pub const GSI_CFG: &str = r#""Clutch Replay"
{
    "uri"       "http://127.0.0.1:{PORT}"
    "timeout"   "5.0"
    "buffer"    "0.1"
    "throttle"  "0.1"
    "heartbeat" "10.0"
    "data"
    {
        "provider"      "1"
        "player_id"     "1"
        "player_state"  "1"
        "player_match_stats" "1"
        "map"           "1"
    }
}
"#;

const CFG_NAME: &str = "gamestate_integration_clutchreplay.cfg";
const CS2_REL: &str = "steamapps/common/Counter-Strike Global Offensive/game/csgo/cfg";

/// Pastas onde o Steam costuma estar (Windows). Em outros sistemas, vazio.
pub fn default_steam_roots() -> Vec<std::path::PathBuf> {
    let mut v = vec![];
    if cfg!(windows) {
        for var in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Ok(p) = std::env::var(var) {
                v.push(std::path::PathBuf::from(p).join("Steam"));
            }
        }
        for d in 'C'..='Z' {
            for n in ["SteamLibrary", "Steam", "Games/Steam"] {
                v.push(std::path::PathBuf::from(format!("{d}:/{n}")));
            }
        }
    }
    v
}

/// Acha a pasta `cfg` do CS2 procurando em cada raiz e nas bibliotecas extras
/// que o Steam lista em `steamapps/libraryfolders.vdf`.
pub fn find_cfg_dir(roots: &[std::path::PathBuf]) -> Option<std::path::PathBuf> {
    let mut all: Vec<std::path::PathBuf> = roots.to_vec();
    for r in roots {
        if let Ok(t) = std::fs::read_to_string(r.join("steamapps/libraryfolders.vdf")) {
            for line in t.lines() {
                let mut q = line.split('"').filter(|s| !s.trim().is_empty());
                if q.next() == Some("path") {
                    if let Some(p) = q.next() {
                        all.push(std::path::PathBuf::from(p.replace("\\\\", "/")));
                    }
                }
            }
        }
    }
    all.into_iter().map(|r| r.join(CS2_REL)).find(|p| p.is_dir())
}

/// Grava (ou atualiza) o arquivo de integração e devolve o caminho dele.
pub fn install_cfg(roots: &[std::path::PathBuf], port: u16) -> Result<std::path::PathBuf, String> {
    let dir = find_cfg_dir(roots).ok_or("Não achei a pasta do CS2 no Steam. Use --print-cs2-cfg e salve o arquivo à mão.")?;
    let path = dir.join(CFG_NAME);
    std::fs::write(&path, GSI_CFG.replace("{PORT}", &port.to_string())).map_err(|e| format!("Não consegui gravar {}: {e}", path.display()))?;
    Ok(path)
}

#[derive(Default)]
pub struct Cs2Tracker {
    kills: Option<i64>,
    deaths: Option<i64>,
    assists: Option<i64>,
    pub map: Option<String>,
    pub mode: Option<String>,
    gameover: bool,
    warmup: bool,
    /// Round atual (se o GSI mandar).
    pub round: Option<u16>,
}

impl Cs2Tracker {
    /// Recebe o JSON do GSI e devolve os eventos detectados.
    pub fn feed(&mut self, v: &Value) -> Vec<Kind> {
        let mut out = vec![];
        // Partida: nome do mapa novo = partida nova; fase "gameover" = terminou.
        if let Some(m) = v.pointer("/map/name").and_then(Value::as_str) {
            if self.map.as_deref() != Some(m) {
                out.push(Kind::MatchStart);
                self.gameover = false;
            }
            self.map = Some(m.to_string());
            self.mode = v.pointer("/map/mode").and_then(Value::as_str).map(str::to_string);
            self.warmup = v.pointer("/map/phase").and_then(Value::as_str) == Some("warmup");
            self.round = v.pointer("/map/round").and_then(Value::as_u64).map(|r| r as u16 + 1);
            let over = v.pointer("/map/phase").and_then(Value::as_str) == Some("gameover");
            if over && !self.gameover {
                out.push(Kind::MatchEnd);
            }
            self.gameover = over;
        }
        // Só o próprio jogador (ignora quando está espectando).
        let me = v.pointer("/provider/steamid").and_then(Value::as_str);
        let who = v.pointer("/player/steamid").and_then(Value::as_str);
        if me.is_none() || me != who {
            return out;
        }
        let kills = v.pointer("/player/match_stats/kills").and_then(Value::as_i64);
        let deaths = v.pointer("/player/match_stats/deaths").and_then(Value::as_i64);
        let round_kills = v.pointer("/player/state/round_kills").and_then(Value::as_i64).unwrap_or(0);

        if let Some(k) = kills {
            match self.kills {
                Some(prev) if k > prev => {
                    out.push(if round_kills >= 3 { Kind::MultiKill(round_kills.min(5) as u8) } else { Kind::Kill });
                }
                Some(prev) if k < prev && !out.contains(&Kind::MatchStart) => out.push(Kind::MatchStart), // placar zerou
                _ => {}
            }
            self.kills = Some(k); // também reinicia se a partida zerou
        }
        if let Some(a) = v.pointer("/player/match_stats/assists").and_then(Value::as_i64) {
            if matches!(self.assists, Some(prev) if a > prev) {
                out.push(Kind::Assist);
            }
            self.assists = Some(a);
        }
        if let Some(d) = deaths {
            if matches!(self.deaths, Some(prev) if d > prev) {
                out.push(Kind::Death);
            }
            self.deaths = Some(d);
        }
        if self.warmup {
            // Aquecimento não vira clip (os contadores já foram atualizados acima).
            out.retain(|k| matches!(k, Kind::MatchStart | Kind::MatchEnd));
        }
        // O fim da partida vai por último: a kill que decidiu o jogo ainda pertence a ela.
        if let Some(i) = out.iter().position(|k| *k == Kind::MatchEnd) {
            let end = out.remove(i);
            out.push(end);
        }
        out
    }
}

pub fn run(port: u16, tx: Sender<TriggerEvent>) {
    let server = match tiny_http::Server::http(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(e) => return eprintln!("[cs2] não consegui abrir a porta {port}: {e}"),
    };
    let mut tracker = Cs2Tracker::default();
    for mut req in server.incoming_requests() {
        let mut body = String::new();
        let _ = req.as_reader().read_to_string(&mut body);
        let _ = req.respond(tiny_http::Response::empty(200));
        if let Ok(v) = serde_json::from_str::<Value>(&body) {
            let kinds = tracker.feed(&v);
            if kinds.contains(&Kind::MatchStart) {
                if let Some(m) = &tracker.map {
                    crate::base::events::set_info(Game::Cs2, "map", m);
                }
                if let Some(m) = &tracker.mode {
                    crate::base::events::set_info(Game::Cs2, "mode", m);
                }
            }
            for k in kinds {
                let _ = tx.send(TriggerEvent::now(Game::Cs2, k).round(tracker.round));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snap(kills: i64, deaths: i64, round_kills: i64, watching: bool) -> Value {
        json!({
            "provider": {"steamid": "1"},
            "player": {"steamid": if watching {"2"} else {"1"},
                "state": {"round_kills": round_kills},
                "match_stats": {"kills": kills, "deaths": deaths}}
        })
    }

    #[test]
    fn detects_kill_and_multikill() {
        let mut t = Cs2Tracker::default();
        assert!(t.feed(&snap(0, 0, 0, false)).is_empty());
        assert_eq!(t.feed(&snap(1, 0, 1, false)), vec![Kind::Kill]);
        assert_eq!(t.feed(&snap(3, 0, 3, false)), vec![Kind::MultiKill(3)]);
    }

    #[test]
    fn map_change_and_gameover_mark_match_boundaries() {
        let mut t = Cs2Tracker::default();
        let mk = |map: &str, phase: &str| json!({"provider":{"steamid":"1"},"map":{"name":map,"phase":phase},"player":{"steamid":"2"}});
        assert_eq!(t.feed(&mk("de_dust2", "live")), vec![Kind::MatchStart]);
        assert!(t.feed(&mk("de_dust2", "live")).is_empty());
        assert_eq!(t.feed(&mk("de_dust2", "gameover")), vec![Kind::MatchEnd]);
        assert!(t.feed(&mk("de_dust2", "gameover")).is_empty(), "fim só uma vez");
        let last = json!({"provider":{"steamid":"1"},"map":{"name":"de_x","phase":"live"},"player":{"steamid":"1","match_stats":{"kills":1,"deaths":0}}});
        let over = json!({"provider":{"steamid":"1"},"map":{"name":"de_x","phase":"gameover"},"player":{"steamid":"1","match_stats":{"kills":2,"deaths":0}}});
        let mut t2 = Cs2Tracker::default();
        t2.feed(&last);
        assert_eq!(t2.feed(&over), vec![Kind::Kill, Kind::MatchEnd], "kill final antes do fim");
        assert_eq!(t.feed(&mk("de_mirage", "warmup")), vec![Kind::MatchStart]);
    }

    #[test]
    fn installs_cfg_in_extra_steam_library() {
        let tmp = std::env::temp_dir().join(format!("cr-steam-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let (steam, lib) = (tmp.join("Steam"), tmp.join("Jogos"));
        std::fs::create_dir_all(steam.join("steamapps")).unwrap();
        std::fs::create_dir_all(lib.join(CS2_REL)).unwrap();
        let vdf = format!("\"libraryfolders\"\n{{\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n", lib.display());
        std::fs::write(steam.join("steamapps/libraryfolders.vdf"), vdf).unwrap();
        let p = install_cfg(&[steam.clone()], 3000).unwrap();
        assert!(p.starts_with(&lib));
        let t = std::fs::read_to_string(p).unwrap();
        assert!(t.contains("127.0.0.1:3000") && t.contains("\"map\""));
        assert!(install_cfg(&[tmp.join("nada")], 3000).is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn warmup_is_ignored_and_round_is_tracked() {
        let mut t = Cs2Tracker::default();
        let mk = |k: i64, phase: &str, round: i64| json!({"provider":{"steamid":"1"},"map":{"name":"de_x","phase":phase,"round":round},
            "player":{"steamid":"1","match_stats":{"kills":k,"deaths":0},"state":{"round_kills":1}}});
        assert_eq!(t.feed(&mk(0, "warmup", 0)), vec![Kind::MatchStart]);
        assert!(t.feed(&mk(1, "warmup", 0)).is_empty(), "kill no aquecimento");
        assert_eq!(t.feed(&mk(2, "live", 4)), vec![Kind::Kill]);
        assert_eq!(t.round, Some(5));
    }

    #[test]
    fn detects_assist() {
        let mut t = Cs2Tracker::default();
        let mk = |a: i64| json!({"provider":{"steamid":"1"},"player":{"steamid":"1","match_stats":{"assists":a}}});
        assert!(t.feed(&mk(0)).is_empty());
        assert_eq!(t.feed(&mk(1)), vec![Kind::Assist]);
        assert!(t.feed(&mk(1)).is_empty());
    }

    #[test]
    fn ignores_spectating_and_new_match() {
        let mut t = Cs2Tracker::default();
        t.feed(&snap(10, 0, 0, false));
        assert!(t.feed(&snap(11, 0, 1, true)).is_empty());
        assert_eq!(t.feed(&snap(0, 0, 0, false)), vec![Kind::MatchStart]); // partida nova
        assert_eq!(t.feed(&snap(1, 0, 1, false)), vec![Kind::Kill]);
    }

    #[test]
    fn detects_death_on_counter_increase() {
        let mut t = Cs2Tracker::default();
        t.feed(&snap(0, 0, 0, false));
        assert_eq!(t.feed(&snap(0, 1, 0, false)), vec![Kind::Death]);
        assert!(t.feed(&snap(0, 1, 0, false)).is_empty(), "sem repetir sem novo aumento");
    }
}
