//! CS2 via Game State Integration (GSI): o próprio jogo faz POST de JSON
//! para um servidor local. Zero custo de captura e seguro com VAC.
use crate::events::{Game, Kind, TriggerEvent};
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

#[derive(Default)]
pub struct Cs2Tracker {
    kills: Option<i64>,
    deaths: Option<i64>,
    assists: Option<i64>,
    map: Option<String>,
    gameover: bool,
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
                Some(prev) if k < prev => out.push(Kind::MatchStart), // placar zerou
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
            for k in tracker.feed(&v) {
                let _ = tx.send(TriggerEvent::now(Game::Cs2, k));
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
        assert_eq!(t.feed(&mk("de_mirage", "warmup")), vec![Kind::MatchStart]);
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
