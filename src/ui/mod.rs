//! Tela de configuração: página local simples em http://127.0.0.1:<ui_port>.
//! Sem visual definido de propósito; só formulário + JSON.
use clutch_core::{
    audio,
    base::config::{available_triggers, clip_dir, presets, Config, SharedCfg},
    base::events::Game,
    capture::gpu,
    library,
    clips::ring::SharedRing,
    triggers::pubg,
    triggers::voice,
};
use serde_json::json;
use std::{path::PathBuf, sync::Mutex};
use tiny_http::{Header, Method, Request, Response, Server};


const PAGE: &str = include_str!("ui.html");
const LIBRARY: &str = include_str!("library.html");
const THEME_CSS: &str = include_str!("theme.css");

struct Ctx { cfg: SharedCfg, ring: SharedRing, path: PathBuf, gpu: Mutex<Option<gpu::Report>> }

pub fn run(cfg: SharedCfg, ring: SharedRing, path: PathBuf) {
    let port = cfg.read().unwrap().ui_port;
    let server = match Server::http(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(e) => return eprintln!("[ui] não consegui abrir a porta {port}: {e}"),
    };
    let ctx = Ctx { cfg, ring, path, gpu: Mutex::new(None) };
    for req in server.incoming_requests() {
        handle(&ctx, port, req);
    }
}

fn header(req: &Request, name: &'static str) -> Option<String> {
    req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string())
}

/// Defesa contra páginas externas falando com o servidor local (CSRF / DNS rebinding).
fn trusted(req: &Request, port: u16) -> bool {
    let ok_host = |h: &str| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}");
    let host_ok = header(req, "Host").is_some_and(|h| ok_host(&h));
    let origin_ok = header(req, "Origin").is_none_or(|o| {
        o.strip_prefix("http://").is_some_and(ok_host)
    });
    host_ok && origin_ok
}

fn json_resp(code: u16, v: serde_json::Value) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(v.to_string())
        .with_status_code(code)
        .with_header(Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap())
}

fn state(ctx: &Ctx, errors: Vec<String>) -> serde_json::Value {
    let cfg = ctx.cfg.read().unwrap().clone();
    let mut g = ctx.gpu.lock().unwrap();
    let report = g.get_or_insert_with(gpu::detect).clone();
    let today = chrono::Local::now().date_naive();
    json!({
        "config": cfg,
        "presets": presets(),
        "gpu": report,
        "trigger_available": {
            "cs2": available_triggers(Game::Cs2), "lol": available_triggers(Game::Lol), "pubg": available_triggers(Game::Pubg),
        },
        "pubg_status": {
            "templates": pubg::load_templates(&pubg::pubg_dir()).iter().map(|t| json!({
                "id": t.id, "kind": t.kind, "w": t.w, "h": t.h, "threshold": t.threshold })).collect::<Vec<_>>(),
            "shots": pubg::shots_count(&pubg::pubg_dir()),
            "max_templates": pubg::MAX_TEMPLATES, "frame_w": pubg::W, "frame_h": pubg::H,
        },
        "audio_devices": audio::list_capture_devices(),
        "voice_status": { "samples": voice::status(&voice::voice_dir()).0, "trained": voice::status(&voice::voice_dir()).1,
                          "min_samples": voice::MIN_SAMPLES, "max_samples": voice::MAX_SAMPLES },
        "sources": clutch_core::base::health::snapshot(),
        "version": env!("CARGO_PKG_VERSION"),
        "errors": errors,
        "buffer_mb": cfg.buffer_mb(),
        "effective_max_clip": cfg.effective_max_clip(),
        "example_paths": {
            "cs2": clip_dir(&cfg, Game::Cs2, today),
            "lol": clip_dir(&cfg, Game::Lol, today),
            "pubg": clip_dir(&cfg, Game::Pubg, today),
            "outros": clip_dir(&cfg, Game::Manual, today),
        },
    })
}

fn apply(ctx: &Ctx, new: Config) -> Result<(), Vec<String>> {
    let errs = new.validate();
    if !errs.is_empty() {
        return Err(errs);
    }
    if new.voice.enabled && !voice::status(&voice::voice_dir()).1 {
        return Err(vec!["Treine a frase de voz antes de ativar o gatilho por voz.".into()]);
    }
    new.save(&ctx.path).map_err(|e| vec![format!("Falha ao salvar: {e}")])?;
    ctx.ring.lock().unwrap().set_keep(new.buffer_secs);
    clutch_core::base::rawlog::set_enabled(new.record_raw);
    *ctx.cfg.write().unwrap() = new;
    Ok(())
}

fn handle(ctx: &Ctx, port: u16, mut req: Request) {
    if !trusted(&req, port) {
        let _ = req.respond(Response::from_string("forbidden").with_status_code(403));
        return;
    }
    let url = req.url().to_string();
    let method = req.method().clone();
    let is_json = header(&req, "Content-Type").is_some_and(|c| c.starts_with("application/json"));
    if method == Method::Post && !is_json {
        let _ = req.respond(Response::from_string("content-type").with_status_code(415));
        return;
    }
    let mut body = String::new();
    let _ = req.as_reader().read_to_string(&mut body);

    let resp = match (&method, url.as_str()) {
        (Method::Get, "/") => {
            let r = Response::from_string(PAGE).with_header(Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap());
            let _ = req.respond(r);
            return;
        }
        (Method::Get, "/biblioteca") => {
            let r = Response::from_string(LIBRARY).with_header(Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap());
            let _ = req.respond(r);
            return;
        }
        (Method::Get, "/theme.css") => {
            let r = Response::from_string(THEME_CSS).with_header(Header::from_bytes("Content-Type", "text/css; charset=utf-8").unwrap());
            let _ = req.respond(r);
            return;
        }
        (Method::Get, "/api/library") => {
            let cfg = ctx.cfg.read().unwrap().clone();
            let mut v = library::scan(&cfg);
            v["theme"] = json!(cfg.theme);
            json_resp(200, v)
        }
        (Method::Post, "/api/library/delete") => {
            let root = ctx.cfg.read().unwrap().output_dir.clone();
            let file = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v["file"].as_str().map(String::from)).unwrap_or_default();
            match library::delete_clip(&root, &file) {
                Ok(()) => json_resp(200, json!({"ok": true})),
                Err(e) => json_resp(400, json!({"ok": false, "error": e})),
            }
        }
        (Method::Get, p) if p.starts_with("/api/timeline?dir=") => {
            let root = ctx.cfg.read().unwrap().output_dir.clone();
            let t = library::percent_decode(&p["/api/timeline?dir=".len()..]).and_then(|d| library::timeline(&root, &d));
            match t {
                Some(v) => json_resp(200, v),
                None => json_resp(404, json!({"error": "Partida não encontrada."})),
            }
        }
        (Method::Get, p) if p.starts_with("/clip/") => {
            serve_clip(ctx, req, &p["/clip/".len()..]);
            return;
        }
        (Method::Get, p) if p.starts_with("/pubg/shot/") => {
            let n: Option<usize> = p["/pubg/shot/".len()..].split(['.', '?']).next().and_then(|s| s.parse().ok());
            let bytes = n.filter(|&n| n < 99).and_then(|n| std::fs::read(pubg::shot_path(&pubg::pubg_dir(), n)).ok());
            let r = match bytes {
                Some(b) => Response::from_data(b).with_header(Header::from_bytes("Content-Type", "image/bmp").unwrap())
                    .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap()),
                None => Response::from_data(Vec::new()).with_status_code(404),
            };
            let _ = req.respond(r);
            return;
        }
        (Method::Get, "/api/state") => json_resp(200, state(ctx, vec![])),
        (Method::Post, "/api/cs2/install") => {
            let port = ctx.cfg.read().unwrap().cs2_port;
            match cep::cs2::install_cfg(&cep::cs2::default_steam_roots(), port) {
                Ok(p) => json_resp(200, serde_json::json!({"ok": true, "path": p.display().to_string()})),
                Err(e) => json_resp(400, serde_json::json!({"ok": false, "error": e})),
            }
        }
        (Method::Post, "/api/gpu/refresh") => {
            *ctx.gpu.lock().unwrap() = Some(gpu::detect());
            json_resp(200, state(ctx, vec![]))
        }
        (Method::Post, "/api/config") => match serde_json::from_str::<Config>(&body) {
            Ok(new) => match apply(ctx, new) {
                Ok(()) => json_resp(200, state(ctx, vec![])),
                Err(e) => json_resp(400, state(ctx, e)),
            },
            Err(e) => json_resp(400, state(ctx, vec![format!("JSON inválido: {e}")])),
        },
        (Method::Post, "/api/voice/record") => {
            let dev = ctx.cfg.read().unwrap().voice.device.clone();
            match clutch_core::audio::record_voice_sample(&dev, 2.5).and_then(|pcm| voice::save_sample(&voice::voice_dir(), &pcm)) {
                Ok(_) => json_resp(200, state(ctx, vec![])),
                Err(e) => json_resp(400, state(ctx, vec![format!("Falha ao gravar a amostra: {e}")])),
            }
        }
        (Method::Post, "/api/voice/train") => {
            let phrase = ctx.cfg.read().unwrap().voice.phrase.clone();
            match voice::train(&voice::voice_dir(), &phrase) {
                Ok(_) => json_resp(200, state(ctx, vec![])),
                Err(e) => json_resp(400, state(ctx, vec![e.to_string()])),
            }
        }
        (Method::Post, "/api/voice/clear") => {
            voice::clear(&voice::voice_dir());
            let mut new = ctx.cfg.read().unwrap().clone();
            if new.voice.enabled {
                new.voice.enabled = false; // sem modelo não há o que ouvir
                let _ = new.save(&ctx.path);
                *ctx.cfg.write().unwrap() = new;
            }
            json_resp(200, state(ctx, vec![]))
        }
        (Method::Post, "/api/pubg/template") => {
            #[derive(serde::Deserialize)]
            struct Req { shot: usize, x: usize, y: usize, w: usize, h: usize, kind: String, threshold: f32 }
            let res = serde_json::from_str::<Req>(&body).map_err(|e| format!("JSON inválido: {e}")).and_then(|r| {
                let dir = pubg::pubg_dir();
                if pubg::load_templates(&dir).len() >= pubg::MAX_TEMPLATES {
                    return Err(format!("Limite de {} modelos; apague algum.", pubg::MAX_TEMPLATES));
                }
                let shot = std::fs::read(pubg::shot_path(&dir, r.shot)).ok().and_then(|b| pubg::read_bmp(&b)).ok_or("Quadro não encontrado.")?;
                let t = pubg::make_template(&shot, r.x, r.y, r.w, r.h, &r.kind, r.threshold)?;
                pubg::save_template(&dir, &t).map_err(|e| e.to_string())
            });
            match res { Ok(()) => json_resp(200, state(ctx, vec![])), Err(e) => json_resp(400, state(ctx, vec![e])) }
        }
        (Method::Post, "/api/pubg/template/delete") => {
            let id = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v["id"].as_str().map(String::from)).unwrap_or_default();
            if pubg::delete_template(&pubg::pubg_dir(), &id) { json_resp(200, state(ctx, vec![])) } else { json_resp(404, state(ctx, vec!["Modelo não encontrado.".into()])) }
        }
        (Method::Post, u) if u.starts_with("/api/preset/") => {
            let mut new = ctx.cfg.read().unwrap().clone();
            if new.apply_preset(&u["/api/preset/".len()..]) {
                match apply(ctx, new) {
                    Ok(()) => json_resp(200, state(ctx, vec![])),
                    Err(e) => json_resp(400, state(ctx, e)),
                }
            } else {
                json_resp(404, state(ctx, vec!["Preset inexistente.".into()]))
            }
        }
        _ => Response::from_string("not found").with_status_code(404).with_header(Header::from_bytes("Content-Type", "application/json").unwrap()),
    };
    let _ = req.respond(resp);
}

/// Entrega um MP4 da pasta base, com suporte a `Range` (o player precisa para avançar no vídeo).
fn serve_clip(ctx: &Ctx, req: Request, raw: &str) {
    use std::io::{Read, Seek, SeekFrom};
    let root = ctx.cfg.read().unwrap().output_dir.clone();
    let raw = raw.split('?').next().unwrap_or("");
    let path = library::percent_decode(raw)
        .and_then(|r| library::safe_join(&root, &r))
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "mp4"));
    let Some(path) = path else {
        let _ = req.respond(Response::from_string("not found").with_status_code(404));
        return;
    };
    let Ok(mut f) = std::fs::File::open(&path) else {
        let _ = req.respond(Response::from_string("not found").with_status_code(404));
        return;
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let range = header(&req, "Range");
    let (status, start, end) = match range.as_deref().map(|r| library::parse_range(r, len)) {
        None => (200, 0, len.saturating_sub(1)),
        Some(Some((s, e))) => (206, s, e),
        Some(None) => {
            let h = Header::from_bytes("Content-Range", format!("bytes */{len}")).unwrap();
            let _ = req.respond(Response::from_string("range").with_status_code(416).with_header(h));
            return;
        }
    };
    let n = if len == 0 { 0 } else { end - start + 1 };
    if f.seek(SeekFrom::Start(start)).is_err() {
        let _ = req.respond(Response::from_string("erro").with_status_code(500));
        return;
    }
    let mut headers = vec![
        Header::from_bytes("Content-Type", "video/mp4").unwrap(),
        Header::from_bytes("Accept-Ranges", "bytes").unwrap(),
        Header::from_bytes("Cache-Control", "no-store").unwrap(),
    ];
    if status == 206 {
        headers.push(Header::from_bytes("Content-Range", format!("bytes {start}-{end}/{len}")).unwrap());
    }
    let _ = req.respond(Response::new(tiny_http::StatusCode(status), headers, f.take(n), Some(n as usize), None));
}
