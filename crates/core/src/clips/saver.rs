//! Recebe eventos, funde os próximos (kills em sequência viram 1 clip) e,
//! quando a janela fecha, extrai os pacotes do buffer em RAM e grava o MP4
//! em `<base>/<jogo>/<AAAA-MM-DD>`/.
use crate::{
    base::clock,
    base::config::{clip_dir, Config, SharedCfg},
    base::events::{Kind, TriggerEvent},
    clips::mux,
    clips::ring::SharedRing,
};
use cep::{
    files::{append_timeline, sidecar},
    matches::{ClipInfo, Ctx, Matches},
};
use std::{
    fs,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

/// Transforma aberturas e fechamentos de partida do CEP em avisos, juntando os clips de cada uma.
#[derive(Default)]
struct Track {
    /// Clips gravados por partida (id da partida).
    clips: std::collections::HashMap<String, Vec<String>>,
    /// Partidas que fecharam e ainda não foram avisadas.
    closing: Vec<(crate::base::events::Game, String)>,
}

impl Track {
    fn apply(&mut self, changes: Vec<cep::matches::Change>, obs: &crate::engine::Observer) {
        use cep::matches::Change;
        for c in changes {
            match c {
                Change::Opened { game, .. } => obs.notify(&crate::engine::Notice::MatchStarted { game }),
                Change::Closed { game, id, .. } => self.closing.push((game, id)),
            }
        }
    }

    /// Avisa o fim das partidas fechadas, menos a do clip que ainda está sendo gravado.
    fn flush(&mut self, waiting_for: Option<&str>, obs: &crate::engine::Observer) {
        let (later, now): (Vec<_>, Vec<_>) = self.closing.drain(..).partition(|(_, id)| Some(id.as_str()) == waiting_for);
        self.closing = later;
        for (game, id) in now {
            obs.notify(&crate::engine::Notice::MatchEnded { game, clips: self.clips.remove(&id).unwrap_or_default() });
        }
    }
}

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
    /// Partida do clip para os avisos (existe mesmo sem pastas por partida).
    mid: Option<String>,
}

/// Aplica os interruptores: manual e voz são globais; os automáticos dependem do jogo.
pub fn allowed(c: &Config, game: crate::base::events::Game, k: Kind) -> bool {
    match k {
        Kind::Manual | Kind::ManualLong => c.manual_enabled,
        Kind::Marker => false,
        Kind::Voice => c.voice.enabled,
        k => c.auto_enabled && c.triggers.for_game(game).is_some_and(|t| t.allows(k)),
    }
}

/// (antes, depois) conforme o gatilho seja manual ou automático.
pub fn window_secs(c: &Config, k: Kind) -> (u64, u64) {
    // O clip por voz usa os mesmos tempos do manual: é um pedido explícito seu.
    match k {
        // O clip longo volta mais no tempo, até onde o buffer guarda.
        Kind::ManualLong => (c.long_pre_secs.min(c.buffer_secs.saturating_sub(c.manual_post_secs)), c.manual_post_secs),
        Kind::Manual | Kind::Voice => (c.manual_pre_secs, c.manual_post_secs),
        _ => (c.pre_secs, c.post_secs),
    }
}

/// Roda até `stop` (ou até os remetentes fecharem). Ao parar, grava o clip que estiver pendente.
pub fn run(cfg: SharedCfg, ring: SharedRing, rx: Receiver<TriggerEvent>, obs: crate::engine::Observer, stop: std::sync::Arc<std::sync::atomic::AtomicBool>, by_hand: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    let mut pending: Option<Pending> = None;
    let mut matches = Matches::default();
    let mut track = Track::default();
    loop {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            if let Some(p) = pending.take() {
                save(&ring, &p, &mut matches, &obs, &mut track);
            }
            // O app vai parar: fecha as partidas abertas (o match.json fica completo) e avisa.
            matches.close_all(chrono::Local::now(), "app_closed");
            track.apply(matches.take_changes(), &obs);
            track.flush(None, &obs);
            return;
        }
        track.flush(pending.as_ref().and_then(|p| p.mid.as_deref()), &obs);
        // Acorda no máximo a cada 0,5 s para notar o pedido de parada.
        let wait = pending
            .as_ref()
            .map(|p| p.end.saturating_duration_since(Instant::now()))
            .unwrap_or(Duration::from_millis(500))
            .min(Duration::from_millis(500));
        match rx.recv_timeout(wait) {
            Ok(ev) => {
                let c = cfg.read().unwrap().clone();
                crate::base::health::event(ev.game);
                let day_dir = clip_dir(&c, ev.game, chrono::Local::now().date_naive());
                let m = matches.handle(c.separate_matches, &day_dir, &ev, chrono::Local::now());
                track.apply(matches.take_changes(), &obs);
                let mid = matches.current_id(ev.game);
                if matches!(ev.game, crate::base::events::Game::Other(_)) {
                    by_hand.store(mid.is_some(), std::sync::atomic::Ordering::Relaxed);
                }
                if matches!(ev.kind, Kind::MatchStart | Kind::MatchEnd) {
                    obs.notify(&crate::engine::Notice::Event { game: ev.game, kind: ev.kind, clipped: false });
                    continue;
                }
                let ok = allowed(&c, ev.game, ev.kind);
                append_timeline(&day_dir, &ev, ok, m.as_ref());
                obs.notify(&crate::engine::Notice::Event { game: ev.game, kind: ev.kind, clipped: ok });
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
                            save(&ring, &p, &mut matches, &obs, &mut track);
                        }
                        if matches!(ev.kind, Kind::Manual | Kind::Voice | Kind::ManualLong) {
                            obs.notify(&crate::engine::Notice::ClipSaving { game: ev.game });
                        }
                        pending = Some(Pending {
                            first: ev,
                            cfg: c,
                            date: chrono::Local::now().date_naive(),
                            start: ev.at.checked_sub(pre).unwrap_or(ev.at),
                            end: ev.at + post,
                            events: vec![(ev.kind, ev.at)],
                            m,
                            mid,
                        });
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                // Só grava quando a janela do clip fechou (o timeout de 0,5 s também é só para checar `stop`).
                if pending.as_ref().is_some_and(|p| p.end <= Instant::now()) {
                    if let Some(p) = pending.take() {
                        save(&ring, &p, &mut matches, &obs, &mut track);
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn save(ring: &SharedRing, p: &Pending, matches: &mut Matches, obs: &crate::engine::Observer, track: &mut Track) {
    let _ = &obs;
    // Instant → µs do relógio do capturador.
    let (now_i, now_us) = (Instant::now(), clock::now_us());
    let to_us = |i: Instant| now_us.saturating_sub(now_i.saturating_duration_since(i).as_micros() as u64);
    let (from, to) = (to_us(p.start), to_us(p.end));
    let (packets, audio) = ring.lock().unwrap().clip(from, to);
    if packets.is_empty() {
        return crate::clog!("[saver] buffer vazio para a janela do clip (gravação ativa?)");
    }
    let dir = p.m.as_ref().map(|m| m.dir.clone()).unwrap_or_else(|| clip_dir(&p.cfg, p.first.game, p.date));
    if let Err(e) = fs::create_dir_all(&dir) {
        return crate::clog!("[saver] não consegui criar {}: {e}", dir.display());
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
            crate::clog!("[saver] clip salvo: {} ({} quadros, áudio: {})", out.display(), packets.len(), if audio.is_empty() { "não" } else { "sim" });
            let offs: Vec<(Kind, f64)> = p.events.iter().map(|(k, i)| (*k, i.saturating_duration_since(p.start).as_secs_f64())).collect();
            let started = chrono::Local::now() - chrono::Duration::milliseconds(now_i.saturating_duration_since(p.start).as_millis() as i64);
            let mut meta = sidecar(p.first.game, &offs, started, p.end.saturating_duration_since(p.start).as_secs_f64());
            if let Some(m) = &p.m {
                let t0 = m.t - p.events[0].1.saturating_duration_since(p.start).as_secs_f64();
                meta["match"] = serde_json::json!({"folder": m.id, "clip_starts_at_secs": (t0 * 10.0).round() / 10.0});
                let kinds = p.events.iter().map(|e| e.0.slug()).collect();
                let file = out.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                matches.clip_saved(&m.id, chrono::Local::now(), ClipInfo { file, start_t: t0, secs: p.end.saturating_duration_since(p.start).as_secs_f64(), kinds });
            }
            if let Err(e) = fs::write(out.with_extension("json"), meta.to_string()) {
                crate::clog!("[saver] não consegui gravar os metadados: {e}");
            }
            if let (Some(name), Some(mid)) = (out.file_name(), &p.mid) {
                track.clips.entry(mid.clone()).or_default().push(name.to_string_lossy().into_owned());
            }
            obs.notify(&crate::engine::Notice::ClipSaved { game: p.first.game, path: out.clone(), kinds: p.events.iter().map(|e| e.0).collect() });
        }
        Err(e) => crate::clog!("[saver] falha ao gravar {}: {e}", out.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    use crate::engine::{Notice, Observer};
    use std::sync::{atomic::AtomicBool, mpsc, Arc, Mutex};

    /// Roda o gravador com eventos de mentira e devolve os avisos que saíram.
    fn run_with(events: Vec<TriggerEvent>) -> Vec<Notice> {
        let dir = std::env::temp_dir().join(format!("clutch-saver-test-{}-{:?}", std::process::id(), std::thread::current().id()));
        let mut c = Config::default();
        c.output_dir = dir.clone();
        let cfg = Arc::new(std::sync::RwLock::new(c));
        let ring: SharedRing = Arc::new(Mutex::new(crate::clips::ring::Ring::new(30)));
        let (tx, rx) = mpsc::channel();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let obs = { let seen = seen.clone(); Observer::from_fn(Arc::new(move |n: &Notice| seen.lock().unwrap().push(n.clone()))) };
        let stop = Arc::new(AtomicBool::new(false));
        let h = { let stop = stop.clone(); std::thread::spawn(move || run(cfg, ring, rx, obs, stop, Default::default())) };
        for e in events {
            tx.send(e).unwrap();
        }
        std::thread::sleep(Duration::from_millis(900));
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        h.join().unwrap();
        let _ = fs::remove_dir_all(&dir);
        let v = seen.lock().unwrap().clone();
        v
    }

    #[test]
    fn avisa_inicio_e_fim_da_partida() {
        use crate::base::events::Game;
        let n = run_with(vec![
            TriggerEvent::now(Game::Lol, Kind::MatchStart),
            TriggerEvent::now(Game::Lol, Kind::Kill),
            TriggerEvent::now(Game::Lol, Kind::MatchEnd),
        ]);
        let starts = n.iter().filter(|x| matches!(x, Notice::MatchStarted { game: Game::Lol })).count();
        let ends = n.iter().filter(|x| matches!(x, Notice::MatchEnded { game: Game::Lol, .. })).count();
        assert_eq!((starts, ends), (1, 1), "{n:?}");
    }

    #[test]
    fn pubg_sem_aviso_de_inicio_marca_na_primeira_acao() {
        use crate::base::events::Game;
        let n = run_with(vec![TriggerEvent::now(Game::Pubg, Kind::Kill), TriggerEvent::now(Game::Pubg, Kind::Kill)]);
        assert_eq!(n.iter().filter(|x| matches!(x, Notice::MatchStarted { .. })).count(), 1);
    }

    #[test]
    fn manual_fora_de_jogo_nao_abre_partida() {
        use crate::base::events::Game;
        let n = run_with(vec![TriggerEvent::now(Game::Manual, Kind::Manual)]);
        assert!(!n.iter().any(|x| matches!(x, Notice::MatchStarted { .. })));
    }
}
