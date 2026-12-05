//! Atualização pelas releases do GitHub: verifica, baixa sozinho e instala quando você clicar.
//! Só aceita o instalador do nosso repositório, por HTTPS, com o SHA-256 que o GitHub informa.
//! shortcut: sem assinatura própria, isto não protege se a conta do GitHub for invadida;
//! assinar as releases quando o app for distribuído a mais gente.
use clutch_core::{base::config::config_path, clog, Engine};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

const API: &str = "https://api.github.com/repos/VitorFariasVF/clutch-replay/releases/latest";
const DOWNLOADS: &str = "https://github.com/VitorFariasVF/clutch-replay/releases/download/";
const MAX_BYTES: u64 = 100 * 1024 * 1024;

struct Ready {
    version: String,
    file: PathBuf,
    sha256: String,
}

static READY: Mutex<Option<Ready>> = Mutex::new(None);
static MESSAGE: Mutex<String> = Mutex::new(String::new());
/// Instalador a abrir depois que o app terminar de sair, e se havia um jogo aberto.
static PENDING: Mutex<Option<(PathBuf, bool)>> = Mutex::new(None);
/// Uma verificação por vez.
static BUSY: Mutex<()> = Mutex::new(());

#[derive(Debug, PartialEq)]
struct Release {
    version: String,
    url: String,
    sha256: String,
}

fn numbers(v: &str) -> Option<(u32, u32, u32)> {
    let mut p = v.strip_prefix('v').unwrap_or(v).split('.').map(|n| n.parse().ok());
    match (p.next()??, p.next()??, p.next()??, p.next()) {
        (a, b, c, None) => Some((a, b, c)),
        _ => None,
    }
}

/// A release do GitHub é mais nova que `current` e tem um instalador confiável?
fn newer(json: &Value, current: &str) -> Result<Option<Release>, String> {
    let tag = json["tag_name"].as_str().ok_or("Resposta sem versão.")?;
    let (new, old) = (numbers(tag).ok_or("Versão em formato desconhecido.")?, numbers(current).ok_or("Versão atual inválida.")?);
    if new <= old {
        return Ok(None);
    }
    let version = format!("{}.{}.{}", new.0, new.1, new.2);
    let name = format!("ClutchReplay-Setup-{version}.exe");
    let asset = json["assets"].as_array().and_then(|a| a.iter().find(|a| a["name"] == name.as_str()));
    let asset = asset.ok_or_else(|| format!("A versão {version} não traz o arquivo {name}."))?;
    let url = asset["browser_download_url"].as_str().filter(|u| u.starts_with(DOWNLOADS)).ok_or("Endereço do instalador fora do repositório.")?;
    let sha256 = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).ok_or("O instalador veio sem SHA-256.")?;
    Ok(Some(Release { version, url: url.into(), sha256: sha256.to_ascii_lowercase() }))
}

fn sha256(data: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, data).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().https_only(true).timeout_global(Some(Duration::from_secs(300))).build().into()
}

fn check_and_download() -> Result<String, String> {
    let current = env!("CARGO_PKG_VERSION");
    // O GitHub exige um User-Agent; vai só o nome do programa.
    let response = agent().get(API).header("User-Agent", "clutch-replay").call();
    let json: Value = match response {
        // 404 = nenhuma release publicada (pré-lançamentos não contam).
        Err(ureq::Error::StatusCode(404)) => return Ok("Você já tem a versão mais recente.".into()),
        r => r.map_err(|e| format!("Não consegui consultar o GitHub: {e}"))?.body_mut().read_json().map_err(|e| e.to_string())?,
    };
    let Some(release) = newer(&json, current)? else { return Ok("Você já tem a versão mais recente.".into()) };
    let dir = config_path().parent().map(|p| p.join("updates")).ok_or("Sem pasta de dados.")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("ClutchReplay-Setup-{}.exe", release.version));
    if std::fs::read(&file).map(|d| sha256(&d)).ok().as_deref() != Some(release.sha256.as_str()) {
        *MESSAGE.lock().unwrap() = format!("Baixando a versão {}…", release.version);
        let data = agent()
            .get(&release.url)
            .header("User-Agent", "clutch-replay")
            .call()
            .and_then(|mut r| r.body_mut().with_config().limit(MAX_BYTES).read_to_vec())
            .map_err(|e| format!("Falha ao baixar: {e}"))?;
        if sha256(&data) != release.sha256 {
            return Err("O arquivo baixado não confere com o SHA-256; foi descartado.".into());
        }
        std::fs::write(&file, data).map_err(|e| e.to_string())?;
    }
    let msg = format!("Versão {} pronta para instalar.", release.version);
    *READY.lock().unwrap() = Some(Ready { version: release.version, file, sha256: release.sha256 });
    Ok(msg)
}

/// Verifica agora (e baixa, se houver versão nova). Não faz nada se já houver uma verificação.
pub fn check() {
    let Ok(_busy) = BUSY.try_lock() else { return };
    let msg = check_and_download().unwrap_or_else(|e| e);
    clog!("[atualização] {msg}");
    *MESSAGE.lock().unwrap() = msg;
}

/// Verifica ao abrir e a cada 6 h, nunca com um jogo aberto (baixar poderia causar lag).
pub fn start(engine: Arc<Engine>) {
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(20));
        loop {
            let playing = engine.current_game().is_some();
            if !playing {
                check();
            }
            thread::sleep(Duration::from_secs(if playing { 600 } else { 6 * 3600 }));
        }
    });
}

pub fn status() -> Value {
    let ready = READY.lock().unwrap().as_ref().map(|r| r.version.clone());
    json!({ "ready": ready, "message": MESSAGE.lock().unwrap().clone() })
}

/// Com um jogo aberto o instalador não mostra janela e o app volta só na bandeja, para não
/// tirar o foco do jogo.
fn installer_args(playing: bool) -> &'static [&'static str] {
    if playing {
        &["/VERYSILENT", "/NORESTART", "/appargs=--background"]
    } else {
        &["/SILENT", "/NORESTART"]
    }
}

pub enum Install {
    /// Pode parar o motor: o instalador abre na saída.
    Ready,
    /// Há um jogo aberto e o usuário ainda não confirmou parar a gravação.
    AskGame,
}

/// Marca o instalador para abrir na saída; quem recebe `Ready` deve então parar o motor.
pub fn install(engine: &Engine, stop_recording: bool) -> Result<Install, String> {
    let playing = engine.current_game().is_some();
    if playing && !stop_recording {
        return Ok(Install::AskGame);
    }
    let ready = READY.lock().unwrap();
    let ready = ready.as_ref().ok_or("Nenhuma versão baixada.")?;
    // Confere de novo: o arquivo ficou no disco desde o download.
    if std::fs::read(&ready.file).map(|d| sha256(&d)).ok().as_deref() != Some(ready.sha256.as_str()) {
        return Err("O instalador baixado mudou; verifique de novo.".into());
    }
    *PENDING.lock().unwrap() = Some((ready.file.clone(), playing));
    Ok(Install::Ready)
}

/// Último passo do `main`: abre o instalador, que atualiza e reabre o app.
pub fn run_pending() {
    if let Some((file, playing)) = PENDING.lock().unwrap().take() {
        // Solta a trava antes, senão o instalador acha que o app ainda está aberto.
        crate::window::release_instance();
        if let Err(e) = std::process::Command::new(file).args(installer_args(playing)).spawn() {
            clog!("[atualização] não consegui abrir o instalador: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, url: &str, digest: Value) -> Value {
        json!({"tag_name": tag, "assets": [{"name": format!("ClutchReplay-Setup-{}.exe", &tag[1..]), "browser_download_url": url, "digest": digest}]})
    }

    #[test]
    fn installing_over_a_game_stays_out_of_the_way() {
        assert!(installer_args(true).contains(&"/VERYSILENT") && installer_args(true).contains(&"/appargs=--background"));
        assert_eq!(installer_args(false), ["/SILENT", "/NORESTART"]);
    }

    #[test]
    fn accepts_only_newer_releases_from_our_repository_with_hash() {
        let url = format!("{DOWNLOADS}v0.4.0/ClutchReplay-Setup-0.4.0.exe");
        let ok = newer(&release("v0.4.0", &url, json!("sha256:AB12")), "0.3.5").unwrap().unwrap();
        assert_eq!((ok.version.as_str(), ok.sha256.as_str()), ("0.4.0", "ab12"));
        assert_eq!(newer(&release("v0.3.5", &url, json!("sha256:ab")), "0.3.5"), Ok(None));
        assert_eq!(newer(&release("v0.2.0", &url, json!("sha256:ab")), "0.3.5"), Ok(None));
        assert!(newer(&release("v0.10.0", &url, json!("sha256:ab")), "0.9.0").unwrap().is_some(), "compara números, não texto");
        assert!(newer(&release("v0.4.0", "https://example.com/x.exe", json!("sha256:ab")), "0.3.5").is_err());
        assert!(newer(&release("v0.4.0", &url, Value::Null), "0.3.5").is_err(), "sem hash não instala");
        assert!(newer(&json!({"tag_name": "v0.4.0", "assets": []}), "0.3.5").is_err());
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
