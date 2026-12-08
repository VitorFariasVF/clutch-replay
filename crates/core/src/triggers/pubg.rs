//! PUBG não tem API local, então o gatilho automático reconhece o AVISO DE KILL NA TELA.
//!
//! O app aprende o aviso na SUA tela (resolução, idioma e escala de HUD variam):
//!  1. em jogo, ao ver o aviso, você aperta o atalho do clip manual; o app guarda os últimos
//!     segundos como quadros pequenos (640x360, cinza);
//!  2. na tela de configuração você marca a região do aviso num desses quadros;
//!  3. durante o jogo, o app compara essa região (correlação normalizada) ~4x por segundo.
//! Só lê pixels de uma captura de tela já existente: não toca no jogo.
use crate::base::events::{Game, Kind, SharedGame, TriggerEvent};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, Ordering::Relaxed}, mpsc::{Receiver, Sender}, Arc},
    time::{Duration, Instant},
};

/// Tamanho do quadro de análise (a GPU reduz a tela para isso).
pub const W: usize = 640;
pub const H: usize = 360;
pub const MAX_TEMPLATES: usize = 8;
const COOLDOWN: Duration = Duration::from_secs(5);
const SEARCH_MARGIN: usize = 6;
const THUMB_EVERY: Duration = Duration::from_millis(500);
const THUMB_COUNT: usize = 24; // 12 s a 2 quadros/s

#[derive(Clone)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Gray {
    pub fn crop(&self, x: usize, y: usize, w: usize, h: usize) -> Option<Gray> {
        if w == 0 || h == 0 || x + w > self.w || y + h > self.h {
            return None;
        }
        let mut px = Vec::with_capacity(w * h);
        for row in y..y + h {
            px.extend_from_slice(&self.px[row * self.w + x..row * self.w + x + w]);
        }
        Some(Gray { w, h, px })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Template {
    pub id: String,
    /// "kill", "death" ou "win"
    pub kind: String,
    /// Posição onde o aviso aparece no quadro de análise.
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    /// 0–1: quão parecido precisa ser. Maior = mais exigente.
    pub threshold: f32,
    pub px: Vec<u8>,
    /// Nome dado pelo usuário ao gatilho (ex.: "Ace"). Vazio nos modelos antigos.
    #[serde(default)]
    pub name: String,
    /// Gatilho ligado. Os modelos antigos (sem o campo) valem como ligados.
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

/// Canal por onde a captura entrega quadros pequenos ao analisador, e interruptor que a
/// captura consulta para só ler a tela quando o PUBG está aberto e o recurso ligado.
#[derive(Clone)]
pub struct SmallSink {
    pub tx: std::sync::mpsc::SyncSender<Gray>,
    pub active: Arc<AtomicBool>,
}

pub fn kind_of(label: &str) -> Option<Kind> {
    match label {
        "kill" => Some(Kind::Kill),
        "death" => Some(Kind::Death),
        "win" => Some(Kind::Objective),
        "knockout" => Some(Kind::Knockout),
        "headshot" => Some(Kind::Headshot),
        "knocked" => Some(Kind::Knocked),
        // Telas que marcam a partida (o PUBG não tem API local que avise).
        "start" => Some(Kind::MatchStart),
        "end" => Some(Kind::MatchEnd),
        _ => None,
    }
}

/// Filtra início e fim vistos na tela: a mesma tela fica vários segundos visível e o modelo
/// dispararia de novo a cada intervalo. Só deixa passar o primeiro início e o primeiro fim.
#[derive(Default)]
pub struct MatchGate {
    in_match: bool,
    last_start: Option<Instant>,
}

/// A tela de início fica visível por um tempo; repetições dentro disto são a mesma partida.
pub const START_REPEAT: Duration = Duration::from_secs(90);

impl MatchGate {
    /// O PUBG fechou: começa do zero na próxima vez.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Devolve o que deve seguir para o gravador (vazio = ignorar).
    pub fn pass(&mut self, k: Kind) -> Vec<Kind> {
        self.pass_at(k, Instant::now())
    }

    /// Igual a [`MatchGate::pass`], com o instante explícito (testes).
    pub fn pass_at(&mut self, k: Kind, now: Instant) -> Vec<Kind> {
        match k {
            // Mesma tela de início ainda visível. Um início bem depois vale mesmo sem termos visto
            // o fim (morreu e voltou ao lobby sem o modelo "fim"): a partida anterior fecha sozinha.
            Kind::MatchStart if self.last_start.is_some_and(|t| now.duration_since(t) < START_REPEAT) => vec![],
            Kind::MatchStart => {
                self.in_match = true;
                self.last_start = Some(now);
                vec![k]
            }
            Kind::MatchEnd if !self.in_match => vec![],
            Kind::MatchEnd => {
                self.in_match = false;
                vec![k]
            }
            // "vitória" também encerra a partida.
            Kind::Objective => {
                let was = std::mem::replace(&mut self.in_match, false);
                if was { vec![k, Kind::MatchEnd] } else { vec![k] }
            }
            k => {
                self.in_match = true; // uma ação dentro da partida, mesmo sem ter visto o início
                vec![k]
            }
        }
    }
}

// ---------- armazenamento ----------

/// Pasta dos modelos de tela de um jogo: o PUBG tem a dele; os jogos adicionados, uma por nome.
/// `None` para quem já tem API própria (CS2, LoL) ou nome inseguro.
pub fn game_dir(game: Game) -> Option<PathBuf> {
    match game {
        Game::Pubg => Some(pubg_dir()),
        Game::Other(name) => folder_dir(name),
        _ => None,
    }
}

/// Pasta dos modelos de um jogo adicionado, pelo nome da pasta dos clips dele.
pub fn folder_dir(name: &str) -> Option<PathBuf> {
    let safe = !name.is_empty() && name.len() <= 60 && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.')) && !name.starts_with('.');
    safe.then(|| crate::base::config::config_path().parent().map(|p| p.join("tela").join(name)).unwrap_or_else(|| PathBuf::from("tela").join(name)))
}

pub fn pubg_dir() -> PathBuf {
    crate::base::config::config_path().parent().map(|p| p.join("pubg")).unwrap_or_else(|| PathBuf::from("pubg"))
}
fn refs_dir(dir: &Path) -> PathBuf { dir.join("refs") }
pub fn shots_dir(dir: &Path) -> PathBuf { dir.join("shots") }
pub fn shot_path(dir: &Path, n: usize) -> PathBuf { shots_dir(dir).join(format!("shot_{n:02}.bmp")) }

pub fn id_is_safe(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn load_templates(dir: &Path) -> Vec<Template> {
    let mut v: Vec<Template> = std::fs::read_dir(refs_dir(dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .filter(|t: &Template| t.px.len() == t.w * t.h && kind_of(&t.kind).is_some())
        .collect();
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}

/// Só os gatilhos ligados: é o que a leitura de tela usa.
pub fn active_templates(dir: &Path) -> Vec<Template> {
    let mut v = load_templates(dir);
    v.retain(|t| t.enabled);
    v
}

pub fn save_template(dir: &Path, t: &Template) -> anyhow::Result<()> {
    anyhow::ensure!(id_is_safe(&t.id), "id inválido");
    std::fs::create_dir_all(refs_dir(dir))?;
    std::fs::write(refs_dir(dir).join(format!("{}.json", t.id)), serde_json::to_vec(t)?)?;
    Ok(())
}

pub fn delete_template(dir: &Path, id: &str) -> bool {
    id_is_safe(id) && std::fs::remove_file(refs_dir(dir).join(format!("{id}.json"))).is_ok()
}

pub fn shots_count(dir: &Path) -> usize {
    (0..THUMB_COUNT).filter(|&n| shot_path(dir, n).exists()).count()
}

/// Constrói um modelo a partir de um quadro e uma região marcada. Recusa regiões sem contraste.
pub fn make_template(shot: &Gray, x: usize, y: usize, w: usize, h: usize, kind: &str, threshold: f32) -> Result<Template, String> {
    if kind_of(kind).is_none() {
        return Err("Tipo deve ser kill, knockout, headshot, death, knocked ou win.".into());
    }
    if !(0.5..=0.99).contains(&threshold) {
        return Err("O limite deve estar entre 0,50 e 0,99.".into());
    }
    if w < 16 || h < 8 || w * h > 40_000 {
        return Err("Região muito pequena ou muito grande (mín. 16x8, máx. 40 mil pixels).".into());
    }
    let crop = shot.crop(x, y, w, h).ok_or("Região fora do quadro.")?;
    let mean = crop.px.iter().map(|&p| p as f32).sum::<f32>() / crop.px.len() as f32;
    let var = crop.px.iter().map(|&p| (p as f32 - mean).powi(2)).sum::<f32>() / crop.px.len() as f32;
    if var.sqrt() < 8.0 {
        return Err("Região sem contraste: marque o texto/ícone do aviso, não uma área lisa.".into());
    }
    let id = format!("t{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    Ok(Template { id, kind: kind.into(), x, y, w, h, threshold, px: crop.px, name: String::new(), enabled: true })
}

// ---------- BMP 8 bits (para o navegador mostrar os quadros) ----------

pub fn bmp_bytes(g: &Gray) -> Vec<u8> {
    let row = g.w.div_ceil(4) * 4;
    let mut b = Vec::with_capacity(1078 + row * g.h);
    b.extend_from_slice(b"BM");
    b.extend_from_slice(&((1078 + row * g.h) as u32).to_le_bytes());
    b.extend_from_slice(&[0; 4]);
    b.extend_from_slice(&1078u32.to_le_bytes());
    b.extend_from_slice(&40u32.to_le_bytes());
    b.extend_from_slice(&(g.w as i32).to_le_bytes());
    b.extend_from_slice(&(g.h as i32).to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&8u16.to_le_bytes());
    b.extend_from_slice(&[0; 24]);
    for i in 0..=255u8 {
        b.extend_from_slice(&[i, i, i, 0]);
    }
    for y in (0..g.h).rev() {
        b.extend_from_slice(&g.px[y * g.w..(y + 1) * g.w]);
        b.extend(std::iter::repeat(0).take(row - g.w));
    }
    b
}

pub fn read_bmp(b: &[u8]) -> Option<Gray> {
    if b.len() < 1078 || &b[0..2] != b"BM" || u16::from_le_bytes([b[28], b[29]]) != 8 {
        return None;
    }
    let w = i32::from_le_bytes(b[18..22].try_into().ok()?) as usize;
    let h = i32::from_le_bytes(b[22..26].try_into().ok()?) as usize;
    let off = u32::from_le_bytes(b[10..14].try_into().ok()?) as usize;
    let row = w.div_ceil(4) * 4;
    if w == 0 || h == 0 || b.len() < off + row * h {
        return None;
    }
    let mut px = Vec::with_capacity(w * h);
    for y in (0..h).rev() {
        px.extend_from_slice(&b[off + y * row..off + y * row + w]);
    }
    Some(Gray { w, h, px })
}

// ---------- comparação ----------

struct Prepared {
    t: Template,
    mean: f32,
    norm: f32,
    /// Média e norma usando só 1 pixel a cada 2 (busca grossa).
    coarse: (f32, f32),
}

/// Média e norma (desvio) do modelo, olhando 1 pixel a cada `step`.
fn stats(t: &Template, step: usize) -> (f32, f32) {
    let px: Vec<f32> = (0..t.h).step_by(step).flat_map(|y| (0..t.w).step_by(step).map(move |x| (y, x))).map(|(y, x)| t.px[y * t.w + x] as f32).collect();
    let mean = px.iter().sum::<f32>() / px.len().max(1) as f32;
    (mean, px.iter().map(|p| (p - mean).powi(2)).sum::<f32>().sqrt())
}

impl Prepared {
    fn new(t: Template) -> Self {
        let (mean, norm) = stats(&t, 1);
        let coarse = stats(&t, 2);
        Self { t, mean, norm, coarse }
    }

    /// Correlação normalizada (-1..1) do modelo posicionado em (ox, oy) no quadro. Com `step` 2 só
    /// olha 1 pixel a cada 2 em cada direção (4 vezes mais rápido, um pouco menos preciso).
    fn ncc_at(&self, f: &Gray, ox: usize, oy: usize, step: usize) -> f32 {
        let (w, h) = (self.t.w, self.t.h);
        let (mean, norm) = if step == 1 { (self.mean, self.norm) } else { self.coarse };
        let (mut n, mut sf, mut sff, mut sft) = (0f32, 0f32, 0f32, 0f32);
        for y in (0..h).step_by(step) {
            let fr = &f.px[(oy + y) * f.w + ox..(oy + y) * f.w + ox + w];
            let tr = &self.t.px[y * w..(y + 1) * w];
            for x in (0..w).step_by(step) {
                let (a, b) = (fr[x] as f32, tr[x] as f32);
                n += 1.0;
                sf += a;
                sff += a * a;
                sft += a * b;
            }
        }
        let var = sff - sf * sf / n;
        if var < 1.0 || norm < 1e-3 {
            return 0.0;
        }
        (sft - sf * mean) / (var.sqrt() * norm)
    }

    /// Melhor correlação perto da posição original (tolera pequenos deslocamentos). Busca grossa
    /// em poucas posições; só refina quando algo se parece com o modelo. Antes eram 169 posições
    /// completas por quadro e por modelo, o que pesava no jogo.
    fn best(&self, f: &Gray) -> f32 {
        if self.t.x + self.t.w > f.w || self.t.y + self.t.h > f.h {
            return 0.0;
        }
        let (x0, x1) = (self.t.x.saturating_sub(SEARCH_MARGIN), (self.t.x + SEARCH_MARGIN).min(f.w - self.t.w));
        let (y0, y1) = (self.t.y.saturating_sub(SEARCH_MARGIN), (self.t.y + SEARCH_MARGIN).min(f.h - self.t.h));
        let mut coarse = (-1f32, self.t.x.min(x1), self.t.y.min(y1));
        for oy in (y0..=y1).step_by(3) {
            for ox in (x0..=x1).step_by(3) {
                let s = self.ncc_at(f, ox, oy, 2);
                if s > coarse.0 {
                    coarse = (s, ox, oy);
                }
            }
        }
        // Longe de parecido: não vale refinar.
        if coarse.0 < self.t.threshold * 0.6 {
            return coarse.0;
        }
        let mut best = -1f32;
        for oy in coarse.2.saturating_sub(2).max(y0)..=(coarse.2 + 2).min(y1) {
            for ox in coarse.1.saturating_sub(2).max(x0)..=(coarse.1 + 2).min(x1) {
                best = best.max(self.ncc_at(f, ox, oy, 1));
            }
        }
        best
    }
}

/// Quão parecido o modelo é com este quadro (0 a 1; usado para testar um modelo num vídeo).
pub fn score(t: &Template, frame: &Gray) -> f32 {
    Prepared::new(t.clone()).best(frame).max(0.0)
}

pub struct Matcher {
    templates: Vec<Prepared>,
    streak: HashMap<String, u8>,
    last_fire: HashMap<String, Instant>,
}

impl Matcher {
    pub fn new(templates: Vec<Template>) -> Self {
        Self { templates: templates.into_iter().map(Prepared::new).collect(), streak: HashMap::new(), last_fire: HashMap::new() }
    }

    /// Dispara quando o modelo casa em 2 quadros seguidos (o aviso fica vários segundos na tela)
    /// e respeita 5 s de intervalo por modelo.
    pub fn feed(&mut self, f: &Gray, now: Instant) -> Vec<Kind> {
        let mut out = vec![];
        for p in &self.templates {
            let hit = p.best(f) >= p.t.threshold;
            let s = self.streak.entry(p.t.id.clone()).or_insert(0);
            *s = if hit { s.saturating_add(1) } else { 0 };
            if *s >= 2 && self.last_fire.get(&p.t.id).is_none_or(|t| now.duration_since(*t) >= COOLDOWN) {
                self.last_fire.insert(p.t.id.clone(), now);
                if let Some(k) = kind_of(&p.t.kind) {
                    out.push(k);
                }
            }
        }
        out
    }
}

// ---------- quadros recentes (para calibrar) ----------

pub struct Thumbs {
    frames: VecDeque<Gray>,
}

impl Thumbs {
    pub fn new() -> Self { Self { frames: VecDeque::new() } }

    pub fn push(&mut self, f: Gray) {
        self.frames.push_back(f);
        while self.frames.len() > THUMB_COUNT {
            self.frames.pop_front();
        }
    }

    /// Grava os quadros recentes em shots/ (do mais novo, 00, ao mais velho).
    pub fn freeze(&self, dir: &Path) -> std::io::Result<usize> {
        let sd = shots_dir(dir);
        std::fs::create_dir_all(&sd)?;
        for n in 0..THUMB_COUNT {
            let _ = std::fs::remove_file(shot_path(dir, n));
        }
        for (n, f) in self.frames.iter().rev().enumerate() {
            std::fs::write(shot_path(dir, n), bmp_bytes(f))?;
        }
        Ok(self.frames.len())
    }
}

// ---------- tarefa de análise ----------

/// Recebe quadros pequenos da captura (só enquanto o PUBG está aberto e o recurso ligado).
pub fn run(
    cfg: crate::base::config::SharedCfg,
    game: SharedGame,
    freeze: Arc<AtomicBool>,
    rx: Receiver<Gray>,
    tx: Sender<TriggerEvent>,
    stop: Arc<AtomicBool>,
) {
    let mut dir = pubg_dir();
    let mut current: Option<Game> = None;
    let mut matcher = Matcher::new(active_templates(&dir));
    let mut thumbs = Thumbs::new();
    let mut gate = MatchGate::default();
    let (mut last_reload, mut last_thumb) = (Instant::now(), Instant::now() - THUMB_EVERY);
    while !stop.load(Relaxed) {
        let frame = match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(f) => f,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                // Sem quadros: o jogo pode ter fechado no meio da partida.
                if !matches!(*game.lock().unwrap(), Some(Game::Pubg | Game::Other(_))) {
                    gate.reset();
                }
                continue;
            }
            Err(_) => break,
        };
        let now_game = *game.lock().unwrap();
        let wanted = match now_game {
            Some(Game::Pubg) if cfg.read().unwrap().pubg.enabled => now_game,
            Some(Game::Other(n)) if cfg.read().unwrap().screen_on(n) => now_game,
            _ => None,
        };
        // Jogo novo: outra pasta de modelos e outro começo de partida.
        if wanted != current {
            current = wanted;
            gate.reset();
            if let Some(d) = wanted.and_then(game_dir) {
                dir = d;
            }
            last_reload = Instant::now() - Duration::from_secs(10);
        }
        let Some(game_now) = wanted else { continue };
        if last_reload.elapsed() > Duration::from_secs(3) {
            matcher = Matcher::new(active_templates(&dir)); // pega modelos novos/apagados da tela
            last_reload = Instant::now();
        }
        if last_thumb.elapsed() >= THUMB_EVERY {
            thumbs.push(frame.clone());
            last_thumb = Instant::now();
        }
        if freeze.swap(false, Relaxed) {
            match thumbs.freeze(&dir) {
                Ok(n) => crate::clog!("[pubg] {n} quadros guardados para calibração"),
                Err(e) => crate::clog!("[pubg] falha ao guardar quadros: {e}"),
            }
        }
        for k in matcher.feed(&frame, Instant::now()) {
            for k in gate.pass(k) {
                let _ = tx.send(TriggerEvent::now(game_now, k));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Quadro de teste com textura, e o modelo recortado dele.
    fn frame_and_template(x: usize, y: usize) -> (Gray, Template) {
        let px: Vec<u8> = (0..W * H).map(|i| (((i % W) * 7 + (i / W) * 13) % 251) as u8 ^ ((i * 2654435761usize >> 7) as u8 & 0x3F)).collect();
        let frame = Gray { w: W, h: H, px };
        let t = make_template(&frame, x, y, 80, 30, "kill", 0.8).unwrap();
        (frame, t)
    }

    #[test]
    fn busca_rapida_acha_o_modelo_no_lugar_e_deslocado_e_ignora_o_que_falta() {
        let (frame, t) = frame_and_template(200, 100);
        assert!(score(&t, &frame) > 0.99, "no lugar");
        // o aviso apareceu 5 pixels para o lado e para baixo
        let mut shifted = Gray { w: W, h: H, px: vec![0; W * H] };
        for y in 0..H - 5 {
            for x in 0..W - 5 {
                shifted.px[(y + 5) * W + x + 5] = frame.px[y * W + x];
            }
        }
        assert!(score(&t, &shifted) > 0.9, "deslocado: {}", score(&t, &shifted));
        let (other, _) = frame_and_template(10, 10);
        let mut flat = other;
        flat.px.iter_mut().enumerate().for_each(|(i, p)| *p = ((i * 31) % 97) as u8);
        assert!(score(&t, &flat) < t.threshold, "outra imagem não casa");
    }

    #[test]
    fn inicio_e_fim_pela_tela_passam_uma_vez() {
        let mut g = MatchGate::default();
        assert_eq!(g.pass(Kind::MatchEnd), vec![], "fim sem partida é ignorado");
        assert_eq!(g.pass(Kind::MatchStart), vec![Kind::MatchStart]);
        assert_eq!(g.pass(Kind::MatchStart), vec![], "a tela de início continua visível");
        let t = Instant::now();
        let mut h = MatchGate::default();
        assert_eq!(h.pass_at(Kind::MatchStart, t), vec![Kind::MatchStart]);
        assert_eq!(h.pass_at(Kind::MatchStart, t + START_REPEAT + Duration::from_secs(1)), vec![Kind::MatchStart], "partida seguinte sem ter visto o fim");
        assert_eq!(g.pass(Kind::Kill), vec![Kind::Kill]);
        assert_eq!(g.pass(Kind::MatchEnd), vec![Kind::MatchEnd]);
        assert_eq!(g.pass(Kind::MatchEnd), vec![]);
        // kill sem ter visto o início: a partida está acontecendo
        assert_eq!(g.pass(Kind::Knockout), vec![Kind::Knockout]);
        assert_eq!(g.pass(Kind::Objective), vec![Kind::Objective, Kind::MatchEnd]);
        assert_eq!(g.pass(Kind::Objective), vec![Kind::Objective]);
        assert_eq!(kind_of("start"), Some(Kind::MatchStart));
        assert_eq!(kind_of("end"), Some(Kind::MatchEnd));
    }

    /// Fundo com ruído + "aviso" (barras de texto) em (bx, by).
    fn frame(seed: u32, banner: Option<(usize, usize)>) -> Gray {
        let mut s = seed.wrapping_mul(2654435761).max(1);
        let mut rnd = move || { s ^= s << 13; s ^= s >> 17; s ^= s << 5; s };
        let mut px: Vec<u8> = (0..W * H).map(|_| 40 + (rnd() % 60) as u8).collect();
        if let Some((bx, by)) = banner {
            for y in 0..22 {
                for x in 0..140 {
                    // faixa escura com "letras" claras irregulares (padrão fixo)
                    let letter = (x / 7 + y / 5) % 3 == 0 && x % 7 < 4 && y % 5 < 3 && x > 6 && x < 134;
                    px[(by + y) * W + bx + x] = if letter { 235 } else { 25 };
                }
            }
        }
        Gray { w: W, h: H, px }
    }

    fn template_from(f: &Gray, kind: &str) -> Template {
        make_template(f, 250, 300, 140, 22, kind, 0.8).unwrap()
    }

    #[test]
    fn detects_banner_even_on_different_background_and_shifted() {
        let mut m = Matcher::new(vec![template_from(&frame(1, Some((250, 300))), "kill")]);
        let t0 = Instant::now();
        // outro fundo, aviso deslocado 3 px → casa (2 quadros seguidos)
        assert!(m.feed(&frame(2, Some((253, 302))), t0).is_empty(), "1º quadro ainda não dispara");
        assert_eq!(m.feed(&frame(3, Some((253, 302))), t0 + Duration::from_millis(250)), vec![Kind::Kill]);
    }

    #[test]
    fn ignores_frames_without_banner_and_respects_cooldown() {
        let mut m = Matcher::new(vec![template_from(&frame(1, Some((250, 300))), "kill")]);
        let t0 = Instant::now();
        for i in 0..8 {
            assert!(m.feed(&frame(10 + i, None), t0 + Duration::from_millis(250 * i as u64)).is_empty(), "sem aviso não dispara");
        }
        assert!(m.feed(&frame(20, Some((250, 300))), t0).is_empty());
        assert_eq!(m.feed(&frame(21, Some((250, 300))), t0).len(), 1);
        // aviso continua na tela: dentro dos 5 s não dispara de novo; depois dispara
        assert!(m.feed(&frame(22, Some((250, 300))), t0 + Duration::from_secs(2)).is_empty());
        assert_eq!(m.feed(&frame(23, Some((250, 300))), t0 + Duration::from_secs(6)).len(), 1);
    }

    #[test]
    fn a_different_banner_does_not_match() {
        let mut m = Matcher::new(vec![template_from(&frame(1, Some((250, 300))), "kill")]);
        let mut other = frame(5, None);
        for y in 0..22 { for x in 0..140 { other.px[(300 + y) * W + 250 + x] = if (x * 7 + y * 13) % 11 < 5 { 230 } else { 30 }; } }
        let t0 = Instant::now();
        assert!(m.feed(&other, t0).is_empty() && m.feed(&other, t0).is_empty());
    }

    /// Medição (rode com `cargo test --release -- --ignored --nocapture pubg_matcher_cost`).
    #[test]
    #[ignore]
    fn pubg_matcher_cost() {
        let mut ts: Vec<Template> = vec![];
        for i in 0..8 {
            let mut t = template_from(&frame(1, Some((250, 300))), "kill");
            t.id = format!("t{i}");
            ts.push(t);
        }
        let mut m = Matcher::new(ts);
        let frames: Vec<Gray> = (0..20).map(|i| frame(100 + i, None)).collect();
        let t0 = Instant::now();
        for (i, f) in frames.iter().enumerate() {
            m.feed(f, t0 + Duration::from_millis(250 * i as u64));
        }
        let per = t0.elapsed() / frames.len() as u32;
        crate::clog!("8 modelos 140x22: {per:?} por quadro; a 4 quadros/s = {:.2}% de um núcleo", per.as_secs_f64() * 4.0 * 100.0);
    }

    #[test]
    fn rejects_flat_or_invalid_regions() {
        let flat = Gray { w: W, h: H, px: vec![100; W * H] };
        assert!(make_template(&flat, 10, 10, 100, 20, "kill", 0.8).unwrap_err().contains("contraste"));
        let f = frame(1, Some((250, 300)));
        assert!(make_template(&f, 600, 340, 100, 20, "kill", 0.8).is_err(), "fora do quadro");
        assert!(make_template(&f, 250, 300, 140, 22, "xyz", 0.8).is_err());
        assert!(make_template(&f, 250, 300, 140, 22, "kill", 0.2).is_err());
        assert!(make_template(&f, 250, 300, 4, 4, "kill", 0.8).is_err());
    }

    #[test]
    fn bmp_roundtrip_and_freeze_and_storage() {
        let dir = std::env::temp_dir().join("clutch-replay-pubg-test");
        let _ = std::fs::remove_dir_all(&dir);
        let g = frame(7, Some((100, 100)));
        let back = read_bmp(&bmp_bytes(&g)).unwrap();
        assert_eq!((back.w, back.h), (W, H));
        assert_eq!(back.px, g.px);

        let mut t = Thumbs::new();
        for i in 0..30 { t.push(frame(i, None)); }
        assert_eq!(t.freeze(&dir).unwrap(), THUMB_COUNT, "guarda só os 24 mais novos");
        assert_eq!(shots_count(&dir), THUMB_COUNT);

        let tpl = template_from(&g, "win");
        save_template(&dir, &tpl).unwrap();
        let loaded = load_templates(&dir);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].kind, "win");
        assert!(delete_template(&dir, &tpl.id) && load_templates(&dir).is_empty());
        assert!(!delete_template(&dir, "../etc/passwd"), "id inseguro é recusado");
    }
}
