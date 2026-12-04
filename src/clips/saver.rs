//! Recebe eventos, funde os próximos (kills em sequência viram 1 clip) e,
//! quando a janela fecha, extrai os pacotes do buffer em RAM e grava o MP4
//! em <base>/<jogo>/<AAAA-MM-DD>/.
use crate::{
    base::clock,
    base::config::{clip_dir, Config, SharedCfg},
    base::events::{Game, Kind, TriggerEvent},
    clips::mux,
    clips::matches::{ClipInfo, Ctx, Matches},
    clips::ring::SharedRing,
};
use std::{
    fs,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

struct Pending {
    first: TriggerEvent,
    cfg: Config,
    date: chrono::NaiveDate,
    start: Instant,
    end: Instant,
    /// Todos os eventos fundidos neste clip (o primeiro incluso).
    events: Vec<(Kind, Instant)>,
    /// Partida em que o clip caiu (None = pasta do dia).
    m: Option<Ctx>,
}

/// Aplica os interruptores: manual e voz são globais; os automáticos dependem do jogo.
pub fn allowed(c: &Config, game: crate::base::events::Game, k: Kind) -> bool {
    match k {
        Kind::Manual => c.manual_enabled,
        Kind::Voice => c.voice.enabled,
        k => c.auto_enabled && c.triggers.for_game(game).is_some_and(|t| t.allows(k)),
    }
}

/// (antes, depois) conforme o gatilho seja manual ou automático.
pub fn window_secs(c: &Config, k: Kind) -> (u64, u64) {
    // O clip por voz usa os mesmos tempos do manual: é um pedido explícito seu.
    if matches!(k, Kind::Manual | Kind::Voice) { (c.manual_pre_secs, c.manual_post_secs) } else { (c.pre_secs, c.post_secs) }
}

pub fn run(cfg: SharedCfg, ring: SharedRing, rx: Receiver<TriggerEvent>) {
    let mut pending: Option<Pending> = None;
    let mut matches = Matches::default();
    loop {
        let wait = pending
            .as_ref()
            .map(|p| p.end.saturating_duration_since(Instant::now()))
            .unwrap_or(Duration::from_secs(3600));
        match rx.recv_timeout(wait) {
            Ok(ev) => {
                let c = cfg.read().unwrap().clone();
                let m = matches.handle(&c, &ev, chrono::Local::now());
                if matches!(ev.kind, Kind::MatchStart | Kind::MatchEnd) {
                    continue;
                }
                let ok = allowed(&c, ev.game, ev.kind);
                append_timeline(&c, &ev, ok, m.as_ref());
                if !ok {
                    continue;
                }
                let (pre, post) = window_secs(&c, ev.kind);
                let (pre, post) = (Duration::from_secs(pre), Duration::from_secs(post));
                let max = Duration::from_secs(c.effective_max_clip());
                match pending.as_mut() {
                    Some(p) if ev.at.saturating_duration_since(p.start) < max => {
                        p.end = p.end.max(ev.at + post);
                        p.events.push((ev.kind, ev.at));
                    }
                    _ => {
                        if let Some(p) = pending.take() {
                            save(&ring, &p, &mut matches);
                        }
                        pending = Some(Pending {
                            first: ev,
                            cfg: c,
                            date: chrono::Local::now().date_naive(),
                            start: ev.at.checked_sub(pre).unwrap_or(ev.at),
                            end: ev.at + post,
                            events: vec![(ev.kind, ev.at)],
                            m,
                        });
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Some(p) = pending.take() {
                    save(&ring, &p, &mut matches);
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn save(ring: &SharedRing, p: &Pending, matches: &mut Matches) {
    // Instant → µs do relógio do capturador.
    let (now_i, now_us) = (Instant::now(), clock::now_us());
    let to_us = |i: Instant| now_us.saturating_sub(now_i.saturating_duration_since(i).as_micros() as u64);
    let (from, to) = (to_us(p.start), to_us(p.end));
    let (packets, audio) = ring.lock().unwrap().clip(from, to);
    if packets.is_empty() {
        return eprintln!("[saver] buffer vazio para a janela do clip (gravação ativa?)");
    }
    let dir = p.m.as_ref().map(|m| m.dir.clone()).unwrap_or_else(|| clip_dir(&p.cfg, p.first.game, p.date));
    if let Err(e) = fs::create_dir_all(&dir) {
        return eprintln!("[saver] não consegui criar {}: {e}", dir.display());
    }
    let base = format!("{}_{}", chrono::Local::now().format("%H-%M-%S"), p.first.kind.slug());
    let mut out = dir.join(format!("{base}.mp4"));
    let mut n = 2;
    while out.exists() {
        out = dir.join(format!("{base}_{n}.mp4"));
        n += 1;
    }
    match mux::save(&out, &packets, &audio, p.cfg.audio.bitrate_kbps) {
        Ok(()) => {
            println!("[saver] clip salvo: {} ({} quadros, áudio: {})", out.display(), packets.len(), if audio.is_empty() { "não" } else { "sim" });
            let offs: Vec<(Kind, f64)> = p.events.iter().map(|(k, i)| (*k, i.saturating_duration_since(p.start).as_secs_f64())).collect();
            let started = chrono::Local::now() - chrono::Duration::milliseconds(now_i.saturating_duration_since(p.start).as_millis() as i64);
            let mut meta = sidecar(p.first.game, &offs, started, p.end.saturating_duration_since(p.start).as_secs_f64());
            if let Some(m) = &p.m {
                let t0 = m.t - p.events[0].1.saturating_duration_since(p.start).as_secs_f64();
                meta["match"] = serde_json::json!({"folder": m.id, "clip_starts_at_secs": (t0 * 10.0).round() / 10.0});
                let kinds = p.events.iter().map(|e| e.0.slug()).collect();
                let file = out.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                matches.clip_saved(p.first.game, chrono::Local::now(), ClipInfo { file, start_t: t0, secs: p.end.saturating_duration_since(p.start).as_secs_f64(), kinds });
            }
            if let Err(e) = fs::write(out.with_extension("json"), meta.to_string()) {
                eprintln!("[saver] não consegui gravar os metadados: {e}");
            }
        }
        Err(e) => eprintln!("[saver] falha ao gravar {}: {e}", out.display()),
    }
}

/// Metadados que ficam ao lado do MP4 (mesmo nome, extensão .json).
pub fn sidecar(game: Game, events: &[(Kind, f64)], started: chrono::DateTime<chrono::Local>, secs: f64) -> serde_json::Value {
    serde_json::json!({
        "game": format!("{game:?}").to_lowercase(),
        "kind": events.first().map(|e| e.0.slug()),
        "started_at": started.to_rfc3339(),
        "duration_secs": (secs * 10.0).round() / 10.0,
        "events": events.iter().map(|(k, o)| serde_json::json!({"kind": k.slug(), "at_secs": (o * 10.0).round() / 10.0})).collect::<Vec<_>>(),
    })
}

/// Linha do tempo do dia: TODOS os eventos recebidos, viraram clip ou não.
fn append_timeline(c: &Config, ev: &TriggerEvent, clipped: bool, m: Option<&Ctx>) {
    use std::io::Write;
    let dir = m.map(|m| m.dir.clone()).unwrap_or_else(|| clip_dir(c, ev.game, chrono::Local::now().date_naive()));
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let line = serde_json::json!({
        "time": chrono::Local::now().to_rfc3339(),
        "game": format!("{:?}", ev.game).to_lowercase(),
        "kind": ev.kind.slug(),
        "clipped": clipped,
        "match_t_secs": m.map(|m| (m.t * 10.0).round() / 10.0),
        "game_time_secs": ev.game_time.map(|g| (g * 10.0).round() / 10.0),
        "round": ev.round,
    });
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(dir.join("timeline.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_lists_events_with_offsets() {
        let t = chrono::Local::now();
        let j = sidecar(Game::Lol, &[(Kind::Kill, 11.04), (Kind::MultiKill(2), 14.0)], t, 17.26);
        assert_eq!(j["game"], "lol");
        assert_eq!(j["kind"], "kill");
        assert_eq!(j["duration_secs"], 17.3);
        assert_eq!(j["events"][1]["kind"], "multikill2");
        assert_eq!(j["events"][0]["at_secs"], 11.0);
    }

    #[test]
    fn manual_uses_own_window_and_switches() {
        use crate::base::events::Game;
        let mut c = Config::default();
        c.manual_pre_secs = 33; c.manual_post_secs = 7; c.pre_secs = 11; c.post_secs = 3;
        assert_eq!(window_secs(&c, Kind::Manual), (33, 7));
        assert_eq!(window_secs(&c, Kind::Voice), (33, 7));
        assert_eq!(window_secs(&c, Kind::Kill), (11, 3));
        // filtro por jogo e por gatilho
        assert!(allowed(&c, Game::Cs2, Kind::Kill) && !allowed(&c, Game::Cs2, Kind::Death));
        c.triggers.cs2.death = true;
        assert!(allowed(&c, Game::Cs2, Kind::Death) && !allowed(&c, Game::Lol, Kind::Death));
        c.triggers.lol.enabled = false;
        assert!(!allowed(&c, Game::Lol, Kind::Kill) && allowed(&c, Game::Pubg, Kind::Kill));
        // manual e voz ignoram o filtro de jogo
        assert!(allowed(&c, Game::Lol, Kind::Manual));
        c.voice.enabled = true;
        assert!(allowed(&c, Game::Lol, Kind::Voice));
        c.manual_enabled = false;
        assert!(!allowed(&c, Game::Pubg, Kind::Manual));
        c.auto_enabled = false;
        assert!(!allowed(&c, Game::Cs2, Kind::Kill));
    }
}
