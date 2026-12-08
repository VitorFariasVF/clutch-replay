//! Calibração do reconhecimento por tela: escolha o jogo, um quadro guardado (F8, só PUBG) ou um
//! print colorido, marque o aviso e salve.
use crate::pick;
use clutch_core::{
    setup::PubgTemplateReq,
    triggers::pubg::{self, Gray},
    Engine,
};
use eframe::egui::{self, Color32, Pos2, Rect};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
};

const KINDS: [(&str, &str); 8] = [("kill", "Kill"), ("knockout", "Derrubou inimigo"), ("headshot", "Headshot"), ("death", "Morte"), ("knocked", "Foi derrubado"), ("win", "Vitória"), ("start", "Início da partida"), ("end", "Fim da partida")];

/// Reduz o print para o tamanho que o app compara e converte para cinza com a mesma conta da captura.
fn gray_from_image(image: image::DynamicImage) -> Gray {
    let small = image.resize_exact(pubg::W as u32, pubg::H as u32, image::imageops::FilterType::Triangle).to_rgb8();
    let px = small.pixels().map(|p| ((u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000) as u8).collect();
    Gray { w: pubg::W, h: pubg::H, px }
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

#[derive(Default)]
pub struct PubgView {
    /// Imagem sendo marcada, e se ela veio de um print (senão, o número do quadro).
    image: Option<(egui::TextureHandle, Option<Gray>, usize)>,
    drag: Option<(Pos2, Pos2)>,
    area: Option<(usize, usize, usize, usize)>,
    kind: usize,
    threshold: f32,
    picked: Arc<Mutex<Option<PathBuf>>>,
    message: String,
    /// Jogo (pasta dos clips) cujos modelos estão sendo editados.
    game: String,
}

impl PubgView {
    fn load(&mut self, ctx: &egui::Context, gray: &Gray, upload: bool, shot: usize) {
        let pixels = egui::ColorImage::from_gray([gray.w, gray.h], &gray.px);
        let texture = ctx.load_texture("pubg", pixels, egui::TextureOptions::LINEAR);
        let sent = upload.then(|| Gray { w: gray.w, h: gray.h, px: gray.px.clone() });
        self.image = Some((texture, sent, shot));
        (self.drag, self.area) = (None, None);
    }

    pub fn show(&mut self, ui: &mut egui::Ui, engine: &Engine) {
        let ctx = ui.ctx().clone();
        let games = engine.screen_games();
        if !games.contains(&self.game) {
            self.game = games.first().cloned().unwrap_or_default();
        }
        let is_pubg = games.first() == Some(&self.game);
        let dir = pubg::pubg_dir();
        egui::ComboBox::from_id_salt("jogo-tela").selected_text(self.game.clone()).show_ui(ui, |ui| {
            for g in &games {
                ui.selectable_value(&mut self.game, g.clone(), g);
            }
        });
        if self.threshold == 0.0 {
            self.threshold = 0.75;
        }
        let chosen = self.picked.lock().unwrap().take();
        if let Some(path) = chosen {
            match image::open(&path) {
                Ok(image) => {
                    let wide = (image.width() as f32 / image.height() as f32 - 16.0 / 9.0).abs() > 0.05;
                    self.message = if wide { "A imagem não é 16:9: confirme que é um print da tela inteira.".into() } else { "Arraste um retângulo em volta do aviso.".into() };
                    self.load(&ctx, &gray_from_image(image), true, 0);
                }
                Err(e) => self.message = format!("Não consegui abrir a imagem: {e}"),
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Enviar um print colorido…").clicked() {
                let (picked, ctx) = (self.picked.clone(), ctx.clone());
                thread::spawn(move || {
                    *picked.lock().unwrap() = pick::pick(false);
                    ctx.request_repaint();
                });
            }
            for n in 0..if is_pubg { pubg::shots_count(&dir) } else { 0 } {
                if ui.button(format!("Quadro {n}")).clicked() {
                    match engine.pubg_shot_bmp(n).and_then(|b| pubg::read_bmp(&b)) {
                        Some(gray) => self.load(&ctx, &gray, false, n),
                        None => self.message = "Quadro não encontrado.".into(),
                    }
                }
            }
        });
        if is_pubg {
            ui.label("Os quadros são os últimos segundos guardados ao apertar a tecla do clip em partida (0 = mais recente).");
        } else {
            ui.label("Dica: também dá para treinar por um clip, na Biblioteca: pause no aviso e use Treinar gatilho.");
        }
        if let Some((texture, sent, shot)) = &self.image {
            let size = egui::vec2(pubg::W as f32, pubg::H as f32);
            let response = ui.add(egui::Image::new((texture.id(), size)).sense(egui::Sense::drag()));
            if let Some(p) = response.interact_pointer_pos() {
                if response.drag_started() {
                    self.drag = Some((p, p));
                }
                if let Some(drag) = &mut self.drag {
                    drag.1 = p;
                    self.area = Some(to_frame(*drag, response.rect));
                }
            }
            if let Some((x, y, w, h)) = self.area {
                let min = response.rect.min + egui::vec2(x as f32, y as f32);
                ui.painter().rect_stroke(Rect::from_min_size(min, egui::vec2(w as f32, h as f32)), 0, egui::Stroke::new(2.0, Color32::RED), egui::StrokeKind::Outside);
            }
            egui::ComboBox::from_id_salt("tipo-pubg").selected_text(KINDS[self.kind].1).show_ui(ui, |ui| {
                for (i, (_, name)) in KINDS.iter().enumerate() {
                    ui.selectable_value(&mut self.kind, i, *name);
                }
            });
            ui.add(egui::Slider::new(&mut self.threshold, 0.5..=0.99).text("Exigência"));
            if ui.button("Salvar modelo").clicked() {
                self.message = match self.area {
                    None => "Arraste um retângulo em volta do aviso.".into(),
                    Some((x, y, w, h)) => engine
                        .screen_add_template(&self.game, PubgTemplateReq { shot: *shot, x, y, w, h, kind: KINDS[self.kind].0.into(), threshold: self.threshold, gray: sent.as_ref().map(|g| g.px.clone()), name: String::new() })
                        .map_or_else(|e| e, |()| "Modelo salvo.".into()),
                };
            }
        }
        ui.label(&self.message);
        for t in engine.screen_templates(&self.game) {
            ui.horizontal(|ui| {
                ui.label(format!("{} ({}x{}, exigência {:.2})", t.kind, t.w, t.h, t.threshold));
                if ui.button("Apagar modelo").clicked() {
                    engine.screen_delete_template(&self.game, &t.id);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn print_becomes_gray_frame_and_drag_maps_to_it() {
        let red = image::RgbImage::from_pixel(1920, 1080, image::Rgb([255, 0, 0]));
        let gray = gray_from_image(red.into());
        assert_eq!((gray.w, gray.h, gray.px.len()), (640, 360, 640 * 360));
        assert!(gray.px.iter().all(|&p| p == 76), "mesma conta da captura");
        let shown = Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(640.0, 360.0));
        assert_eq!(to_frame((egui::pos2(110.0, 70.0), egui::pos2(60.0, 40.0)), shown), (50, 20, 50, 30));
        assert_eq!(to_frame((egui::pos2(0.0, 0.0), egui::pos2(9999.0, 9999.0)), shown), (0, 0, 640, 360));
    }
}
