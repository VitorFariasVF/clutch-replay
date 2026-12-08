//! Treino de gatilho de tela: você marca o aviso (kill, morte, vitória...) num quadro parado do
//! clip, e o app aprende a reconhecê-lo. Antes de salvar, dá para testar no vídeo inteiro.
use crate::{frames::Frames, look::Palette};
use clutch_core::{
    setup::PubgTemplateReq,
    triggers::pubg::{self, Gray},
    Engine,
};
use eframe::egui::{self, Color32, Pos2, Rect};
use std::{
    path::Path,
    sync::{Arc, Mutex},
    thread,
};

const KINDS: [(&str, &str); 8] = [("kill", "Kill"), ("knockout", "Derrubou inimigo"), ("headshot", "Headshot"), ("death", "Morte"), ("knocked", "Foi derrubado"), ("win", "Vitória"), ("start", "Início da partida"), ("end", "Fim da partida")];

/// Andamento do teste no vídeo, escrito pela thread que lê os quadros.
#[derive(Default)]
struct Scan {
    running: bool,
    progress: f32,
    /// (segundo, semelhança) onde o modelo reconheceu.
    hits: Vec<(f64, f32)>,
    finished: bool,
    error: Option<String>,
}

pub struct Train {
    file: String,
    /// Pasta dos clips do jogo (o primeiro pedaço do caminho).
    game: String,
    position: f64,
    frame: Gray,
    texture: Option<egui::TextureHandle>,
    drag: Option<(Pos2, Pos2)>,
    area: Option<(usize, usize, usize, usize)>,
    kind: usize,
    threshold: f32,
    message: String,
    /// Nome que o usuário dá ao gatilho (ex.: "Ace").
    name: String,
    /// Só deixa salvar depois de um teste no vídeo que reconheceu o aviso (aba Treino).
    require_test: bool,
    scan: Arc<Mutex<Scan>>,
    /// Certo (`true`) ou errado para cada ponto reconhecido, na ordem da lista.
    marks: Vec<Option<bool>>,
    /// Quadro do ponto clicado na lista.
    preview: Option<(f64, egui::TextureHandle)>,
}

/// Retângulo arrastado na tela → (x, y, largura, altura) em pontos do quadro de 640x360.
fn to_frame(drag: (Pos2, Pos2), shown: Rect) -> (usize, usize, usize, usize) {
    let map = |p: Pos2| {
        let x = ((p.x - shown.left()) / shown.width() * pubg::W as f32).clamp(0.0, pubg::W as f32);
        let y = ((p.y - shown.top()) / shown.height() * pubg::H as f32).clamp(0.0, pubg::H as f32);
        (x as usize, y as usize)
    };
    let (a, b) = (map(drag.0), map(drag.1));
    (a.0.min(b.0), a.1.min(b.1), a.0.abs_diff(b.0), a.1.abs_diff(b.1))
}

/// Gatilhos que se repetem na tela por vários quadros contam como um só.
fn merge(hits: &[(f64, f32)]) -> Vec<(f64, f32)> {
    let mut out: Vec<(f64, f32)> = Vec::new();
    for &(t, s) in hits {
        match out.last_mut() {
            Some(last) if t - last.0 < 3.0 => last.1 = last.1.max(s),
            _ => out.push((t, s)),
        }
    }
    out
}

/// Exigência que separa os pontos certos dos errados: o meio entre o pior certo e o melhor errado.
/// `None` se faltam marcas de um dos lados ou se os errados pontuam tanto quanto os certos.
fn suggest(events: &[(f64, f32)], marks: &[Option<bool>]) -> Option<f32> {
    let of = |mark| events.iter().zip(marks).filter(move |(_, m)| **m == Some(mark)).map(|(e, _)| e.1);
    let (right_min, wrong_max) = (of(true).reduce(f32::min)?, of(false).reduce(f32::max)?);
    (wrong_max < right_min).then(|| ((wrong_max + right_min) / 2.0).clamp(0.5, 0.99))
}

impl Train {
    pub fn new(file: &str, position: f64, frame: Gray) -> Self {
        Self { game: file.split('/').next().unwrap_or_default().to_string(), file: file.to_string(), position, frame, texture: None, drag: None, area: None, kind: 0, threshold: 0.8, message: String::new(), name: String::new(), require_test: false, scan: Arc::default(), marks: Vec::new(), preview: None }
    }

    /// Treino da aba própria: o jogo vem da escolha do usuário e o teste no vídeo é obrigatório.
    pub fn for_tab(game: &str, position: f64, frame: Gray) -> Self {
        Self { game: game.to_string(), require_test: true, ..Self::new("", position, frame) }
    }

    pub fn file(&self) -> &str {
        &self.file
    }

    /// Anda pelo vídeo inteiro e anota onde o modelo (ainda não salvo) reconhece o aviso.
    fn test(&mut self, ctx: &egui::Context, path: &Path) {
        let Some((x, y, w, h)) = self.area else {
            self.message = "Arraste um retângulo em volta do aviso.".into();
            return;
        };
        let template = match pubg::make_template(&self.frame, x, y, w, h, KINDS[self.kind].0, self.threshold) {
            Ok(t) => t,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        (self.marks, self.preview) = (Vec::new(), None);
        *self.scan.lock().unwrap() = Scan { running: true, ..Scan::default() };
        let (scan, ctx, path) = (self.scan.clone(), ctx.clone(), path.to_path_buf());
        thread::spawn(move || {
            let result = (|| -> Result<(), String> {
                let mut frames = Frames::open(&path)?;
                let total = frames.duration.max(1.0);
                let mut next_at = 0.0;
                // Dois quadros por segundo bastam: o aviso fica na tela por mais tempo que isso.
                while let Some((t, rgba)) = frames.next_from(next_at) {
                    next_at = t + 0.5;
                    let s = pubg::score(&template, &crate::frames::gray_of(&rgba));
                    let mut state = scan.lock().unwrap();
                    state.progress = (t / total) as f32;
                    if s >= template.threshold {
                        state.hits.push((t, s));
                    }
                    drop(state);
                    ctx.request_repaint();
                }
                Ok(())
            })();
            let mut state = scan.lock().unwrap();
            state.running = false;
            state.finished = true;
            state.error = result.err();
            ctx.request_repaint();
        });
    }

    /// Desenha o treino. Devolve `true` quando o usuário voltou ao clip.
    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, engine: &Engine, p: Palette, path: &Path) -> bool {
        let mut done = false;
        let texture = self.texture.get_or_insert_with(|| ctx.load_texture("treino", egui::ColorImage::from_gray([self.frame.w, self.frame.h], &self.frame.px), egui::TextureOptions::LINEAR)).clone();
        ui.horizontal(|ui| {
            if ui.button("‹ Voltar").clicked() {
                done = true;
            }
            ui.label(crate::look::strong(format!("Treinar gatilho · {} · quadro em {}:{:02}", self.game, self.position as u64 / 60, self.position as u64 % 60)));
        });
        ui.label("Arraste um retângulo em volta do aviso na tela (o texto ou o ícone que aparece quando o gatilho acontece), escolha o que ele significa e teste.");
        let width = ui.available_width().min(960.0);
        let size = egui::vec2(width, width * pubg::H as f32 / pubg::W as f32);
        let response = ui.add(egui::Image::new((texture.id(), size)).sense(egui::Sense::drag()));
        if let Some(pointer) = response.interact_pointer_pos() {
            if response.drag_started() {
                (*self.scan.lock().unwrap(), self.marks) = (Scan::default(), Vec::new());
                self.drag = Some((pointer, pointer));
            }
            if let Some(drag) = &mut self.drag {
                drag.1 = pointer;
                self.area = Some(to_frame(*drag, response.rect));
            }
        }
        if let Some((x, y, w, h)) = self.area {
            let scale = size.x / pubg::W as f32;
            let min = response.rect.min + egui::vec2(x as f32, y as f32) * scale;
            ui.painter().rect_stroke(Rect::from_min_size(min, egui::vec2(w as f32, h as f32) * scale), 0, egui::Stroke::new(2.0, Color32::RED), egui::StrokeKind::Outside);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Nome do gatilho");
            ui.add(egui::TextEdit::singleline(&mut self.name).hint_text("Ex.: Ace").desired_width(140.0).char_limit(40));
            egui::ComboBox::from_id_salt("tipo-treino").selected_text(KINDS[self.kind].1).show_ui(ui, |ui| {
                for (i, (_, name)) in KINDS.iter().enumerate() {
                    ui.selectable_value(&mut self.kind, i, *name);
                }
            });
            ui.label("Exigência");
            if ui.add(egui::Slider::new(&mut self.threshold, 0.5..=0.99).show_value(true)).changed() {
                (*self.scan.lock().unwrap(), self.marks) = (Scan::default(), Vec::new());
            }
            if ui.button("Testar no vídeo").on_hover_text("Anda pelo clip inteiro e mostra onde o app reconheceria o aviso").clicked() {
                self.test(ctx, path);
            }
            if ui.add(crate::look::primary(p, "Salvar modelo")).clicked() {
                let validated = self.marks.contains(&Some(true));
                self.message = match self.area {
                    None => "Arraste um retângulo em volta do aviso.".into(),
                    Some(_) if self.require_test && self.name.trim().is_empty() => "Dê um nome ao gatilho.".into(),
                    Some(_) if self.require_test && !validated => "Teste no vídeo e marque pelo menos um ponto como certo antes de salvar.".into(),
                    Some((x, y, w, h)) => engine
                        .screen_add_template(&self.game, PubgTemplateReq { shot: 0, x, y, w, h, kind: KINDS[self.kind].0.into(), threshold: self.threshold, gray: Some(self.frame.px.clone()), name: self.name.clone() })
                        .map_or_else(|e| e, |()| "Modelo salvo. Ative o jogo na lista de gatilhos automáticos.".into()),
                };
            }
        });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        let (running, progress, error, finished, hits) = {
            let s = self.scan.lock().unwrap();
            (s.running, s.progress, s.error.clone(), s.finished, s.hits.clone())
        };
        if running {
            ui.add(egui::ProgressBar::new(progress).text("Procurando no vídeo…"));
        }
        if let Some(e) = &error {
            ui.colored_label(p.accent, e);
        }
        if finished && error.is_none() {
            let events = merge(&hits);
            self.marks.resize(events.len(), None);
            if events.is_empty() {
                ui.label("Não reconheceu em nenhum ponto do vídeo (nem no quadro marcado?). Baixe a exigência ou marque outra área.");
            } else {
                ui.label(format!("Reconheceu {} vez(es). Clique no tempo para ver o quadro e marque se está certo.", events.len()));
                for (i, (t, s)) in events.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.button(format!("{}:{:02} ({:.0}%)", *t as u64 / 60, *t as u64 % 60, s * 100.0)).clicked() {
                            self.preview = Frames::open(path).ok().and_then(|mut f| f.frame_at(*t)).map(|f| (*t, ctx.load_texture("treino-ponto", egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.px), egui::TextureOptions::LINEAR)));
                        }
                        for (value, label) in [(true, "✔ Certo"), (false, "✖ Errado")] {
                            if ui.selectable_label(self.marks[i] == Some(value), label).clicked() {
                                self.marks[i] = Some(value);
                            }
                        }
                    });
                }
                if let Some((t, texture)) = &self.preview {
                    let width = ui.available_width().min(480.0);
                    ui.label(egui::RichText::new(format!("Quadro em {}:{:02}", *t as u64 / 60, *t as u64 % 60)).small().color(p.muted));
                    ui.add(egui::Image::new((texture.id(), egui::vec2(width, width * texture.resolution()[1] as f32 / texture.resolution()[0] as f32))));
                }
                if self.marks.contains(&Some(true)) && self.marks.contains(&Some(false)) {
                    if let Some(suggested) = suggest(&events, &self.marks) {
                        ui.horizontal(|ui| {
                            ui.label(format!("Exigência sugerida: {suggested:.2}"));
                            if ui.button("Aplicar e testar de novo").clicked() {
                                self.threshold = suggested;
                                self.test(ctx, path);
                            }
                        });
                    } else {
                        ui.label(egui::RichText::new("Os pontos errados se parecem com os certos: marque outra área do aviso.").small().color(p.muted));
                    }
                }
            }
        }
        ui.add_space(8.0);
        ui.label(crate::look::strong("Modelos deste jogo"));
        for t in engine.screen_templates(&self.game) {
            ui.horizontal(|ui| {
                ui.label(format!("{} · {} ({}x{}, exigência {:.2})", if t.name.is_empty() { "Sem nome" } else { &t.name }, t.kind, t.w, t.h, t.threshold));
                if ui.button("Apagar modelo").clicked() {
                    engine.screen_delete_template(&self.game, &t.id);
                }
            });
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sugere_a_exigencia_entre_o_pior_certo_e_o_melhor_errado() {
        let events = [(1.0, 0.95), (2.0, 0.85), (3.0, 0.70)];
        assert_eq!(suggest(&events, &[Some(true), Some(true), Some(false)]), Some(0.775));
        assert_eq!(suggest(&events, &[Some(true), None, None]), None, "sem errados");
        assert_eq!(suggest(&events, &[Some(false), Some(true), None]), None, "errado acima do certo");
    }

    #[test]
    fn mesma_jogada_vista_em_varios_quadros_conta_uma_vez() {
        let hits = [(10.0, 0.82), (10.5, 0.9), (11.0, 0.85), (30.0, 0.81)];
        assert_eq!(merge(&hits), vec![(10.0, 0.9), (30.0, 0.81)]);
    }
}
