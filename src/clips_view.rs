//! Biblioteca na janela nativa: dias e partidas à esquerda; à direita o player, o resumo e a linha
//! do tempo da partida e a lista de clips.
use crate::{
    look::{self, Palette},
    player::{Action, Player},
    thumbs::Thumbs,
};
use clutch_core::Engine;
use eframe::egui;
use serde_json::Value;
use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq)]
struct Clip {
    /// Caminho relativo à pasta base, como a biblioteca do motor informa.
    file: String,
    name: String,
    kind: String,
    secs: f64,
    mb: f64,
    favorite: bool,
    /// Segundo da partida em que o clip começa (None = fora de partida).
    at: Option<f64>,
    /// (tipo, segundo do clip) de cada evento, para a linha do tempo do player.
    events: Vec<(String, f64)>,
}

#[derive(Clone)]
struct Group {
    /// Pasta da partida; nos clips soltos, jogo e dia.
    key: String,
    game: String,
    title: String,
    custom: Option<String>,
    detail: String,
    is_match: bool,
    ended: bool,
    duration: f64,
    counts: Vec<(String, u64)>,
    /// Texto em minúsculas onde a busca procura.
    search: String,
    clips: Vec<Clip>,
}

/// Evento da linha do tempo da partida: (tipo, segundo, virou clip).
type Mark = (String, f64, bool);

#[derive(Clone, Copy, PartialEq)]
enum Column {
    Kind,
    Name,
    Duration,
    Size,
}

/// Ação em lote esperando confirmação.
enum Bulk {
    Delete,
    /// Destino ("" = pasta do dia).
    Move(String),
}

enum Rename {
    Clip(String),
    Match(String),
}

fn kind_name(k: &str) -> String {
    if let Some(n) = k.strip_prefix("multikill") {
        return format!("Multikill x{n}");
    }
    match k {
        "kill" => "Kill",
        "assist" => "Assistência",
        "death" => "Morte",
        "objective" => "Objetivo",
        "knockout" => "Derrubou",
        "headshot" => "Headshot",
        "knocked" => "Foi derrubado",
        "firstblood" => "First blood",
        "ace" => "Ace",
        "victory" => "Vitória",
        "defeat" => "Derrota",
        "manual" => "Manual",
        "voz" => "Voz",
        "manual_longo" => "Manual longo",
        "marcador" => "Marcador",
        "match_start" => "Início",
        "match_end" => "Fim",
        other => other,
    }
    .to_string()
}

fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn clips_of(list: &Value) -> Vec<Clip> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            Some(Clip {
                file: c["file"].as_str()?.into(),
                name: c["name"].as_str()?.into(),
                kind: c["kind"].as_str().unwrap_or("clip").into(),
                secs: c["duration_secs"].as_f64().unwrap_or(0.0),
                mb: c["size_mb"].as_f64().unwrap_or(0.0),
                favorite: c["favorite"].as_bool().unwrap_or(false),
                at: c["match_start_secs"].as_f64(),
                events: c["events"].as_array().into_iter().flatten().filter_map(|e| Some((kind_name(e["kind"].as_str()?), e["at_secs"].as_f64()?))).collect(),
            })
        })
        .collect()
}

/// Transforma o JSON da biblioteca numa lista de grupos (partidas e clips soltos de cada dia).
fn groups(library: &Value) -> Vec<Group> {
    let mut out = Vec::new();
    for day in library["days"].as_array().into_iter().flatten() {
        let date = day["date"].as_str().unwrap_or_default();
        let game = day["game_label"].as_str().unwrap_or_default();
        let detail = format!("{date} · {game}");
        for m in day["matches"].as_array().into_iter().flatten() {
            let time = m["started_at"].as_str().and_then(|s| s.get(11..16)).unwrap_or("");
            let place = m["info"]["champion"].as_str().or_else(|| m["info"]["map"].as_str()).unwrap_or("");
            let custom = m["title"].as_str().map(String::from);
            let title = custom.clone().unwrap_or_else(|| format!("Partida {:02} · {time} {place}", m["number"].as_u64().unwrap_or(0)));
            let counts = m["events_by_kind"].as_object().map(|o| o.iter().filter_map(|(k, v)| Some((k.clone(), v.as_u64()?))).collect()).unwrap_or_default();
            out.push(Group {
                key: m["dir"].as_str().unwrap_or_default().into(),
                game: game.into(),
                search: format!("{title} {place} {detail}").to_lowercase(),
                title,
                custom,
                detail: detail.clone(),
                is_match: true,
                ended: !m["ended_at"].is_null(),
                duration: m["duration_secs"].as_f64().unwrap_or(0.0),
                counts,
                clips: clips_of(&m["clips"]),
            });
        }
        let loose = clips_of(&day["loose"]);
        if !loose.is_empty() {
            out.push(Group { key: format!("{game}/{date}"), game: game.into(), title: "Fora de partida".into(), custom: None, search: format!("fora de partida {detail}").to_lowercase(), detail, is_match: false, ended: true, duration: 0.0, counts: vec![], clips: loose });
        }
    }
    out
}

fn sort(clips: &mut [Clip], column: Column, ascending: bool) {
    clips.sort_by(|a, b| {
        let order = match column {
            Column::Kind => kind_name(&a.kind).cmp(&kind_name(&b.kind)),
            Column::Name => a.name.cmp(&b.name),
            Column::Duration => a.secs.total_cmp(&b.secs),
            Column::Size => a.mb.total_cmp(&b.mb),
        };
        if ascending { order } else { order.reverse() }
    });
}

/// A busca acha o clip pelo nome ou pelo tipo.
fn clip_matches(c: &Clip, query: &str) -> bool {
    query.is_empty() || c.name.to_lowercase().contains(query) || kind_name(&c.kind).to_lowercase().contains(query)
}

/// Os clips do grupo depois dos filtros. Se a busca bate com a partida, todos os clips dela entram.
fn visible_clips(g: &Group, kind: &str, favs: bool, query: &str) -> Vec<Clip> {
    let whole = query.is_empty() || g.search.contains(query);
    g.clips.iter().filter(|c| (kind.is_empty() || c.kind == kind) && (!favs || c.favorite) && (whole || clip_matches(c, query))).cloned().collect()
}

/// Barra com a duração da partida: um trecho por clip e um ponto por evento. Devolve o clip clicado.
fn timeline_bar(ui: &mut egui::Ui, p: Palette, width: f32, total: f64, marks: &[Mark], clips: &[Clip], current: &str) -> Option<String> {
    let (bar, response) = ui.allocate_exact_size(egui::vec2(width, 34.0), egui::Sense::click());
    let at = |secs: f64| bar.left() + (secs / total).clamp(0.0, 1.0) as f32 * bar.width();
    let line = egui::Rect::from_center_size(bar.center(), egui::vec2(bar.width(), 8.0));
    ui.painter().rect_filled(line, 4, p.surface2);
    let spans: Vec<(&Clip, egui::Rect)> = clips
        .iter()
        .filter_map(|c| {
            let start = c.at?;
            Some((c, egui::Rect::from_min_max(egui::pos2(at(start), bar.top() + 4.0), egui::pos2(at(start + c.secs).max(at(start) + 3.0), bar.bottom() - 4.0))))
        })
        .collect();
    for (c, rect) in &spans {
        let on = c.file == current;
        ui.painter().rect_filled(*rect, 3, p.accent.gamma_multiply(if on { 0.75 } else { 0.35 }));
    }
    for (kind, secs, clipped) in marks {
        let center = egui::pos2(at(*secs), bar.center().y);
        ui.painter().circle_filled(center, if *clipped { 5.0 } else { 3.0 }, if *clipped { p.accent } else { p.muted });
        let _ = kind;
    }
    let mut clicked = None;
    if let Some(pos) = response.hover_pos() {
        let near = marks.iter().min_by(|a, b| (at(a.1) - pos.x).abs().total_cmp(&(at(b.1) - pos.x).abs())).filter(|m| (at(m.1) - pos.x).abs() < 8.0);
        let text = match (near, spans.iter().find(|(_, r)| r.contains(pos))) {
            (Some(m), _) => Some(format!("{} · {}", kind_name(&m.0), clock(m.1))),
            (None, Some((c, _))) => Some(format!("{} · {}", c.name, clock(c.at.unwrap_or(0.0)))),
            _ => None,
        };
        if let Some(text) = text {
            response.clone().on_hover_text_at_pointer(text);
        }
        if response.clicked() {
            clicked = spans.iter().find(|(_, r)| r.contains(pos)).map(|(c, _)| c.file.clone());
        }
    }
    clicked
}

/// Abaixo desta altura de janela o vídeo não cabe junto com a lista de clips.
const SHORT_WINDOW: f32 = 620.0;

/// Altura que sobra para o vídeo e a lista de clips. Na janela estreita a lista de partidas
/// fica em cima e come uns 260 pontos.
fn video_room(ctx: &egui::Context) -> f32 {
    let window = ctx.content_rect();
    window.height() - if window.width() < 820.0 { 260.0 } else { 0.0 }
}

/// Largura do vídeo na Biblioteca: no máximo 35% da altura da janela, para a lista de clips aparecer.
/// `None` = janela baixa demais, sem vídeo na página.
fn video_width(available: f32, window_height: f32) -> Option<f32> {
    (window_height >= SHORT_WINDOW).then(|| available.min(900.0).min(window_height * 0.35 * 16.0 / 9.0))
}

pub struct ClipsView {
    groups: Vec<Group>,
    loaded: Instant,
    selected: String,
    game: String,
    kind: String,
    query: String,
    /// Dia escolhido no filtro (AAAA-MM-DD); vazio = todos.
    day: String,
    /// Dias (o texto do cabeçalho) recolhidos na lista de partidas.
    folded: std::collections::HashSet<String>,
    favs: bool,
    column: Column,
    ascending: bool,
    deleting: Option<Clip>,
    /// Partida (chave) esperando a escolha de como excluir.
    removing: Option<Vec<String>>,
    /// Partidas (chaves) marcadas na lista para excluir em lote.
    picked_matches: std::collections::HashSet<String>,
    renaming: Option<(Rename, String)>,
    /// Clip que está sendo movido e o destino escolhido ("" = pasta do dia).
    moving: Option<(Clip, String)>,
    /// Eventos de cada partida, lidos do `timeline.jsonl` uma vez.
    marks: HashMap<String, Vec<Mark>>,
    /// Clip mostrado no quadro de cima.
    current: String,
    message: String,
    /// Vídeo tocando (e o arquivo dele).
    player: Option<(String, Player)>,
    volume: f32,
    /// Clips marcados para uma ação em lote.
    picked: std::collections::HashSet<String>,
    bulk: Option<Bulk>,
    /// Player em tela cheia (a barra lateral some).
    zoom: bool,
    /// Treino de gatilho aberto sobre um quadro do clip.
    train: Option<crate::train::Train>,
}

impl ClipsView {
    pub fn new(engine: &Engine) -> Self {
        Self {
            groups: groups(&engine.library()),
            loaded: Instant::now(),
            selected: String::new(),
            game: String::new(),
            kind: String::new(),
            query: String::new(),
            day: String::new(),
            folded: Default::default(),
            favs: false,
            column: Column::Name,
            ascending: true,
            deleting: None,
            removing: None,
            picked_matches: Default::default(),
            renaming: None,
            moving: None,
            marks: HashMap::new(),
            current: String::new(),
            message: String::new(),
            player: None,
            volume: 0.8,
            picked: Default::default(),
            bulk: None,
            zoom: false,
            train: None,
        }
    }

    /// Para o vídeo (saiu da tela, ou o arquivo vai ser apagado, movido ou renomeado).
    pub fn stop(&mut self) {
        self.zoom = false;
        if let Some((_, player)) = self.player.take() {
            self.volume = player.volume();
        }
    }

    /// O player ocupa a janela toda (a barra lateral some e a janela vai a tela cheia).
    pub fn zoomed(&self) -> bool {
        self.zoom && self.player.is_some()
    }

    /// Atende o que o player pediu.
    fn act(&mut self, engine: &Engine, action: Action, file: &str) {
        match action {
            Action::None => {}
            Action::Fullscreen(on) => self.zoom = on,
            Action::Trim(start, end) => {
                let result = engine.trim_clip(file, start, end).map(|new| format!("Corte salvo: {}", new.rsplit('/').next().unwrap_or(&new)));
                self.done(engine, result);
            }
            Action::Train => {
                if let Some((_, player)) = &self.player {
                    player.pause();
                    self.train = player.gray_frame().map(|frame| crate::train::Train::new(file, player.position(), frame));
                }
            }
        }
    }

    fn play(&mut self, ctx: &egui::Context, engine: &Engine, file: &str) {
        self.stop();
        self.current = file.into();
        match Player::open(ctx, &Self::full_path(engine, file), self.volume) {
            Ok(player) => {
                self.player = Some((file.into(), player));
                // Sem espaço para o vídeo na página, ele toca ocupando a janela toda.
                self.zoom = video_room(ctx) < SHORT_WINDOW;
                self.message.clear();
            }
            Err(e) => self.message = e,
        }
    }

    /// Abre um clip (pelo caminho no disco) no player do app, tirando os filtros que o esconderiam.
    pub fn watch(&mut self, ctx: &egui::Context, engine: &Engine, path: &std::path::Path) {
        self.reload(engine);
        let found = self.groups.iter().find_map(|g| g.clips.iter().find(|c| Self::full_path(engine, &c.file) == path).map(|c| (g.key.clone(), c.file.clone())));
        let Some((key, file)) = found else {
            self.message = "Não achei esse clip na biblioteca.".into();
            return;
        };
        (self.game, self.kind, self.query, self.day, self.favs) = Default::default();
        self.selected = key;
        self.play(ctx, engine, &file);
    }

    fn reload(&mut self, engine: &Engine) {
        self.groups = groups(&engine.library());
        self.marks.clear();
        self.loaded = Instant::now();
    }

    fn open(&mut self, path: PathBuf) {
        // O Explorador abre no programa padrão; o caminho vai como um argumento só.
        if let Err(e) = std::process::Command::new("explorer").arg(path).spawn() {
            self.message = format!("Não consegui abrir: {e}");
        }
    }

    fn full_path(engine: &Engine, file: &str) -> PathBuf {
        file.split('/').fold(engine.config().output_dir, |p, part| p.join(part))
    }

    /// Resultado de uma ação no disco: mostra a mensagem e relê a lista.
    fn done(&mut self, engine: &Engine, result: Result<String, String>) {
        self.message = result.unwrap_or_else(|e| e);
        self.reload(engine);
    }

    pub fn show(&mut self, ui: &mut egui::Ui, engine: &Engine, p: Palette, thumbs: &mut Thumbs) {
        if self.loaded.elapsed() > Duration::from_secs(15) {
            self.reload(engine);
        }
        if self.zoom {
            self.show_zoomed(ui, engine, p);
            return;
        }
        if self.train.is_some() {
            self.show_training(ui, engine, p);
            return;
        }
        let mut games: Vec<String> = self.groups.iter().map(|g| g.game.clone()).collect();
        games.sort();
        games.dedup();
        let mut kinds: Vec<String> = self.groups.iter().flat_map(|g| g.clips.iter().map(|c| c.kind.clone())).collect();
        kinds.sort();
        kinds.dedup();
        let mut days: Vec<String> = self.groups.iter().filter_map(|g| g.detail.split(" · ").next().map(String::from)).collect();
        days.sort_by(|a, b| b.cmp(a));
        days.dedup();
        let (game, kind, favs, day_filter) = (self.game.clone(), self.kind.clone(), self.favs, self.day.clone());
        let query = self.query.trim().to_lowercase();
        let visible: Vec<usize> = (0..self.groups.len())
            .filter(|&i| {
                let g = &self.groups[i];
                let empty_match = g.clips.is_empty() && g.is_match && kind.is_empty() && !favs && (query.is_empty() || g.search.contains(&query));
                (game.is_empty() || g.game == game) && (day_filter.is_empty() || g.detail.starts_with(&day_filter)) && (empty_match || !visible_clips(g, &kind, favs, &query).is_empty())
            })
            .collect();
        let current = visible.iter().copied().find(|&i| self.groups[i].key == self.selected).or_else(|| visible.first().copied());
        ui.add_space(8.0);
        // Janela estreita: a lista de partidas fica em cima e o player embaixo.
        let narrow = look::narrow(ui);
        let layout = |ui: &mut egui::Ui| {
            look::card(ui, p, 16, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(if narrow { ui.available_width() } else { 228.0 });
                    ui.label(look::strong("Partidas e clips"));
                    // Janela estreita: os filtros se acomodam em linhas, para sobrar altura para os clips.
                    let mut filters = |ui: &mut egui::Ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Buscar por nome, jogo, campeão, mapa ou data").desired_width(200.0).margin(8));
                        for (id, value, options, label) in [("jogo", &mut self.game, &games, "Todos os jogos"), ("evento", &mut self.kind, &kinds, "Todos os eventos")] {
                            let shown = |v: &str| if v.is_empty() { label.to_string() } else if id == "evento" { kind_name(v) } else { v.to_string() };
                            egui::ComboBox::from_id_salt(id).width(200.0).selected_text(shown(value)).show_ui(ui, |ui| {
                                ui.selectable_value(value, String::new(), label);
                                for o in options {
                                    ui.selectable_value(value, o.clone(), shown(o));
                                }
                            });
                        }
                        egui::ComboBox::from_id_salt("dia").width(200.0).selected_text(if self.day.is_empty() { "Todos os dias" } else { &self.day }).show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.day, String::new(), "Todos os dias");
                            for d in &days {
                                ui.selectable_value(&mut self.day, d.clone(), d);
                            }
                        });
                        ui.checkbox(&mut self.favs, "Só favoritos");
                        let matches = visible.iter().filter(|&&i| self.groups[i].is_match).count();
                        let total: usize = visible.iter().map(|&i| visible_clips(&self.groups[i], &kind, favs, &query).len()).sum();
                        ui.label(format!("{matches} partidas · {total} clips"));
                        if ui.button("Atualizar lista").clicked() {
                            self.reload(engine);
                        }
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Marcar partidas").on_hover_text("Marca todas as partidas da lista (dos filtros e dias abertos)").clicked() {
                                self.picked_matches.extend(visible.iter().map(|&i| &self.groups[i]).filter(|g| g.is_match && !self.folded.contains(&g.detail)).map(|g| g.key.clone()));
                            }
                            if !self.picked_matches.is_empty() {
                                if ui.button("Limpar").clicked() {
                                    self.picked_matches.clear();
                                }
                                if ui.add(look::danger(p, &format!("Excluir {}", self.picked_matches.len()))).on_hover_text("Exclui as partidas marcadas").clicked() {
                                    self.removing = Some(self.groups.iter().filter(|g| self.picked_matches.contains(&g.key)).map(|g| g.key.clone()).collect());
                                }
                            }
                        });
                    };
                    if narrow {
                        ui.horizontal_wrapped(filters);
                    } else {
                        filters(ui);
                    }
                    egui::ScrollArea::vertical().id_salt("partidas").max_height(if narrow { (ui.ctx().content_rect().height() * 0.18).clamp(60.0, 170.0) } else { f32::INFINITY }).auto_shrink([false, true]).show(ui, |ui| {
                        let mut day = "";
                        for &i in &visible {
                            let Some(g) = self.groups.get(i) else { break };
                            if g.detail != day {
                                day = &g.detail;
                                let open = !self.folded.contains(&g.detail);
                                let header = ui.add(egui::Label::new(look::strong(format!("{} {day}", if open { "▼" } else { "►" }))).sense(egui::Sense::click())).on_hover_text("Recolher ou mostrar as partidas deste dia").on_hover_cursor(egui::CursorIcon::PointingHand);
                                if header.clicked() && !self.folded.remove(&g.detail) {
                                    self.folded.insert(g.detail.clone());
                                }
                            }
                            if self.folded.contains(&g.detail) {
                                continue;
                            }
                            let on = current == Some(i);
                            let text = format!("{}\n{} clips", g.title, g.clips.len());
                            let button = egui::Button::new(text).fill(p.surface2).stroke(egui::Stroke::new(if on { 2.0 } else { 1.0 }, if on { p.accent } else { p.line }));
                            ui.horizontal(|ui| {
                                if g.is_match {
                                    let mut marked = self.picked_matches.contains(&g.key);
                                    if ui.checkbox(&mut marked, "").on_hover_text("Marcar para excluir em lote").changed() && !self.picked_matches.remove(&g.key) {
                                        self.picked_matches.insert(g.key.clone());
                                    }
                                }
                                if ui.add_sized([ui.available_width(), 50.0], button).clicked() {
                                    self.selected = g.key.clone();
                                }
                            });
                        }
                    });
                });
            });
            look::card(ui, p, 16, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width().min(1100.0));
                    // Trocar de partida faz o painel surgir de novo.
                    look::fade_in(ui, "partida", current.and_then(|i| self.groups.get(i)).map(|g| g.key.clone()));
                    match current.filter(|&i| i < self.groups.len()) {
                        Some(i) => self.clips(ui, engine, i, p, thumbs),
                        None => {
                            ui.label(look::strong("Nada para mostrar com esses filtros."));
                        }
                    }
                });
            });
        };
        if narrow {
            ui.vertical(layout);
        } else {
            ui.horizontal_top(layout);
        }
        let ctx = ui.ctx().clone();
        self.confirm(&ctx, engine);
        self.confirm_match(&ctx, engine);
        self.rename_dialog(&ctx, engine);
        self.move_dialog(&ctx, engine);
        self.bulk_dialog(&ctx, engine);
    }

    /// Apagar ou mover os clips marcados, depois de confirmar.
    fn bulk_dialog(&mut self, ctx: &egui::Context, engine: &Engine) {
        let Some(action) = self.bulk.take() else { return };
        let count = self.picked.len();
        // Destinos: a pasta do dia e as outras partidas do dia da partida aberta.
        let origin = self.groups.iter().find(|g| g.key == self.selected).or_else(|| self.groups.first()).cloned();
        let targets: Vec<(String, String)> = origin.iter().flat_map(|o| self.groups.iter().filter(move |g| g.detail == o.detail && g.key != o.key && g.is_match)).map(|g| (g.key.clone(), g.title.clone())).collect();
        let mut action = action;
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("lote")).show(ctx, |ui| {
            ui.set_width(400.0);
            match &mut action {
                Bulk::Delete => {
                    ui.heading(format!("Apagar {count} clip(s)?"));
                    ui.label("Os arquivos são removidos do disco e não dá para desfazer. Favoritos marcados também serão apagados.");
                }
                Bulk::Move(dest) => {
                    ui.heading(format!("Mover {count} clip(s)"));
                    let shown = if dest.is_empty() { "Pasta do dia (fora de partida)".to_string() } else { targets.iter().find(|t| &t.0 == dest).map(|t| t.1.clone()).unwrap_or_default() };
                    egui::ComboBox::from_id_salt("destino-lote").width(360.0).selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(dest, String::new(), "Pasta do dia (fora de partida)");
                        for (key, title) in &targets {
                            ui.selectable_value(dest, key.clone(), title);
                        }
                    });
                }
            }
            ui.horizontal(|ui| {
                if ui.button("Cancelar").clicked() {
                    answer = Some(false);
                }
                if ui.button("Confirmar").clicked() {
                    answer = Some(true);
                }
            });
        });
        if modal.should_close() {
            answer = answer.or(Some(false));
        }
        match answer {
            None => self.bulk = Some(action),
            Some(false) => {}
            Some(true) => {
                // O player segura o arquivo aberto.
                self.stop();
                let files: Vec<String> = self.picked.drain().collect();
                let failed = files
                    .iter()
                    .filter(|f| match &action {
                        Bulk::Delete => engine.delete_clip(f).is_err(),
                        Bulk::Move(dest) => engine.move_clip(f, dest).is_err(),
                    })
                    .count();
                let verb = if matches!(action, Bulk::Delete) { "apagados" } else { "movidos" };
                self.done(engine, Ok(format!("{} clip(s) {verb}{}.", files.len() - failed, if failed > 0 { format!("; {failed} falharam (abertos em outro programa ou partida aberta?)") } else { String::new() })));
            }
        }
    }

    /// Só o player, do tamanho da janela.
    fn show_zoomed(&mut self, ui: &mut egui::Ui, engine: &Engine, p: Palette) {
        let Some((file, _)) = &self.player else {
            self.zoom = false;
            return;
        };
        let file = file.clone();
        let events = self.groups.iter().flat_map(|g| g.clips.iter()).find(|c| c.file == file).map(|c| c.events.clone()).unwrap_or_default();
        let room = ui.available_size();
        let width = room.x.min((room.y - 130.0).max(200.0) * 16.0 / 9.0);
        let action = match &mut self.player {
            Some((_, player)) => player.show(ui, p, width, &events, true),
            None => Action::None,
        };
        self.act(engine, action, &file);
    }

    /// Treino de gatilho: o quadro parado do clip, onde você marca o aviso.
    fn show_training(&mut self, ui: &mut egui::Ui, engine: &Engine, p: Palette) {
        let Some(mut train) = self.train.take() else { return };
        let ctx = ui.ctx().clone();
        let done = train.show(ui, &ctx, engine, p, &Self::full_path(engine, &train.file().to_string()));
        if !done {
            self.train = Some(train);
        }
    }

    fn clips(&mut self, ui: &mut egui::Ui, engine: &Engine, group: usize, p: Palette, thumbs: &mut Thumbs) {
        let g = self.groups[group].clone();
        let query = self.query.trim().to_lowercase();
        ui.horizontal_wrapped(|ui| {
            ui.label(look::strong(format!("{} · {}", g.title, g.detail)));
            if g.is_match {
                if ui.button("Renomear").clicked() {
                    self.renaming = Some((Rename::Match(g.key.clone()), g.custom.clone().unwrap_or_default()));
                }
                if ui.add_enabled(g.clips.len() >= 2, egui::Button::new("Juntar clips")).on_hover_text("Cria um vídeo só com os clips da partida, em ordem. Os originais ficam.").clicked() {
                    self.stop();
                    let result = engine.join_match(&g.key).map(|new| format!("Vídeo criado: {}", new.rsplit('/').next().unwrap_or(&new)));
                    self.done(engine, result);
                }
                if ui.add_enabled(g.ended, egui::Button::new("Excluir partida")).on_disabled_hover_text("A partida ainda está aberta: encerre antes.").clicked() {
                    self.removing = Some(vec![g.key.clone()]);
                }
            }
        });
        if g.is_match {
            self.summary(ui, engine, &g, p);
        }
        let mut clips = visible_clips(&g, &self.kind, self.favs, &query);
        sort(&mut clips, self.column, self.ascending);
        let Some(shown) = clips.iter().find(|c| c.file == self.current).or_else(|| clips.first()).cloned() else {
            ui.label("Nenhum clip nesta partida.");
            return;
        };
        let video = video_width(ui.available_width(), video_room(ui.ctx()));
        let path = Self::full_path(engine, &shown.file);
        // A janela encolheu com o vídeo na página: para, em vez de tocar sem aparecer.
        if self.player.as_ref().is_some_and(|(file, _)| *file != shown.file || (video.is_none() && !self.zoom)) {
            self.stop();
        }
        if let (Some((_, player)), Some(width)) = (&mut self.player, video) {
            let action = player.show(ui, p, width, &shown.events, false);
            self.act(engine, action, &shown.file);
        } else if let Some(width) = video {
            let size = egui::vec2(width, width * 9.0 / 16.0);
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
            ui.painter().rect_filled(rect, 8, p.surface2);
            if let Some(t) = thumbs.get(ui.ctx(), &path) {
                look::thumb(ui.painter(), rect, t);
            }
            ui.painter().circle_filled(rect.center(), 30.0, egui::Color32::from_black_alpha(160));
            ui.painter().add(egui::Shape::convex_polygon(vec![rect.center() + egui::vec2(-9.0, -13.0), rect.center() + egui::vec2(15.0, 0.0), rect.center() + egui::vec2(-9.0, 13.0)], egui::Color32::WHITE, egui::Stroke::NONE));
            if response.on_hover_text("Assistir").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.play(ui.ctx(), engine, &shown.file);
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{} · {:.0} s", shown.name, shown.secs));
            if self.player.is_none() && ui.add(look::primary(p, "Assistir")).clicked() {
                self.play(ui.ctx(), engine, &shown.file);
            }
            if ui.button("Abrir no player do Windows").clicked() {
                self.stop();
                self.open(path.clone());
            }
            if let Some(dir) = path.parent() {
                if ui.button("Abrir a pasta").clicked() {
                    self.open(dir.to_path_buf());
                }
            }
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        ui.label(look::strong("Clips"));
        // Pouca largura: some a duração e o tamanho.
        let wide = ui.available_width() >= 800.0;
        let files: Vec<String> = clips.iter().map(|c| c.file.clone()).collect();
        self.picked.retain(|f| files.contains(f));
        ui.horizontal_wrapped(|ui| {
            if ui.button("Marcar todos").clicked() {
                self.picked = files.iter().cloned().collect();
            }
            if !self.picked.is_empty() {
                ui.label(format!("{} marcado(s)", self.picked.len()));
                if ui.button("Desmarcar").clicked() {
                    self.picked.clear();
                }
                if ui.button("Favoritar").clicked() {
                    self.stop();
                    let failed = self.picked.iter().filter(|f| engine.set_favorite(f, true).is_err()).count();
                    self.picked.clear();
                    self.done(engine, Ok(if failed == 0 { "Favoritados.".into() } else { format!("{failed} não puderam ser favoritados.") }));
                }
                if ui.button("Mover").clicked() {
                    self.bulk = Some(Bulk::Move(String::new()));
                }
                if ui.add(look::danger(p, "Apagar marcados")).clicked() {
                    self.bulk = Some(Bulk::Delete);
                }
            }
        });
        // Cabeçalho desenhado nas mesmas posições das colunas das linhas.
        let (header, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::hover());
        let mut hx = header.left() + 62.0;
        let titles = [(Column::Kind, "Tipo", 108.0), (Column::Name, "Hora", 238.0), (Column::Duration, "Duração", 88.0), (Column::Size, "Tamanho", 98.0)];
        for (column, name, w) in titles.into_iter().take(if wide { 4 } else { 2 }) {
            let cell = egui::Rect::from_min_size(egui::pos2(hx, header.top()), egui::vec2(w, 26.0));
            let click = ui.interact(cell, ui.scope_id().with(("ordem", name)), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let arrow = if self.column != column { "" } else if self.ascending { " ▲" } else { " ▼" };
            ui.painter().text(cell.left_center(), egui::Align2::LEFT_CENTER, format!("{name}{arrow}"), look::bold(14.0), p.muted);
            if click.clicked() {
                self.ascending = self.column != column || !self.ascending;
                self.column = column;
            }
            hx += w;
        }
        egui::ScrollArea::vertical().id_salt("clips").auto_shrink([false, false]).show(ui, |ui| {
            for c in clips {
                let (row, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 44.0), egui::Sense::click());
                let on = c.file == shown.file;
                let glow = ui.ctx().animate_bool(response.id, on || response.hovered());
                if glow > 0.0 {
                    // Mais leve que o fundo dos botões, senão "Assistir" e "Mais" somem na linha escolhida.
                    ui.painter().rect_filled(row, 0, p.surface.lerp_to_gamma(p.surface2, 0.5 * glow));
                }
                if on {
                    ui.painter().rect_filled(egui::Rect::from_min_size(row.min, egui::vec2(3.0, row.height())), 0, p.accent);
                }
                ui.painter().hline(row.x_range(), row.bottom(), egui::Stroke::new(1.0, p.line));
                // A estrela é desenhada (as fontes dos temas nem sempre têm o caractere).
                let boxed = egui::Rect::from_center_size(egui::pos2(row.left() + 18.0, row.center().y), egui::vec2(16.0, 16.0));
                let box_click = ui.interact(boxed.expand(5.0), ui.scope_id().with(("marcar", &c.file)), egui::Sense::click()).on_hover_text("Marcar para ação em lote");
                ui.painter().rect_stroke(boxed, 3, egui::Stroke::new(1.5, p.muted), egui::StrokeKind::Inside);
                let marked = self.picked.contains(&c.file);
                if marked {
                    ui.painter().rect_filled(boxed.shrink(3.0), 2, p.accent);
                }
                if box_click.clicked() && !self.picked.remove(&c.file) {
                    self.picked.insert(c.file.clone());
                }
                let star = egui::Rect::from_center_size(egui::pos2(row.left() + 44.0, row.center().y), egui::vec2(22.0, 22.0));
                let star_click = ui.interact(star, ui.scope_id().with(("estrela", &c.file)), egui::Sense::click()).on_hover_text(if c.favorite { "Tirar dos favoritos" } else { "Favoritar" });
                look::star(ui.painter(), star.center(), 8.0, if c.favorite { p.accent } else { p.muted }, c.favorite);
                if star_click.clicked() {
                    let result = engine.set_favorite(&c.file, !c.favorite).map(|()| String::new());
                    self.done(engine, result);
                }
                let mut x = row.left() + 62.0;
                let cells = [(kind_name(&c.kind), 108.0), (c.name.clone(), 238.0), (format!("{:.0} s", c.secs), 88.0), (format!("{:.1} MB", c.mb), 98.0)];
                for (text, w) in cells.into_iter().take(if wide { 4 } else { 2 }) {
                    ui.painter().text(egui::pos2(x, row.center().y), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(14.0), p.text);
                    x += w;
                }
                // Os botões ficam sempre na ponta direita da linha.
                let buttons = egui::Rect::from_min_max(egui::pos2((row.right() - 150.0).max(x), row.top() + 6.0), egui::pos2(row.right() - 6.0, row.bottom() - 6.0));
                let mut play = false;
                ui.scope_builder(egui::UiBuilder::new().max_rect(buttons), |ui| {
                    ui.horizontal(|ui| {
                        play = ui.button("Assistir").clicked();
                        ui.menu_button("Mais", |ui| {
                            if ui.button("Renomear").clicked() {
                                self.renaming = Some((Rename::Clip(c.file.clone()), c.name.trim_end_matches(".mp4").to_string()));
                                ui.close();
                            }
                            if ui.button("Mover para outra partida").clicked() {
                                self.moving = Some((c.clone(), String::new()));
                                ui.close();
                            }
                            if ui.button("Copiar para colar no Discord").clicked() {
                                self.message = crate::share::copy_file(&Self::full_path(engine, &c.file)).map_or_else(|e| e, |()| "Copiado: cole na conversa com Ctrl+V.".into());
                                ui.close();
                            }
                            if ui.button("Apagar").clicked() {
                                self.deleting = Some(c.clone());
                                ui.close();
                            }
                        });
                    });
                });
                if response.clicked() {
                    // Um clique escolhe; dois abrem.
                    self.current = c.file.clone();
                }
                if play || response.double_clicked() {
                    self.play(ui.ctx(), engine, &c.file);
                }
            }
        });
    }

    /// Duração, contagem de eventos e linha do tempo da partida.
    fn summary(&mut self, ui: &mut egui::Ui, engine: &Engine, g: &Group, p: Palette) {
        let marks = self.marks.entry(g.key.clone()).or_insert_with(|| {
            let t = engine.match_timeline(&g.key).unwrap_or_default();
            t["events"].as_array().into_iter().flatten().filter_map(|e| Some((e["kind"].as_str()?.to_string(), e["match_t_secs"].as_f64()?, e["clipped"].as_bool().unwrap_or(false)))).collect()
        });
        let end = marks.iter().map(|m| m.1).chain(g.clips.iter().filter_map(|c| c.at.map(|a| a + c.secs))).fold(g.duration, f64::max).max(1.0);
        let counts: Vec<String> = g.counts.iter().filter(|(k, _)| !matches!(k.as_str(), "match_start" | "match_end")).map(|(k, n)| format!("{n} {}", kind_name(k).to_lowercase())).collect();
        ui.label(egui::RichText::new(format!("Duração {} · {} clips{}", clock(end), g.clips.len(), if counts.is_empty() { String::new() } else { format!(" · {}", counts.join(" · ")) })).small().color(p.muted));
        let width = ui.available_width().min(900.0);
        let marks = marks.clone();
        if let Some(file) = timeline_bar(ui, p, width, end, &marks, &g.clips, &self.current) {
            self.current = file;
        }
    }

    fn confirm_match(&mut self, ctx: &egui::Context, engine: &Engine) {
        let Some(keys) = self.removing.clone() else { return };
        let count: usize = self.groups.iter().filter(|g| keys.contains(&g.key)).map(|g| g.clips.len()).sum();
        let many = keys.len() > 1;
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("excluir-partida")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(if many { format!("Excluir {} partidas?", keys.len()) } else { "Excluir esta partida?".into() });
            ui.label("Manter os clips: eles vão para a pasta do dia, como clips fora de partida.");
            ui.label(format!("Excluir tudo: apaga também os {count} clip(s) {}. Não dá para desfazer.", if many { "dessas partidas" } else { "da partida" }));
            ui.horizontal(|ui| {
                if ui.button("Cancelar").clicked() {
                    answer = Some(None);
                }
                if ui.button("Excluir e manter os clips").clicked() {
                    answer = Some(Some(false));
                }
                if ui.add(look::danger(look::palette(&engine.config().theme), "Excluir com os clips")).clicked() {
                    answer = Some(Some(true));
                }
            });
        });
        if modal.should_close() {
            answer = answer.or(Some(None));
        }
        let Some(choice) = answer else { return };
        self.removing = None;
        let Some(everything) = choice else { return };
        // O player segura o arquivo aberto, e mover ou apagar falharia.
        self.stop();
        let mut moved = 0;
        let mut result = Ok(());
        for key in &keys {
            match if everything { engine.delete_match_all(key) } else { engine.delete_match(key) } {
                Ok(n) => moved += n,
                Err(e) => {
                    result = Err(e);
                    break;
                }
            }
        }
        self.picked_matches.clear();
        let verb = if everything { "apagados" } else { "movidos para a pasta do dia" };
        self.done(engine, result.map(|()| format!("{} partida(s) excluída(s); {moved} clip(s) {verb}.", keys.len())));
    }

    fn rename_dialog(&mut self, ctx: &egui::Context, engine: &Engine) {
        let Some((target, mut text)) = self.renaming.take() else { return };
        let mut answer = None;
        let (title, hint) = match target {
            Rename::Clip(_) => ("Renomear o clip", "Nome do arquivo, sem .mp4"),
            Rename::Match(_) => ("Nome da partida", "Vazio volta ao nome padrão"),
        };
        let modal = egui::Modal::new(egui::Id::unique("renomear")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(title);
            let field = ui.add(egui::TextEdit::singleline(&mut text).hint_text(hint).desired_width(f32::INFINITY).margin(8));
            field.request_focus();
            ui.horizontal(|ui| {
                if ui.button("Cancelar").clicked() {
                    answer = Some(false);
                }
                if ui.add(look::primary(look::palette(&engine.config().theme), "Salvar")).clicked() || (field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    answer = Some(true);
                }
            });
        });
        if modal.should_close() {
            answer = answer.or(Some(false));
        }
        match answer {
            None => self.renaming = Some((target, text)),
            Some(false) => {}
            Some(true) => {
                self.stop();
                let result = match &target {
                    Rename::Clip(file) => engine.rename_clip(file, &text).map(|new| {
                        if self.current == *file {
                            self.current = new;
                        }
                        "Clip renomeado.".to_string()
                    }),
                    Rename::Match(dir) => engine.rename_match(dir, &text).map(|()| "Partida renomeada.".to_string()),
                };
                self.done(engine, result);
            }
        }
    }

    fn move_dialog(&mut self, ctx: &egui::Context, engine: &Engine) {
        let Some((clip, mut dest)) = self.moving.take() else { return };
        // Destinos: a pasta do dia e as outras partidas do mesmo dia e jogo.
        let origin = self.groups.iter().find(|g| g.clips.iter().any(|c| c.file == clip.file)).cloned();
        let targets: Vec<(String, String)> = origin.iter().flat_map(|o| self.groups.iter().filter(move |g| g.detail == o.detail && g.key != o.key && g.is_match)).map(|g| (g.key.clone(), g.title.clone())).collect();
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("mover")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Mover o clip");
            ui.label(&clip.name);
            let shown = if dest.is_empty() { "Pasta do dia (fora de partida)".to_string() } else { targets.iter().find(|t| t.0 == dest).map(|t| t.1.clone()).unwrap_or_default() };
            egui::ComboBox::from_id_salt("destino").width(340.0).selected_text(shown).show_ui(ui, |ui| {
                if origin.as_ref().is_some_and(|o| o.is_match) {
                    ui.selectable_value(&mut dest, String::new(), "Pasta do dia (fora de partida)");
                }
                for (key, title) in &targets {
                    ui.selectable_value(&mut dest, key.clone(), title);
                }
            });
            ui.horizontal(|ui| {
                if ui.button("Cancelar").clicked() {
                    answer = Some(false);
                }
                if ui.button("Mover").clicked() {
                    answer = Some(true);
                }
            });
        });
        if modal.should_close() {
            answer = answer.or(Some(false));
        }
        match answer {
            None => self.moving = Some((clip, dest)),
            Some(false) => {}
            Some(true) => {
                self.stop();
                let result = engine.move_clip(&clip.file, &dest).map(|_| "Clip movido.".to_string());
                self.done(engine, result);
            }
        }
    }

    fn confirm(&mut self, ctx: &egui::Context, engine: &Engine) {
        let Some(clip) = self.deleting.clone() else { return };
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("apagar-clip")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Apagar este clip?");
            ui.label(&clip.name);
            ui.label("O arquivo é removido do disco e não dá para desfazer.");
            ui.horizontal(|ui| {
                if ui.button("Cancelar").clicked() {
                    answer = Some(false);
                }
                if ui.button("Apagar").clicked() {
                    answer = Some(true);
                }
            });
        });
        if modal.should_close() {
            answer = answer.or(Some(false));
        }
        let Some(yes) = answer else { return };
        self.deleting = None;
        if yes {
            // O player segura o arquivo aberto.
            self.stop();
            let result = engine.delete_clip(&clip.file).map(|()| "Clip apagado.".to_string());
            self.done(engine, result);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn video_encolhe_com_a_janela_e_some_quando_baixa() {
        assert_eq!(super::video_width(1200.0, 1600.0), Some(900.0), "teto de 900 em janela alta");
        assert!(super::video_width(1200.0, 800.0).unwrap() * 9.0 / 16.0 <= 281.0);
        assert_eq!(super::video_width(300.0, 800.0), Some(300.0), "nunca passa da largura");
        assert_eq!(super::video_width(1200.0, 500.0), None);
    }

    use super::*;
    use serde_json::json;

    #[test]
    fn reads_matches_and_loose_clips_and_sorts_them() {
        let clip = |name: &str, mb: f64| json!({"file": format!("CS2/{name}"), "name": name, "kind": "kill", "duration_secs": 30, "size_mb": mb});
        let lib = json!({"days": [{"date": "2026-12-05", "game_label": "CS2",
            "matches": [{"dir": "CS2/p1", "number": 1, "started_at": "2026-12-05T18:31:29-03:00", "ended_at": "x", "title": "ranked", "events_by_kind": {"kill": 3}, "info": {"map": "mirage"}, "clips": [clip("b.mp4", 5.0), clip("a.mp4", 9.0)]}],
            "loose": [clip("c.mp4", 1.0)]}]});
        let g = groups(&lib);
        assert_eq!((g.len(), g[0].title.as_str(), g[1].title.as_str()), (2, "ranked", "Fora de partida"));
        assert_eq!(g[0].counts, vec![("kill".to_string(), 3)]);
        let mut clips = g[0].clips.clone();
        sort(&mut clips, Column::Name, true);
        assert_eq!(clips[0].name, "a.mp4");
        sort(&mut clips, Column::Size, false);
        assert_eq!(clips[0].mb, 9.0);
        assert_eq!(kind_name("multikill5"), "Multikill x5");
        // busca: pelo mapa (a partida inteira) ou pelo nome do clip
        assert_eq!(visible_clips(&g[0], "", false, "mirage").len(), 2);
        assert_eq!(visible_clips(&g[0], "", false, "a.mp4").len(), 1);
        assert_eq!(visible_clips(&g[0], "", true, "").len(), 0, "ninguém é favorito");
        assert_eq!(clock(3725.0), "1:02:05");
    }
}
