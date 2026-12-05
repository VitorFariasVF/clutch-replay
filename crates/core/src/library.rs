//! Biblioteca: lê as pastas de clips e partidas para a tela de navegação. As únicas escritas são
//! `delete_clip` e `delete_match`, a pedido do usuário. Os caminhos que chegam do navegador
//! são sempre validados para ficarem dentro da pasta base.
use crate::base::config::Config;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Dias lidos por jogo (os mais recentes). Mantém a leitura rápida mesmo com muito histórico.
pub const MAX_DAYS_PER_GAME: usize = 45;

fn read_json(p: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(p).ok()?).ok()
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")
}

fn sorted_dirs(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(p).map(|d| d.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    v.sort();
    v
}

fn clip_entry(root: &Path, mp4: &Path, match_start: Option<f64>) -> Value {
    let side = read_json(&mp4.with_extension("json"));
    let name = mp4.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let size = fs::metadata(mp4).map(|m| m.len()).unwrap_or(0);
    let kind = side
        .as_ref()
        .and_then(|s| s["kind"].as_str().map(String::from))
        .or_else(|| name.trim_end_matches(".mp4").splitn(2, '_').nth(1).map(String::from))
        .unwrap_or_else(|| "clip".into());
    json!({
        "file": rel(root, mp4),
        "name": name,
        "kind": kind,
        "started_at": side.as_ref().and_then(|s| s.get("started_at")).cloned().unwrap_or(Value::Null),
        "duration_secs": side.as_ref().and_then(|s| s.get("duration_secs")).cloned().unwrap_or(Value::Null),
        "events": side.as_ref().and_then(|s| s.get("events")).cloned().unwrap_or(json!([])),
        "match_start_secs": side.as_ref().and_then(|s| s.pointer("/match/clip_starts_at_secs")).cloned().or(match_start.map(|m| json!(m))).unwrap_or(Value::Null),
        "size_mb": (size as f64 / 1_048_576.0 * 10.0).round() / 10.0,
    })
}

fn mp4s(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map(|d| d.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "mp4")).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Varre `<base>/<pasta do jogo>/<data>/` e devolve os dias mais recentes, cada um com
/// suas partidas (e os clips delas) e os clips soltos.
pub fn scan(cfg: &Config) -> Value {
    let root = &cfg.output_dir;
    let mut games = vec![
        ("cs2", "Counter-Strike 2", &cfg.folders.cs2),
        ("lol", "League of Legends", &cfg.folders.lol),
        ("pubg", "PUBG", &cfg.folders.pubg),
        ("outros", "Outros", &cfg.folders.other),
    ];
    use crate::capture::detect::{exe_stem, OTHER_GAMES};
    let added = cfg.custom_games.iter().map(|e| exe_stem(e));
    let others: Vec<(&str, String)> = OTHER_GAMES.iter().map(|(_, n)| *n).chain(added).map(|n| (n, n.to_string())).collect();
    for (name, folder) in &others {
        // Há jogos com dois .exe: cada pasta entra uma vez.
        if !games.iter().any(|g| g.0 == *name) {
            games.push((name, name, folder));
        }
    }
    let mut days = vec![];
    for (id, label, folder) in games {
        let gdir = root.join(folder);
        let mut dates = sorted_dirs(&gdir);
        dates.reverse();
        for d in dates.into_iter().take(MAX_DAYS_PER_GAME) {
            let date = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut matches = vec![];
            for m in sorted_dirs(&d).into_iter().filter(|m| m.file_name().is_some_and(|n| n.to_string_lossy().starts_with("partida-"))) {
                let mj = read_json(&m.join("match.json")).unwrap_or(json!({}));
                let clips: Vec<Value> = mp4s(&m).iter().map(|c| clip_entry(root, c, None)).collect();
                matches.push(json!({
                    "dir": rel(root, &m),
                    "folder": m.file_name().map(|n| n.to_string_lossy().into_owned()),
                    "number": mj["number"], "started_at": mj["started_at"], "ended_at": mj["ended_at"],
                    "ended_by": mj["ended_by"], "duration_secs": mj["duration_secs"], "info": mj["info"],
                    "events": mj["events"], "events_by_kind": mj["events_by_kind"], "clips": clips,
                }));
            }
            matches.reverse();
            let loose: Vec<Value> = mp4s(&d).iter().map(|c| clip_entry(root, c, None)).collect();
            if !matches.is_empty() || !loose.is_empty() {
                days.push(json!({"date": date, "game": id, "game_label": label, "matches": matches, "loose": loose}));
            }
        }
    }
    days.sort_by(|a, b| b["date"].as_str().cmp(&a["date"].as_str()));
    json!({"root": root.display().to_string(), "days": days})
}

/// Bytes ocupados pelos clips (.mp4) nas pastas dos jogos. Só essas pastas: a base pode ser uma
/// pasta sua com outros vídeos.
pub fn usage_bytes(cfg: &Config) -> u64 {
    fn walk(dir: &Path) -> u64 {
        let Ok(entries) = fs::read_dir(dir) else { return 0 };
        entries
            .filter_map(Result::ok)
            .map(|e| match e.file_type() {
                // Atalhos para outras pastas não contam (e poderiam dar voltas).
                Ok(t) if t.is_dir() => walk(&e.path()),
                Ok(t) if t.is_file() && e.path().extension().is_some_and(|x| x == "mp4") => e.metadata().map_or(0, |m| m.len()),
                _ => 0,
            })
            .sum()
    }
    use crate::capture::detect::{exe_stem, OTHER_GAMES};
    let f = &cfg.folders;
    let mut folders: Vec<&str> = vec![&f.cs2, &f.lol, &f.pubg, &f.other];
    folders.extend(OTHER_GAMES.iter().map(|(_, n)| *n));
    folders.extend(cfg.custom_games.iter().map(|e| exe_stem(e)));
    folders.sort_unstable();
    folders.dedup();
    folders.iter().map(|name| walk(&cfg.output_dir.join(name))).sum()
}

/// Resolve um caminho relativo vindo do navegador, garantindo que fica dentro de `root`.
pub fn safe_join(root: &Path, rel: &str) -> Option<PathBuf> {
    if rel.is_empty() || rel.contains('\0') || rel.contains('\\') || rel.split('/').any(|s| s == ".." || s.contains(':')) {
        return None;
    }
    // Só nomes simples: nada de "/x" nem "//servidor/pasta" (no Windows viraria caminho de rede e
    // o canonicalize abriria uma conexão SMB antes da checagem de baixo).
    if !Path::new(rel).components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let p = root.join(rel).canonicalize().ok()?;
    p.starts_with(&root).then_some(p)
}

/// Decodifica %XX de uma URL (UTF-8). None se inválido.
pub fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(if b[i] == b'+' { b'+' } else { b[i] });
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Resultado de um cabeçalho `Range` (RFC 9110).
#[derive(Debug, PartialEq, Eq)]
pub enum Range {
    /// Ignorar o cabeçalho e mandar o arquivo inteiro (200): unidade desconhecida, vários
    /// intervalos ou sintaxe inválida.
    Full,
    /// Mandar só os bytes (início, fim), inclusivos (206).
    Part(u64, u64),
    /// Intervalo fora do arquivo (416).
    Unsatisfiable,
}

/// Interpreta `Range: bytes=a-b`.
pub fn parse_range(h: &str, len: u64) -> Range {
    let Some(r) = h.strip_prefix("bytes=") else { return Range::Full };
    if r.contains(',') {
        return Range::Full;
    }
    let Some((a, b)) = r.split_once('-') else { return Range::Full };
    let (a, b) = (a.trim(), b.trim());
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if a.is_empty() {
        if !digits(b) {
            return Range::Full;
        }
        // Sufixo maior que o arquivo (ou que u64) = o arquivo inteiro.
        let n = b.parse::<u64>().unwrap_or(u64::MAX);
        if n == 0 || len == 0 {
            return Range::Unsatisfiable;
        }
        return Range::Part(len.saturating_sub(n), len - 1);
    }
    if !digits(a) || !(b.is_empty() || digits(b)) {
        return Range::Full;
    }
    let Ok(start) = a.parse::<u64>() else { return Range::Unsatisfiable };
    if start >= len {
        return Range::Unsatisfiable;
    }
    let end = if b.is_empty() { len - 1 } else { b.parse::<u64>().unwrap_or(u64::MAX).min(len - 1) };
    if start > end {
        return Range::Full; // "5-2" é inválido: ignora
    }
    Range::Part(start, end)
}

/// Exclui uma partida SEM apagar clips: eles (com os `.json`) voltam para a pasta do dia, a linha
/// do tempo é juntada à do dia e a pasta só é removida se ficar vazia.
pub fn delete_match(root: &Path, rel: &str) -> Result<usize, String> {
    use std::io::Write;
    let dir = safe_join(root, rel).filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("partida-"))).ok_or("Partida não encontrada.")?;
    let day = dir.parent().ok_or("Partida sem pasta do dia.")?;
    let mj = dir.join("match.json");
    if read_json(&mj).is_some_and(|v| v["ended_at"].is_null()) {
        return Err("A partida ainda está aberta: encerre antes de excluir.".into());
    }
    let mut moved = 0;
    for clip in mp4s(&dir) {
        let stem = clip.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // Nunca sobrescreve um clip que já está na pasta do dia.
        let mut to = day.join(format!("{stem}.mp4"));
        let mut n = 2;
        while to.exists() || to.with_extension("json").exists() {
            to = day.join(format!("{stem}_{n}.mp4"));
            n += 1;
        }
        fs::rename(&clip, &to).map_err(|e| format!("Não consegui mover {stem} (aberto em outro programa?): {e}"))?;
        moved += 1;
        let side = clip.with_extension("json");
        if let Some(mut v) = read_json(&side) {
            if let Some(o) = v.as_object_mut() {
                o.remove("match");
            }
            if fs::write(to.with_extension("json"), v.to_string()).is_ok() {
                let _ = fs::remove_file(&side);
            }
        }
    }
    let timeline = dir.join("timeline.jsonl");
    if let Ok(lines) = fs::read(&timeline) {
        if fs::OpenOptions::new().create(true).append(true).open(day.join("timeline.jsonl")).and_then(|mut f| f.write_all(&lines)).is_ok() {
            let _ = fs::remove_file(&timeline);
        }
    }
    let _ = fs::remove_file(&mj);
    // Se você guardou outros arquivos ali, a pasta fica.
    let _ = fs::remove_dir(&dir);
    Ok(moved)
}

/// Apaga UM clip (`.mp4` + o `.json` dele) e tira a entrada de `clip_files` no `match.json`
/// da partida. Só aceita arquivo `.mp4` que exista dentro da pasta base.
pub fn delete_clip(root: &Path, rel: &str) -> Result<(), String> {
    let p = safe_join(root, rel).filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "mp4")).ok_or("Clip não encontrado.")?;
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    fs::remove_file(&p).map_err(|e| format!("Não consegui apagar (o arquivo está aberto em outro programa?): {e}"))?;
    let _ = fs::remove_file(p.with_extension("json"));
    if let Some(dir) = p.parent() {
        let mj = dir.join("match.json");
        if let Some(mut v) = read_json(&mj) {
            if let Some(list) = v.get_mut("clip_files").and_then(Value::as_array_mut) {
                list.retain(|c| c["file"].as_str() != Some(name.as_str()));
                let n = list.len();
                v["clips"] = json!(n);
                let _ = fs::write(&mj, serde_json::to_string_pretty(&v).unwrap_or_default());
            }
        }
    }
    Ok(())
}

/// Linha do tempo de uma partida: `match.json` + eventos do `timeline.jsonl`.
pub fn timeline(root: &Path, rel_dir: &str) -> Option<Value> {
    let dir = safe_join(root, rel_dir)?;
    if !dir.is_dir() {
        return None;
    }
    let events: Vec<Value> = fs::read_to_string(dir.join("timeline.jsonl"))
        .map(|t| t.lines().filter_map(|l| serde_json::from_str(l).ok()).take(5000).collect())
        .unwrap_or_default();
    Some(json!({"match": read_json(&dir.join("match.json")).unwrap_or(json!({})), "events": events}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> (PathBuf, Config) {
        let tmp = std::env::temp_dir().join(format!("cr-lib-{}-{}", std::process::id(), rand_suffix()));
        let _ = fs::remove_dir_all(&tmp);
        let day = tmp.join("League of Legends").join("2026-12-04");
        let m = day.join("partida-01_14-00-00");
        fs::create_dir_all(&m).unwrap();
        fs::write(m.join("14-05-00_kill.mp4"), b"0123456789").unwrap();
        fs::write(m.join("14-05-00_kill.json"), r#"{"kind":"kill","duration_secs":14.0,"events":[{"kind":"kill","at_secs":11.0}],"match":{"clip_starts_at_secs":289.0}}"#).unwrap();
        fs::write(m.join("match.json"), r#"{"number":1,"started_at":"2026-12-04T14:00:00-03:00","ended_at":null,"duration_secs":1500,"info":{"champion":"Ahri"},"events":3}"#).unwrap();
        fs::write(m.join("timeline.jsonl"), "{\"kind\":\"kill\",\"match_t_secs\":300.0,\"clipped\":true}\nlixo\n").unwrap();
        fs::write(day.join("09-00-00_manual.mp4"), b"x").unwrap();
        let mut c = Config::default();
        c.output_dir = tmp.clone();
        (tmp, c)
    }

    fn rand_suffix() -> u128 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    }

    #[test]
    fn usage_counts_only_clips_in_game_folders() {
        let base = std::env::temp_dir().join(format!("clutch-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let cfg = Config { output_dir: base.clone(), ..Config::default() };
        let day = base.join(&cfg.folders.cs2).join("2026-12-05").join("partida-01");
        std::fs::create_dir_all(&day).unwrap();
        std::fs::write(day.join("a.mp4"), [0u8; 100]).unwrap();
        std::fs::write(day.join("a.json"), [0u8; 50]).unwrap();
        std::fs::write(base.join("filme-meu.mp4"), [0u8; 999]).unwrap();
        assert_eq!(usage_bytes(&cfg), 100);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn scans_matches_clips_and_loose_files() {
        let (tmp, mut c) = tree();
        c.folders.lol = "League of Legends".into();
        let v = scan(&c);
        let d = &v["days"][0];
        assert_eq!((d["date"].as_str(), d["game"].as_str()), (Some("2026-12-04"), Some("lol")));
        let m = &d["matches"][0];
        assert_eq!(m["info"]["champion"], "Ahri");
        assert_eq!(m["clips"][0]["kind"], "kill");
        assert_eq!(m["clips"][0]["match_start_secs"], 289.0);
        assert_eq!(m["clips"][0]["file"], "League of Legends/2026-12-04/partida-01_14-00-00/14-05-00_kill.mp4");
        assert_eq!(d["loose"][0]["kind"], "manual", "tipo vem do nome quando não há .json");
        let t = timeline(&tmp, m["dir"].as_str().unwrap()).unwrap();
        assert_eq!(t["events"].as_array().unwrap().len(), 1, "linha inválida é ignorada");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn paths_cannot_escape_the_base() {
        let (tmp, _) = tree();
        assert!(safe_join(&tmp, "League of Legends/2026-12-04/09-00-00_manual.mp4").is_some());
        for bad in ["../x", "League of Legends/../../etc/passwd", "/etc/passwd", "a\\b", "C:/x", "", "League of Legends/2026-12-04/%2e%2e", "//servidor/pasta/x.mp4", "./x"] {
            assert!(safe_join(&tmp, bad).is_none(), "{bad}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc", tmp.join("link")).unwrap();
            assert!(safe_join(&tmp, "link/passwd").is_none(), "symlink para fora");
        }
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn deletes_only_a_clip_and_its_metadata() {
        let (tmp, _) = tree();
        let m = tmp.join("League of Legends/2026-12-04/partida-01_14-00-00");
        fs::write(m.join("match.json"), r#"{"clips":2,"clip_files":[{"file":"14-05-00_kill.mp4"},{"file":"outro.mp4"}]}"#).unwrap();
        for bad in ["../x.mp4", "League of Legends/2026-12-04/partida-01_14-00-00/match.json", "League of Legends/2026-12-04/partida-01_14-00-00", "nada.mp4"] {
            assert!(delete_clip(&tmp, bad).is_err(), "{bad}");
        }
        assert!(m.join("match.json").exists() && m.join("timeline.jsonl").exists());
        delete_clip(&tmp, "League of Legends/2026-12-04/partida-01_14-00-00/14-05-00_kill.mp4").unwrap();
        assert!(!m.join("14-05-00_kill.mp4").exists() && !m.join("14-05-00_kill.json").exists());
        assert!(m.join("timeline.jsonl").exists(), "a timeline fica");
        let v: Value = serde_json::from_str(&fs::read_to_string(m.join("match.json")).unwrap()).unwrap();
        assert_eq!((v["clips"].as_u64(), v["clip_files"].as_array().map(Vec::len)), (Some(1), Some(1)));
        assert!(delete_clip(&tmp, "League of Legends/2026-12-04/partida-01_14-00-00/14-05-00_kill.mp4").is_err(), "já apagado");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn excluir_partida_devolve_os_clips_ao_dia_sem_sobrescrever() {
        let tmp = std::env::temp_dir().join(format!("cr-delmatch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let day = tmp.join("Jogo/2026-12-05");
        let m = day.join("partida-01_10-00-00");
        fs::create_dir_all(&m).unwrap();
        fs::write(day.join("a.mp4"), "solto").unwrap();
        fs::write(m.join("a.mp4"), "da partida").unwrap();
        fs::write(m.join("a.json"), r#"{"kind":"manual","match":{"folder":"x"}}"#).unwrap();
        fs::write(m.join("timeline.jsonl"), "{}\n").unwrap();
        fs::write(m.join("match.json"), r#"{"ended_at":null}"#).unwrap();
        let rel = "Jogo/2026-12-05/partida-01_10-00-00";
        assert!(delete_match(&tmp, rel).is_err(), "aberta");
        fs::write(m.join("match.json"), r#"{"ended_at":"agora"}"#).unwrap();
        assert!(delete_match(&tmp, "Jogo/2026-12-05").is_err(), "só pasta de partida");
        assert_eq!(delete_match(&tmp, rel), Ok(1));
        assert!(!m.exists());
        assert_eq!(fs::read_to_string(day.join("a.mp4")).unwrap(), "solto");
        assert_eq!(fs::read_to_string(day.join("a_2.mp4")).unwrap(), "da partida");
        assert!(!fs::read_to_string(day.join("a_2.json")).unwrap().contains("match"));
        assert!(day.join("timeline.jsonl").exists());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn decodes_percent_and_parses_ranges() {
        assert_eq!(percent_decode("Counter-Strike%202/a%C3%A7").as_deref(), Some("Counter-Strike 2/aç"));
        assert!(percent_decode("%zz").is_none());
        use Range::*;
        assert_eq!(parse_range("bytes=0-", 100), Part(0, 99));
        assert_eq!(parse_range("bytes=10-19", 100), Part(10, 19));
        assert_eq!(parse_range("bytes=90-500", 100), Part(90, 99));
        assert_eq!(parse_range("bytes=-10", 100), Part(90, 99));
        assert_eq!(parse_range("bytes=-99999999999999999999", 100), Part(0, 99));
        assert_eq!(parse_range("bytes=100-", 100), Unsatisfiable);
        assert_eq!(parse_range("bytes=-0", 100), Unsatisfiable);
        assert_eq!(parse_range("bytes=0-", 0), Unsatisfiable);
        assert_eq!(parse_range("bytes=5-2", 100), Full);
        assert_eq!(parse_range("bytes=0-1,5-6", 100), Full);
        assert_eq!(parse_range("items=0-1", 100), Full);
        assert_eq!(parse_range("lixo", 100), Full);
    }
}
