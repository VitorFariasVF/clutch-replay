//! Biblioteca na janela nativa: dias e partidas à esquerda, player e clips à direita.
use crate::{
    look::{self, Palette},
    player::Player,
    thumbs::Thumbs,
};
use clutch_core::Engine;
use eframe::egui;
use serde_json::Value;
use std::{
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
    /// (tipo, segundo do clip) de cada evento, para a linha do tempo.
    events: Vec<(String, f64)>,
}

struct Group {
    /// Dia, jogo e partida: identifica o grupo entre uma leitura e outra.
    key: String,
    game: String,
    title: String,
    detail: String,
    clips: Vec<Clip>,
}

#[derive(Clone, Copy, PartialEq)]
enum Column {
    Kind,
    Name,
    Duration,
    Size,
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
        other => other,
    }
    .to_string()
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
        for m in day["matches"].as_array().into_iter().flatten() {
            let time = m["started_at"].as_str().and_then(|s| s.get(11..16)).unwrap_or("");
            let place = m["info"]["champion"].as_str().or_else(|| m["info"]["map"].as_str()).unwrap_or("");
            out.push(Group {
                key: m["dir"].as_str().unwrap_or_default().into(),
                game: game.into(),
                title: format!("Partida {:02} · {time} {place}", m["number"].as_u64().unwrap_or(0)),
                detail: format!("{date} · {game}"),
                clips: clips_of(&m["clips"]),
            });
        }
        let loose = clips_of(&day["loose"]);
        if !loose.is_empty() {
            out.push(Group { key: format!("{game}/{date}"), game: game.into(), title: "Fora de partida".into(), detail: format!("{date} · {game}"), clips: loose });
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

pub struct ClipsView {
    groups: Vec<Group>,
    loaded: Instant,
    selected: String,
    game: String,
    kind: String,
    column: Column,
    ascending: bool,
    deleting: Option<Clip>,
    /// Partida (pasta relativa) esperando confirmação para ser excluída.
    removing: Option<String>,
    /// Clip mostrado no quadro de cima.
    current: String,
    message: String,
    /// Vídeo tocando (e o arquivo dele).
    player: Option<(String, Player)>,
    /// Clip pedido por fora (Início), para abrir no próximo quadro.
    wanted: Option<String>,
    volume: f32,
}

impl ClipsView {
    pub fn new(engine: &Engine) -> Self {
        Self { groups: groups(&engine.library()), loaded: Instant::now(), selected: String::new(), game: String::new(), kind: String::new(), column: Column::Name, ascending: true, deleting: None, removing: None, current: String::new(), message: String::new(), player: None, wanted: None, volume: 0.8 }
    }

    /// Mostra e toca este clip (caminho relativo à pasta base).
    pub fn watch(&mut self, engine: &Engine, file: &str) {
        self.reload(engine);
        if let Some(g) = self.groups.iter().find(|g| g.clips.iter().any(|c| c.file == file)) {
            self.selected = g.key.clone();
        }
        (self.game, self.kind) = (String::new(), String::new());
        self.current = file.into();
        self.wanted = Some(file.into());
    }

    /// Para o vídeo (saiu da tela, ou o arquivo vai ser apagado).
    pub fn stop(&mut self) {
        if let Some((_, player)) = self.player.take() {
            self.volume = player.volume();
        }
    }

    fn play(&mut self, ctx: &egui::Context, engine: &Engine, file: &str) {
        self.stop();
        self.current = file.into();
        match Player::open(ctx, &Self::full_path(engine, file), self.volume) {
            Ok(player) => {
                self.player = Some((file.into(), player));
                self.message.clear();
            }
            Err(e) => self.message = e,
        }
    }

    fn reload(&mut self, engine: &Engine) {
        self.groups = groups(&engine.library());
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

    pub fn show(&mut self, ui: &mut egui::Ui, engine: &Engine, p: Palette, thumbs: &mut Thumbs) {
        if self.loaded.elapsed() > Duration::from_secs(15) {
            self.reload(engine);
        }
        let mut games: Vec<String> = self.groups.iter().map(|g| g.game.clone()).collect();
        games.sort();
        games.dedup();
        let mut kinds: Vec<String> = self.groups.iter().flat_map(|g| g.clips.iter().map(|c| c.kind.clone())).collect();
        kinds.sort();
        kinds.dedup();
        let (game, kind) = (self.game.clone(), self.kind.clone());
        let visible: Vec<usize> = (0..self.groups.len())
            .filter(|&i| {
                let g = &self.groups[i];
                (game.is_empty() || g.game == game) && (kind.is_empty() || g.clips.iter().any(|c| c.kind == kind))
            })
            .collect();
        let current = visible.iter().copied().find(|&i| self.groups[i].key == self.selected).or_else(|| visible.first().copied());
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            look::card(ui, p, 16, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(228.0);
                    ui.label(look::strong("Partidas e clips"));
                    for (id, value, options, label) in [("jogo", &mut self.game, &games, "Todos os jogos"), ("evento", &mut self.kind, &kinds, "Todos os eventos")] {
                        let shown = |v: &str| if v.is_empty() { label.to_string() } else if id == "evento" { kind_name(v) } else { v.to_string() };
                        egui::ComboBox::from_id_salt(id).width(200.0).selected_text(shown(value)).show_ui(ui, |ui| {
                            ui.selectable_value(value, String::new(), label);
                            for o in options {
                                ui.selectable_value(value, o.clone(), shown(o));
                            }
                        });
                    }
                    let matches = visible.iter().filter(|&&i| self.groups[i].title != "Fora de partida").count();
                    let total: usize = visible.iter().map(|&i| self.groups[i].clips.len()).sum();
                    ui.label(format!("{matches} partidas · {total} clips"));
                    if ui.button("Atualizar lista").clicked() {
                        self.reload(engine);
                    }
                    egui::ScrollArea::vertical().id_salt("partidas").auto_shrink([false, true]).show(ui, |ui| {
                        let mut day = "";
                        for &i in &visible {
                            let Some(g) = self.groups.get(i) else { break };
                            if g.detail != day {
                                day = &g.detail;
                                ui.label(format!("▼ {day}"));
                            }
                            let on = current == Some(i);
                            let text = format!("{}\n{} clips", g.title, g.clips.len());
                            let button = egui::Button::new(text).fill(p.surface2).stroke(egui::Stroke::new(if on { 2.0 } else { 1.0 }, if on { p.accent } else { p.line }));
                            if ui.add_sized([ui.available_width(), 50.0], button).clicked() {
                                self.selected = g.key.clone();
                            }
                        }
                    });
                });
            });
            look::card(ui, p, 16, |ui| {
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width()).min(840.0));
                    match current.filter(|&i| i < self.groups.len()) {
                        Some(i) => self.clips(ui, engine, i, p, thumbs),
                        None => {
                            ui.label(look::strong("Nada para mostrar com esses filtros."));
                        }
                    }
                });
            });
        });
        self.confirm(ui.ctx().clone(), engine);
        self.confirm_match(ui.ctx().clone(), engine);
    }

    fn clips(&mut self, ui: &mut egui::Ui, engine: &Engine, group: usize, p: Palette, thumbs: &mut Thumbs) {
        let g = &self.groups[group];
        ui.horizontal(|ui| {
            ui.label(look::strong(format!("{} · {}", g.title, g.detail)));
            if g.title != "Fora de partida" && ui.button("Excluir partida").clicked() {
                self.removing = Some(g.key.clone());
            }
        });
        let mut clips: Vec<Clip> = g.clips.iter().filter(|c| self.kind.is_empty() || c.kind == self.kind).cloned().collect();
        sort(&mut clips, self.column, self.ascending);
        let Some(shown) = clips.iter().find(|c| c.file == self.current).or_else(|| clips.first()).cloned() else {
            ui.label("Nenhum clip nesta partida.");
            return;
        };
        let width = ui.available_width().min(640.0);
        let path = Self::full_path(engine, &shown.file);
        if self.wanted.take().is_some_and(|w| w == shown.file) {
            self.play(ui.ctx(), engine, &shown.file);
        }
        if self.player.as_ref().is_some_and(|(file, _)| *file != shown.file) {
            self.stop();
        }
        if let Some((_, player)) = &mut self.player {
            player.show(ui, p, width, &shown.events);
        } else {
            let size = egui::vec2(width, width * 9.0 / 16.0);
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
            ui.painter().rect_filled(rect, 8, p.surface2);
            if let Some(t) = thumbs.get(ui.ctx(), &path) {
                egui::Image::new((t.id(), size)).corner_radius(8).paint_at(ui, rect);
            }
            ui.painter().circle_filled(rect.center(), 30.0, egui::Color32::from_black_alpha(160));
            ui.painter().add(egui::Shape::convex_polygon(vec![rect.center() + egui::vec2(-9.0, -13.0), rect.center() + egui::vec2(15.0, 0.0), rect.center() + egui::vec2(-9.0, 13.0)], egui::Color32::WHITE, egui::Stroke::NONE));
            if response.on_hover_text("Assistir").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.play(ui.ctx(), engine, &shown.file);
            }
        }
        ui.horizontal(|ui| {
            ui.label(format!("{} · {:.0} s", shown.name, shown.secs));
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
        ui.horizontal(|ui| {
            for (column, name, w) in [(Column::Kind, "Tipo", 100.0), (Column::Name, "Hora", 230.0), (Column::Duration, "Duração", 80.0), (Column::Size, "Tamanho", 90.0)] {
                let arrow = if self.column != column { "" } else if self.ascending { " ▲" } else { " ▼" };
                if ui.add_sized([w, 28.0], egui::Button::new(format!("{name}{arrow}")).frame(false)).clicked() {
                    self.ascending = self.column != column || !self.ascending;
                    self.column = column;
                }
            }
        });
        egui::ScrollArea::vertical().id_salt("clips").auto_shrink([false, false]).show(ui, |ui| {
            for c in clips {
                let (row, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 44.0), egui::Sense::click());
                let on = c.file == shown.file;
                if on || response.hovered() {
                    ui.painter().rect_filled(row, 0, p.surface2);
                }
                if on {
                    ui.painter().rect_filled(egui::Rect::from_min_size(row.min, egui::vec2(3.0, row.height())), 0, p.accent);
                }
                ui.painter().hline(row.x_range(), row.bottom(), egui::Stroke::new(1.0, p.line));
                let mut x = row.left() + 10.0;
                for (text, w) in [(kind_name(&c.kind), 108.0), (c.name.clone(), 238.0), (format!("{:.0} s", c.secs), 88.0), (format!("{:.1} MB", c.mb), 98.0)] {
                    ui.painter().text(egui::pos2(x, row.center().y), egui::Align2::LEFT_CENTER, text, egui::FontId::proportional(14.0), p.text);
                    x += w;
                }
                let buttons = egui::Rect::from_min_max(egui::pos2(x, row.top() + 6.0), egui::pos2(row.right() - 6.0, row.bottom() - 6.0));
                let mut play = false;
                ui.scope_builder(egui::UiBuilder::new().max_rect(buttons), |ui| {
                    ui.horizontal(|ui| {
                        play = ui.button("Assistir").clicked();
                        if ui.button("Apagar").clicked() {
                            self.deleting = Some(c.clone());
                        }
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

    fn confirm_match(&mut self, ctx: egui::Context, engine: &Engine) {
        let Some(dir) = self.removing.clone() else { return };
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("excluir-partida")).show(&ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Excluir esta partida?");
            ui.label("Os clips não são apagados: eles vão para a pasta do dia, como clips fora de partida.");
            ui.horizontal(|ui| {
                if ui.button("Cancelar").clicked() {
                    answer = Some(false);
                }
                if ui.button("Excluir partida").clicked() {
                    answer = Some(true);
                }
            });
        });
        if modal.should_close() {
            answer = answer.or(Some(false));
        }
        let Some(yes) = answer else { return };
        self.removing = None;
        if yes {
            // O player segura o arquivo aberto, e mover falharia.
            self.stop();
            self.message = engine.delete_match(&dir).map_or_else(|e| e, |n| format!("Partida excluída; {n} clip(s) movidos para a pasta do dia."));
            self.reload(engine);
        }
    }

    fn confirm(&mut self, ctx: egui::Context, engine: &Engine) {
        let Some(clip) = self.deleting.clone() else { return };
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("apagar-clip")).show(&ctx, |ui| {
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
            self.message = engine.delete_clip(&clip.file).map_or_else(|e| e, |()| "Clip apagado.".into());
            self.reload(engine);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_matches_and_loose_clips_and_sorts_them() {
        let clip = |name: &str, mb: f64| json!({"file": format!("CS2/{name}"), "name": name, "kind": "kill", "duration_secs": 30, "size_mb": mb});
        let lib = json!({"days": [{"date": "2026-12-05", "game_label": "CS2",
            "matches": [{"dir": "CS2/p1", "number": 1, "started_at": "2026-12-05T18:31:29-03:00", "info": {"map": "mirage"}, "clips": [clip("b.mp4", 5.0), clip("a.mp4", 9.0)]}],
            "loose": [clip("c.mp4", 1.0)]}]});
        let g = groups(&lib);
        assert_eq!((g.len(), g[0].title.as_str(), g[1].title.as_str()), (2, "Partida 01 · 18:31 mirage", "Fora de partida"));
        let mut clips = g[0].clips.clone();
        sort(&mut clips, Column::Name, true);
        assert_eq!(clips[0].name, "a.mp4");
        sort(&mut clips, Column::Size, false);
        assert_eq!(clips[0].mb, 9.0);
        assert_eq!(kind_name("multikill5"), "Multikill x5");
    }
}
