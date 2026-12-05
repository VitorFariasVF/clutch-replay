//! Tela de configuração: página local simples em http://127.0.0.1:<ui_port>.
//! Sem visual definido de propósito; só formulário + JSON.
use clutch_core::{base::config::THEMES, library, setup::PubgTemplateReq, Engine};
use serde_json::json;
use std::sync::Arc;
use tiny_http::{Header, Method, Request, Response, Server};

const PAGE: &str = include_str!("ui.html");
const LIBRARY: &str = include_str!("library.html");
const THEME_CSS: &str = include_str!("theme.css");
const NAV_JS: &str = include_str!("nav.js");
const GUIDE: &str = include_str!("guia.html");

mod autostart;

struct Ctx { engine: Arc<Engine> }

pub fn run(engine: Arc<Engine>) {
    let port = engine.config().ui_port;
    let server = match Server::http(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(e) => return clutch_core::clog!("[ui] não consegui abrir a porta {port}: {e}"),
    };
    let ctx = Arc::new(Ctx { engine });
    // Uma thread por pedido: um vídeo sendo enviado ou um cliente lento não travam a tela.
    for req in server.incoming_requests() {
        let ctx = ctx.clone();
        std::thread::spawn(move || handle(&ctx, port, req));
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
    // Navegadores dizem de onde veio o pedido; recusa o que veio de outro site
    // (por exemplo um <video> ou <img> numa página qualquer apontando para cá).
    let site_ok = header(req, "Sec-Fetch-Site").is_none_or(|s| s == "same-origin" || s == "none");
    host_ok && origin_ok && site_ok
}

fn json_resp(code: u16, v: serde_json::Value) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(v.to_string())
        .with_status_code(code)
        .with_header(Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap())
}

fn state(ctx: &Ctx, errors: Vec<String>) -> serde_json::Value {
    let mut v = ctx.engine.state();
    v["errors"] = json!(errors);
    v
}

/// 200 com o estado novo, ou 400 com os motivos.
fn reply(ctx: &Ctx, r: Result<(), Vec<String>>) -> Response<std::io::Cursor<Vec<u8>>> {
    match r {
        Ok(()) => json_resp(200, state(ctx, vec![])),
        Err(e) => json_resp(400, state(ctx, e)),
    }
}

/// Troca o tema padrão do HTML pelo escolhido, para a tela não piscar clara antes do script.
fn themed(page: &str, theme: &str) -> String {
    let theme = if THEMES.contains(&theme) { theme } else { "carta-registro" };
    page.replacen("data-theme=\"carta-registro\"", &format!("data-theme=\"{theme}\""), 1)
}

fn html(ctx: &Ctx, page: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(themed(page, &ctx.engine.config().theme))
        .with_header(Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap())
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
    // Corpo limitado a 1 MB (os JSON da tela têm poucos KB).
    let mut body = String::new();
    let _ = std::io::Read::read_to_string(&mut std::io::Read::take(req.as_reader(), 1 << 20), &mut body);
    // Rotas exatas comparam só o caminho, sem a parte depois do "?".
    let path = url.split('?').next().unwrap_or("").to_string();

    let resp = match (&method, path.as_str()) {
        (Method::Get, "/") => {
            let _ = req.respond(html(ctx, PAGE));
            return;
        }
        (Method::Get, "/guia") => {
            let _ = req.respond(html(ctx, GUIDE));
            return;
        }
        (Method::Get, "/biblioteca") => {
            let _ = req.respond(html(ctx, LIBRARY));
            return;
        }
        (Method::Get, "/nav.js") => {
            let r = Response::from_string(NAV_JS.replace("{VERSION}", env!("CARGO_PKG_VERSION"))).with_header(Header::from_bytes("Content-Type", "text/javascript; charset=utf-8").unwrap());
            let _ = req.respond(r);
            return;
        }
        (Method::Get, "/theme.css") => {
            let r = Response::from_string(THEME_CSS).with_header(Header::from_bytes("Content-Type", "text/css; charset=utf-8").unwrap());
            let _ = req.respond(r);
            return;
        }
        (Method::Get, "/api/library") => {
            let mut v = ctx.engine.library();
            v["theme"] = json!(ctx.engine.config().theme);
            json_resp(200, v)
        }
        (Method::Post, "/api/library/delete") => {
            let file = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v["file"].as_str().map(String::from)).unwrap_or_default();
            match ctx.engine.delete_clip(&file) {
                Ok(()) => json_resp(200, json!({"ok": true})),
                Err(e) => json_resp(400, json!({"ok": false, "error": e})),
            }
        }
        (Method::Get, "/api/timeline") => {
            let q = url.split_once('?').map(|x| x.1).unwrap_or("");
            let dir = q.split('&').find_map(|kv| kv.strip_prefix("dir="));
            let t = dir.and_then(library::percent_decode).and_then(|d| ctx.engine.match_timeline(&d));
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
            let r = match n.and_then(|n| ctx.engine.pubg_shot_bmp(n)) {
                Some(b) => Response::from_data(b).with_header(Header::from_bytes("Content-Type", "image/bmp").unwrap())
                    .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap()),
                None => Response::from_data(Vec::new()).with_status_code(404),
            };
            let _ = req.respond(r);
            return;
        }
        (Method::Get, "/api/autostart") => json_resp(200, json!({"on": autostart::enabled()})),
        (Method::Post, "/api/autostart") => {
            let on = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v["on"].as_bool());
            let err = match on {
                Some(on) => autostart::set(on).err(),
                None => Some("Pedido inválido.".into()),
            };
            json_resp(if err.is_none() { 200 } else { 400 }, json!({"on": autostart::enabled(), "error": err}))
        }
        (Method::Post, "/api/quit") => {
            // Responde antes de parar: depois do shutdown o processo sai.
            let _ = req.respond(json_resp(200, json!({"ok": true})));
            ctx.engine.shutdown();
            return;
        }
        (Method::Get, "/api/update") => json_resp(200, crate::update::status()),
        (Method::Post, "/api/update/check") => {
            crate::update::check();
            json_resp(200, crate::update::status())
        }
        (Method::Post, "/api/update/install") => {
            let confirmed = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v["stop_recording"].as_bool()).unwrap_or(false);
            match crate::update::install(&ctx.engine, confirmed) {
                Ok(crate::update::Install::Ready) => {
                    let _ = req.respond(json_resp(200, json!({"ok": true})));
                    ctx.engine.shutdown();
                    return;
                }
                Ok(crate::update::Install::AskGame) => json_resp(200, json!({"ok": false, "game_open": true})),
                Err(e) => json_resp(400, json!({"ok": false, "error": e})),
            }
        }
        (Method::Post, "/api/game") => {
            let v = serde_json::from_str::<serde_json::Value>(&body).unwrap_or_default();
            let exe = v["exe"].as_str().unwrap_or_default();
            reply(ctx, ctx.engine.answer_game(exe, v["is_game"].as_bool()))
        }
        (Method::Get, "/api/storage") => json_resp(200, ctx.engine.storage()),
        (Method::Get, "/api/levels") => json_resp(200, json!(clutch_core::base::health::levels())),
        (Method::Get, "/api/state") => json_resp(200, state(ctx, vec![])),
        (Method::Post, "/api/cs2/install") => match ctx.engine.install_cs2_integration() {
            Ok(p) => json_resp(200, json!({"ok": true, "path": p.display().to_string()})),
            Err(e) => json_resp(400, json!({"ok": false, "error": e})),
        },
        (Method::Post, "/api/overlay/test") => {
            ctx.engine.overlay_test();
            json_resp(200, json!({"ok": true}))
        }
        (Method::Post, "/api/gpu/refresh") => {
            ctx.engine.refresh_gpu();
            json_resp(200, state(ctx, vec![]))
        }
        (Method::Post, "/api/config") => match serde_json::from_str::<clutch_core::base::config::Config>(&body) {
            Ok(new) => reply(ctx, ctx.engine.set_config(new)),
            Err(e) => json_resp(400, state(ctx, vec![format!("JSON inválido: {e}")])),
        },
        (Method::Post, "/api/voice/record") => reply(ctx, ctx.engine.voice_record_sample().map_err(|e| vec![e])),
        (Method::Post, "/api/voice/train") => reply(ctx, ctx.engine.voice_train().map_err(|e| vec![e])),
        (Method::Post, "/api/voice/test") => match ctx.engine.voice_test() {
            Ok((detected, peak)) => json_resp(200, json!({"ok": true, "detected": detected, "peak": peak})),
            Err(e) => json_resp(400, json!({"ok": false, "error": e})),
        },
        (Method::Post, "/api/voice/clear") => {
            ctx.engine.voice_clear();
            json_resp(200, state(ctx, vec![]))
        }
        (Method::Post, "/api/pubg/template") => {
            let res = serde_json::from_str::<PubgTemplateReq>(&body).map_err(|e| vec![format!("JSON inválido: {e}")]).and_then(|r| ctx.engine.pubg_add_template(r).map_err(|e| vec![e]));
            reply(ctx, res)
        }
        (Method::Post, "/api/pubg/template/delete") => {
            let id = serde_json::from_str::<serde_json::Value>(&body).ok().and_then(|v| v["id"].as_str().map(String::from)).unwrap_or_default();
            if ctx.engine.pubg_delete_template(&id) { json_resp(200, state(ctx, vec![])) } else { json_resp(404, state(ctx, vec!["Modelo não encontrado.".into()])) }
        }
        (Method::Post, u) if u.starts_with("/api/preset/") => match ctx.engine.apply_preset(&u["/api/preset/".len()..]) {
            Err(e) if e.first().is_some_and(|m| m == "Preset inexistente.") => json_resp(404, state(ctx, e)),
            r => reply(ctx, r),
        },
        _ => Response::from_string("not found").with_status_code(404).with_header(Header::from_bytes("Content-Type", "application/json").unwrap()),
    };
    let _ = req.respond(resp);
}

/// Entrega um MP4 da pasta base, com suporte a `Range` (o player precisa para avançar no vídeo).
fn serve_clip(ctx: &Ctx, req: Request, raw: &str) {
    use std::io::{Read, Seek, SeekFrom};
    let root = ctx.engine.config().output_dir;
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
    // Pedido aberto ("bytes=N-") vai em pedaços de até 4 MB: o player pede o resto quando precisa.
    const CHUNK: u64 = 4 << 20;
    let (status, start, end) = match range.as_deref().map(|r| library::parse_range(r, len)).unwrap_or(library::Range::Full) {
        library::Range::Full => (200, 0, len.saturating_sub(1)),
        library::Range::Part(s, e) => (206, s, e.min(s.saturating_add(CHUNK - 1))),
        library::Range::Unsatisfiable => {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_is_served_in_the_saved_theme() {
        for page in [PAGE, LIBRARY, GUIDE] {
            assert!(themed(page, "rack-audio").contains("data-theme=\"rack-audio\""));
            assert!(themed(page, "\"><script>").contains("data-theme=\"carta-registro\""));
        }
    }
}
