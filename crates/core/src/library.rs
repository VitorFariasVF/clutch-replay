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
        "favorite": side.as_ref().and_then(|s| s["favorite"].as_bool()).unwrap_or(false),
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
                    "title": fs::read_to_string(m.join("nome.txt")).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()),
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

fn clip_path(root: &Path, rel: &str) -> Result<PathBuf, String> {
    safe_join(root, rel).filter(|p| p.is_file() && p.extension().is_some_and(|e| e == "mp4")).ok_or_else(|| "Clip não encontrado.".to_string())
}

/// Partidas abertas não podem ser mexidas: o gravador reescreve o `match.json` dela.
fn is_open(match_dir: &Path) -> bool {
    read_json(&match_dir.join("match.json")).is_some_and(|v| v["ended_at"].is_null())
}

fn match_dir_of(root: &Path, rel: &str) -> Result<PathBuf, String> {
    safe_join(root, rel).filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("partida-"))).ok_or_else(|| "Partida não encontrada.".to_string())
}

/// Marca ou desmarca um clip como favorito (guardado no `.json` dele).
pub fn set_favorite(root: &Path, rel: &str, on: bool) -> Result<(), String> {
    let side = clip_path(root, rel)?.with_extension("json");
    let mut v = read_json(&side).filter(Value::is_object).unwrap_or(json!({}));
    v["favorite"] = json!(on);
    fs::write(side, v.to_string()).map_err(|e| e.to_string())
}

/// Troca o nome do arquivo de um clip (sem a extensão) e devolve o caminho novo.
pub fn rename_clip(root: &Path, file: &str, new_stem: &str) -> Result<String, String> {
    let p = clip_path(root, file)?;
    let stem = new_stem.trim();
    if stem.is_empty() || stem.len() > 80 || stem.starts_with('.') || stem.chars().any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c)) {
        return Err("Nome inválido: use letras, números, espaço, - e _ (até 80).".into());
    }
    let dir = p.parent().ok_or("Clip sem pasta.")?;
    let to = dir.join(format!("{stem}.mp4"));
    if to.exists() {
        return Err("Já existe um clip com esse nome.".into());
    }
    let old = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    fs::rename(&p, &to).map_err(|e| format!("Não consegui renomear (o arquivo está aberto?): {e}"))?;
    let _ = fs::rename(p.with_extension("json"), to.with_extension("json"));
    let mj = dir.join("match.json");
    if let Some(mut v) = read_json(&mj).filter(|_| !is_open(dir)) {
        for c in v.get_mut("clip_files").and_then(Value::as_array_mut).into_iter().flatten() {
            if c["file"].as_str() == Some(old.as_str()) {
                c["file"] = json!(format!("{stem}.mp4"));
            }
        }
        let _ = fs::write(&mj, serde_json::to_string_pretty(&v).unwrap_or_default());
    }
    Ok(rel(&root.canonicalize().unwrap_or_else(|_| root.to_path_buf()), &to))
}

/// Dá um nome à partida (vazio = volta ao padrão). Fica em `nome.txt`, que o gravador não reescreve.
pub fn rename_match(root: &Path, rel_dir: &str, title: &str) -> Result<(), String> {
    let dir = match_dir_of(root, rel_dir)?;
    let t = title.trim();
    if t.chars().count() > 60 || t.chars().any(char::is_control) {
        return Err("Nome da partida inválido (até 60 caracteres, sem quebras de linha).".into());
    }
    if t.is_empty() {
        let _ = fs::remove_file(dir.join("nome.txt"));
        return Ok(());
    }
    fs::write(dir.join("nome.txt"), t).map_err(|e| e.to_string())
}

/// Move um clip para outra partida do mesmo dia, ou (`dest` vazio) para a pasta do dia.
pub fn move_clip(root: &Path, file: &str, dest: &str) -> Result<String, String> {
    let p = clip_path(root, file)?;
    let from = p.parent().ok_or("Clip sem pasta.")?.to_path_buf();
    let is_match = |d: &Path| d.file_name().is_some_and(|n| n.to_string_lossy().starts_with("partida-"));
    let day = if is_match(&from) { from.parent().ok_or("Sem pasta do dia.")?.to_path_buf() } else { from.clone() };
    let to_dir = if dest.is_empty() { day.clone() } else { match_dir_of(root, dest)? };
    if to_dir.parent() != Some(day.as_path()) && to_dir != day {
        return Err("Só dá para mover para uma partida do mesmo dia e jogo.".into());
    }
    if to_dir == from {
        return Err("O clip já está aí.".into());
    }
    if [&from, &to_dir].into_iter().any(|d| is_match(d) && is_open(d)) {
        return Err("Há uma partida aberta nesse movimento: encerre antes.".into());
    }
    let stem = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut to = to_dir.join(format!("{stem}.mp4"));
    let mut n = 2;
    while to.exists() || to.with_extension("json").exists() {
        to = to_dir.join(format!("{stem}_{n}.mp4"));
        n += 1;
    }
    fs::rename(&p, &to).map_err(|e| format!("Não consegui mover (aberto em outro programa?): {e}"))?;
    let name = to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let side = p.with_extension("json");
    let mut secs = Value::Null;
    if let Some(mut v) = read_json(&side) {
        secs = v["duration_secs"].clone();
        if let Some(o) = v.as_object_mut() {
            o.remove("match");
            if is_match(&to_dir) {
                o.insert("match".into(), json!({"folder": to_dir.file_name().map(|n| n.to_string_lossy().into_owned())}));
            }
        }
        if fs::write(to.with_extension("json"), v.to_string()).is_ok() {
            let _ = fs::remove_file(&side);
        }
    }
    let old = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let patch = |dir: &Path, f: &dyn Fn(&mut Vec<Value>)| {
        let mj = dir.join("match.json");
        if let Some(mut v) = read_json(&mj) {
            if let Some(list) = v.get_mut("clip_files").and_then(Value::as_array_mut) {
                f(list);
                let n = list.len();
                v["clips"] = json!(n);
                let _ = fs::write(&mj, serde_json::to_string_pretty(&v).unwrap_or_default());
            }
        }
    };
    if is_match(&from) {
        patch(&from, &|l| l.retain(|c| c["file"].as_str() != Some(old.as_str())));
    }
    if is_match(&to_dir) {
        patch(&to_dir, &|l| l.push(json!({"file": name, "duration_secs": secs})));
    }
    Ok(rel(&root.canonicalize().unwrap_or_else(|_| root.to_path_buf()), &to))
}

/// Exclui a partida E os clips dela. Devolve quantos clips foram apagados.
pub fn delete_match_all(root: &Path, rel_dir: &str) -> Result<usize, String> {
    let dir = match_dir_of(root, rel_dir)?;
    if is_open(&dir) {
        return Err("A partida ainda está aberta: encerre antes de excluir.".into());
    }
    let clips = mp4s(&dir);
    for c in &clips {
        fs::remove_file(c).map_err(|e| format!("Não consegui apagar {} (aberto em outro programa?): {e}", c.display()))?;
        let _ = fs::remove_file(c.with_extension("json"));
    }
    for f in ["match.json", "timeline.jsonl", "nome.txt"] {
        let _ = fs::remove_file(dir.join(f));
    }
    // Se você guardou outros arquivos ali, a pasta fica.
    let _ = fs::remove_dir(&dir);
    Ok(clips.len())
}

/// Nome livre na pasta: `base.mp4`, `base_2.mp4`...
fn free_name(dir: &Path, base: &str) -> PathBuf {
    let mut out = dir.join(format!("{base}.mp4"));
    let mut n = 2;
    while out.exists() {
        out = dir.join(format!("{base}_{n}.mp4"));
        n += 1;
    }
    out
}

fn write_side(out: &Path, kind: &str, secs: f64) {
    let _ = fs::write(out.with_extension("json"), json!({"kind": kind, "duration_secs": (secs * 10.0).round() / 10.0, "started_at": chrono::Local::now().to_rfc3339()}).to_string());
}

/// Salva um corte do clip (de `start` a `end`, em segundos) como outro arquivo na mesma pasta.
/// O original não muda. Devolve o caminho relativo do novo clip.
pub fn trim_clip(root: &Path, file: &str, start: f64, end: f64) -> Result<String, String> {
    let p = clip_path(root, file)?;
    let dir = p.parent().ok_or("Clip sem pasta.")?;
    let stem = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let out = free_name(dir, &format!("{stem}_corte"));
    crate::clips::edit::trim(&p, &out, start, end).map_err(|e| {
        let _ = fs::remove_file(&out);
        format!("Não consegui cortar: {e}")
    })?;
    write_side(&out, "corte", end - start);
    Ok(rel(&root.canonicalize().unwrap_or_else(|_| root.to_path_buf()), &out))
}

/// Junta todos os clips da partida, em ordem de nome, num vídeo só (sem recodificar).
pub fn join_match(root: &Path, rel_dir: &str) -> Result<String, String> {
    let dir = match_dir_of(root, rel_dir)?;
    let clips: Vec<PathBuf> = mp4s(&dir).into_iter().filter(|c| !c.file_name().is_some_and(|n| n.to_string_lossy().starts_with("juntado"))).collect();
    if clips.len() < 2 {
        return Err("A partida precisa de pelo menos dois clips para juntar.".into());
    }
    let out = free_name(&dir, &format!("juntado_{}", chrono::Local::now().format("%H-%M-%S")));
    let refs: Vec<&Path> = clips.iter().map(PathBuf::as_path).collect();
    crate::clips::edit::join(&refs, &out).map_err(|e| {
        let _ = fs::remove_file(&out);
        format!("Não consegui juntar: {e}")
    })?;
    let secs: f64 = clips.iter().filter_map(|c| read_json(&c.with_extension("json"))?["duration_secs"].as_f64()).sum();
    write_side(&out, "juntado", secs);
    Ok(rel(&root.canonicalize().unwrap_or_else(|_| root.to_path_buf()), &out))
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
    fn favoritar_renomear_mover_e_excluir_tudo() {
        let tmp = std::env::temp_dir().join(format!("cr-edit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let day = tmp.join("Jogo/2026-12-05");
        let (a, b) = (day.join("partida-01_10-00-00"), day.join("partida-02_11-00-00"));
        for m in [&a, &b] {
            fs::create_dir_all(m).unwrap();
            fs::write(m.join("match.json"), r#"{"ended_at":"x","clips":1,"clip_files":[{"file":"c.mp4"}]}"#).unwrap();
        }
        fs::write(a.join("c.mp4"), "video").unwrap();
        let rel_c = "Jogo/2026-12-05/partida-01_10-00-00/c.mp4";
        set_favorite(&tmp, rel_c, true).unwrap();
        assert_eq!(read_json(&a.join("c.json")).unwrap()["favorite"], true);
        assert!(rename_clip(&tmp, rel_c, "../x").is_err());
        let novo = rename_clip(&tmp, rel_c, "ace na dust").unwrap();
        assert!(a.join("ace na dust.mp4").exists() && a.join("ace na dust.json").exists());
        assert_eq!(read_json(&a.join("match.json")).unwrap()["clip_files"][0]["file"], "ace na dust.mp4");
        let movido = move_clip(&tmp, &novo, "Jogo/2026-12-05/partida-02_11-00-00").unwrap();
        assert!(b.join("ace na dust.mp4").exists() && !a.join("ace na dust.mp4").exists());
        assert_eq!((read_json(&a.join("match.json")).unwrap()["clips"].as_u64(), read_json(&b.join("match.json")).unwrap()["clips"].as_u64()), (Some(0), Some(2)));
        assert!(move_clip(&tmp, &movido, "Jogo/2026-12-05/partida-02_11-00-00").is_err(), "já está lá");
        let solto = move_clip(&tmp, &movido, "").unwrap();
        assert!(day.join("ace na dust.mp4").exists() && read_json(&day.join("ace na dust.json")).unwrap().get("match").is_none());
        assert_eq!(solto, "Jogo/2026-12-05/ace na dust.mp4");
        rename_match(&tmp, "Jogo/2026-12-05/partida-01_10-00-00", "ranked").unwrap();
        assert_eq!(fs::read_to_string(a.join("nome.txt")).unwrap(), "ranked");
        fs::write(b.join("x.mp4"), "v").unwrap();
        assert_eq!(delete_match_all(&tmp, "Jogo/2026-12-05/partida-02_11-00-00"), Ok(1));
        assert!(!b.exists() && day.join("ace na dust.mp4").exists());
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
