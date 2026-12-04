//! Tela de configuração: página local simples em http://127.0.0.1:<ui_port>.
//! Sem visual definido de propósito; só formulário + JSON.
use crate::{
    audio,
    config::{clip_dir, presets, Config, SharedCfg},
    events::Game,
    gpu,
    ring::SharedRing,
};
use serde_json::json;
use std::{path::PathBuf, sync::Mutex};
use tiny_http::{Header, Method, Request, Response, Server};

const PAGE: &str = include_str!("ui.html");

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
        "audio_devices": audio::list_capture_devices(),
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
    new.save(&ctx.path).map_err(|e| vec![format!("Falha ao salvar: {e}")])?;
    ctx.ring.lock().unwrap().set_keep(new.buffer_secs);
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
        (Method::Get, "/api/state") => json_resp(200, state(ctx, vec![])),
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
