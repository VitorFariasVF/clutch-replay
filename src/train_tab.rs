//! Aba Treino: a lista de jogos treinados (com interruptor de reconhecimento por tela) e o passo a
//! passo para treinar um jogo novo: processo e nome, vídeo e quadro, marcar o aviso, testar e salvar.
use crate::{
    frames::{gray_of, Frames},
    look::{self, Icon, Palette},
    pick,
    train::Train,
};
use clutch_core::{capture::detect, Engine};
use eframe::egui::{self, RichText};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
};

#[derive(Default)]
pub struct TrainTab {
    wizard: Option<Wizard>,
    message: String,
    /// (pasta do jogo, texto) enquanto o nome dele está sendo editado.
    renaming: Option<(String, String)>,
    /// Pasta do jogo que espera a confirmação de "Remover".
    removing: Option<String>,
}

struct Wizard {
    /// 0 = jogo, 1 = vídeo e quadro, 2 = marcar o aviso.
    step: u8,
    programs: Vec<String>,
    exe: String,
    display: String,
    /// Pasta de clips do jogo, a chave dos modelos (preenchida ao confirmar o jogo).
    folder: String,
    clips: Vec<(String, PathBuf)>,
    path: Option<PathBuf>,
    duration: f64,
    at: f64,
    /// Arquivo escolhido na janela do Windows, que roda em outra thread.
    picked: Arc<Mutex<Option<PathBuf>>>,
    train: Option<Train>,
    message: String,
}

impl Wizard {
    fn new(engine: &Engine) -> Self {
        let base = engine.config().output_dir;
        let lib = engine.library();
        let mut clips = Vec::new();
        for day in lib["days"].as_array().into_iter().flatten() {
            let (date, game) = (day["date"].as_str().unwrap_or_default(), day["game_label"].as_str().unwrap_or_default());
            let in_matches = day["matches"].as_array().into_iter().flatten().flat_map(|m| m["clips"].as_array().into_iter().flatten());
            for c in in_matches.chain(day["loose"].as_array().into_iter().flatten()) {
                let (Some(file), Some(name)) = (c["file"].as_str(), c["name"].as_str()) else { continue };
                clips.push((format!("{date} · {game} · {name}"), file.split('/').fold(base.clone(), |p, part| p.join(part))));
            }
        }
        clips.sort_by(|a, b| b.0.cmp(&a.0));
        Self { step: 0, programs: detect::open_programs(), exe: String::new(), display: String::new(), folder: String::new(), clips, path: None, duration: 0.0, at: 0.0, picked: Arc::default(), train: None, message: String::new() }
    }

    /// Vídeo escolhido: lê a duração para o controle do quadro.
    fn set_video(&mut self, path: PathBuf) {
        match Frames::open(&path) {
            Ok(f) => {
                (self.duration, self.at, self.message) = (f.duration, (f.duration / 2.0).floor(), String::new());
                self.path = Some(path);
            }
            Err(e) => self.message = format!("Não consegui abrir o vídeo: {e}"),
        }
    }

    /// Lê o quadro do segundo escolhido e abre o treino.
    fn load_frame(&mut self) {
        let Some(path) = &self.path else { return };
        match Frames::open(path).map(|mut f| f.frame_at(self.at)) {
            Ok(Some(frame)) => {
                self.train = Some(Train::for_tab(&self.folder, self.at, gray_of(&frame)));
                self.step = 2;
                self.message.clear();
            }
            Ok(None) => self.message = "Não consegui ler esse ponto do vídeo; escolha outro segundo.".into(),
            Err(e) => self.message = e,
        }
    }
}

fn mmss(s: f64) -> String {
    format!("{}:{:02}", s as u64 / 60, s as u64 % 60)
}

impl TrainTab {
    pub fn show(&mut self, ui: &mut egui::Ui, engine: &Arc<Engine>, p: Palette) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if let Some(mut w) = self.wizard.take() {
                if self.wizard_ui(&mut w, ui, engine, p) {
                    self.wizard = Some(w);
                }
            } else {
                self.list(ui, engine, p);
            }
        });
    }

    fn list(&mut self, ui: &mut egui::Ui, engine: &Arc<Engine>, p: Palette) {
        look::heading(ui, p, Icon::Target, "Treino de gatilhos");
        ui.label(RichText::new("Ensine o app a reconhecer o aviso de um jogo novo (kill, vitória, morte...) numa gravação sua. Depois ative o jogo na lista abaixo.").color(p.muted));
        ui.add_space(8.0);
        if ui.add(look::primary(p, "Treinar um jogo novo")).clicked() {
            self.wizard = Some(Wizard::new(engine));
        }
        if !self.message.is_empty() {
            ui.label(look::strong(&self.message));
        }
        look::heading(ui, p, Icon::Settings, "Gatilhos automáticos");
        let mut c = engine.config();
        let before = c.screen_enabled;
        look::card(ui, p, 0, |ui| {
            look::row(ui, p, "Reconhecimento por tela", "Chave geral dos jogos treinados. Lê a tela durante o jogo e pode pesar no FPS: teste antes de ligar.", |ui| look::switch(ui, p, &mut c.screen_enabled, "Reconhecimento por tela dos jogos treinados"));
        });
        if c.screen_enabled != before {
            self.message = engine.set_config(c).err().map(|e| e.join(" ")).unwrap_or_default();
        }
        ui.add_space(8.0);
        let games = engine.trained_games();
        if games.is_empty() {
            ui.label(RichText::new("Nenhum jogo treinado ainda.").color(p.muted));
        }
        for (folder, name, exe, on) in games {
            let templates = engine.screen_templates(&folder);
            let triggers = if templates.is_empty() { "nenhum gatilho treinado".to_string() } else { templates.iter().map(|t| if t.name.is_empty() { t.kind.clone() } else { t.name.clone() }).collect::<Vec<_>>().join(", ") };
            look::card(ui, p, 0, |ui| {
                let mut on_now = on;
                look::row(ui, p, &name, &format!("Processo: {exe} · Gatilhos: {triggers}"), |ui| {
                    look::switch(ui, p, &mut on_now, &name);
                    if let Some((f, text)) = self.renaming.as_mut().filter(|r| r.0 == folder) {
                        ui.add(egui::TextEdit::singleline(text).desired_width(150.0).char_limit(40));
                        if ui.add(look::primary(p, "OK")).clicked() {
                            self.message = engine.rename_game(f, text).err().unwrap_or_default();
                            self.renaming = None;
                        }
                    } else {
                        if ui.button("Treinar mais").clicked() {
                            let mut w = Wizard::new(engine);
                            (w.exe, w.display, w.folder, w.step) = (exe.clone(), name.clone(), folder.clone(), 1);
                            self.wizard = Some(w);
                        }
                        if ui.button("Renomear").on_hover_text("Só o nome na lista; o processo e a pasta de clips continuam os mesmos").clicked() {
                            self.renaming = Some((folder.clone(), name.clone()));
                        }
                        if self.removing.as_deref() == Some(&folder) {
                            if ui.add(look::danger(p, "Confirmar remoção")).clicked() {
                                self.message = engine.remove_trained_game(&folder).err().unwrap_or_else(|| "Jogo removido. Os clips gravados continuam.".into());
                                self.removing = None;
                            }
                        } else if ui.button("Remover").on_hover_text("Apaga os modelos treinados; os clips ficam").clicked() {
                            self.removing = Some(folder.clone());
                        }
                    }
                });
                if on_now != on {
                    self.message = engine.set_game_screen(&folder, on_now).err().unwrap_or_default();
                }
                for t in &templates {
                    let mut t_on = t.enabled;
                    let label = if t.name.is_empty() { t.kind.clone() } else { t.name.clone() };
                    look::row(ui, p, &format!("   {label}"), &format!("Gatilho · tipo {} · exigência {:.2}", t.kind, t.threshold), |ui| look::switch(ui, p, &mut t_on, &label));
                    if t_on != t.enabled {
                        self.message = engine.screen_set_template_enabled(&folder, &t.id, t_on).err().unwrap_or_default();
                    }
                }
            });
            ui.add_space(6.0);
        }
    }

    /// Devolve `false` quando o passo a passo terminou ou foi cancelado.
    fn wizard_ui(&mut self, w: &mut Wizard, ui: &mut egui::Ui, engine: &Arc<Engine>, p: Palette) -> bool {
        look::fade_in(ui, "treino", w.step);
        look::heading(ui, p, Icon::Target, "Treinar um jogo");
        ui.label(RichText::new(format!("Passo {} de 3 · {}", w.step + 1, ["Jogo", "Vídeo e quadro", "Marcar e validar o aviso"][w.step as usize])).color(p.muted));
        ui.add_space(6.0);
        let picked = w.picked.lock().unwrap().take();
        if let Some(path) = picked {
            w.set_video(path);
        }
        match w.step {
            0 => {
                look::card(ui, p, 0, |ui| {
                    look::row(ui, p, "Processo do jogo", "O nome do executável com o jogo aberto, como jogo.exe. É por ele que o app sabe que o jogo está rodando.", |ui| {
                        egui::ComboBox::from_id_salt("treino-processo").selected_text(if w.exe.is_empty() { "Escolha um programa aberto" } else { &w.exe }).show_ui(ui, |ui| {
                            for exe in w.programs.clone() {
                                if ui.selectable_value(&mut w.exe, exe.clone(), &exe).clicked() && w.display.is_empty() {
                                    w.display = detect::exe_stem(&exe).to_string();
                                }
                            }
                        });
                        if ui.button("Atualizar").on_hover_text("Lista de novo os programas abertos").clicked() {
                            w.programs = detect::open_programs();
                        }
                    });
                    look::row(ui, p, "Outro processo", "Se o jogo não aparece na lista, digite o nome do executável.", |ui| {
                        ui.add(egui::TextEdit::singleline(&mut w.exe).hint_text("jogo.exe").desired_width(260.0).margin(8));
                    });
                    look::row(ui, p, "Nome do jogo", "Como aparece na lista. Dá para renomear depois; o processo não muda.", |ui| {
                        ui.add(egui::TextEdit::singleline(&mut w.display).desired_width(260.0).char_limit(40).margin(8));
                    });
                });
                ui.add_space(8.0);
                let mut keep = true;
                ui.horizontal(|ui| {
                    let ready = w.exe.trim().to_ascii_lowercase().ends_with(".exe") && !w.display.trim().is_empty();
                    if ui.add_enabled(ready, look::primary(p, "Continuar")).on_hover_text("Confirma que é este o jogo").clicked() {
                        match engine.add_trained_game(&w.exe, &w.display) {
                            Ok(folder) => (w.folder, w.step, w.message) = (folder, 1, String::new()),
                            Err(e) => w.message = e,
                        }
                    }
                    if ui.button("Cancelar").clicked() {
                        keep = false;
                    }
                });
                ui.label(look::strong(&w.message));
                keep
            }
            1 => {
                look::card(ui, p, 0, |ui| {
                    look::row(ui, p, "Vídeo de treino", "Um clip em que o aviso do gatilho aparece na tela (de qualquer jogo gravado) ou um arquivo de vídeo seu.", |ui| {
                        egui::ComboBox::from_id_salt("treino-video").selected_text(w.path.as_ref().map_or("Escolha um clip".to_string(), |p| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())).show_ui(ui, |ui| {
                            for (label, path) in w.clips.clone() {
                                if ui.selectable_label(w.path.as_ref() == Some(&path), label).clicked() {
                                    w.set_video(path);
                                }
                            }
                        });
                        if ui.button("Escolher arquivo…").clicked() {
                            let (slot, ctx) = (w.picked.clone(), ui.ctx().clone());
                            thread::spawn(move || {
                                *slot.lock().unwrap() = pick::pick(false);
                                ctx.request_repaint();
                            });
                        }
                    });
                    if w.path.is_some() {
                        look::row(ui, p, "Quadro", &format!("O segundo do vídeo com o aviso visível (de {}).", mmss(w.duration)), |ui| {
                            ui.add(egui::Slider::new(&mut w.at, 0.0..=w.duration.max(1.0)).custom_formatter(|v, _| mmss(v)).step_by(1.0));
                        });
                    }
                });
                ui.add_space(8.0);
                let mut keep = true;
                ui.horizontal(|ui| {
                    if ui.add_enabled(w.path.is_some(), look::primary(p, "Usar este quadro")).clicked() {
                        w.load_frame();
                    }
                    if ui.button("Cancelar").clicked() {
                        keep = false;
                    }
                });
                ui.label(look::strong(&w.message));
                keep
            }
            _ => {
                let (Some(train), Some(path)) = (&mut w.train, w.path.clone()) else { return false };
                let ctx = ui.ctx().clone();
                if train.show(ui, &ctx, engine, p, &path) {
                    w.train = None;
                    w.step = 1;
                    return true;
                }
                ui.add_space(8.0);
                if ui.add(look::primary(p, "Concluir")).on_hover_text("Volta à lista; ative o jogo lá").clicked() {
                    self.message = format!("{} está na lista. Ative o interruptor dele para usar os gatilhos.", w.display);
                    return false;
                }
                true
            }
        }
    }
}
