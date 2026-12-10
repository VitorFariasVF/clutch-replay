//! Janela nativa (egui), sem navegador: barra lateral, temas e Início.
//! A janela vive numa thread própria; a thread principal continua sendo a da bandeja.
use crate::{
    clips_view::ClipsView,
    look::{self, Icon, Palette},
    settings::Settings,
    thumbs::Thumbs,
    train_tab::TrainTab,
};
use clutch_core::{base::config::THEMES, Engine};
use eframe::egui::{self, RichText};
use std::{
    path::PathBuf,
    sync::{atomic::{AtomicBool, Ordering::SeqCst}, mpsc, Arc, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

const ICO: &[u8] = include_bytes!("../assets/clutch-replay.ico");

/// A janela foi fechada sem jogo aberto: o app reinicia na bandeja para devolver a memória
/// que o driver de vídeo segura enquanto o processo vive.
pub static RESTART: AtomicBool = AtomicBool::new(false);

static OPEN: OnceLock<mpsc::Sender<()>> = OnceLock::new();
/// Janela aberta agora (para trazer à frente em vez de abrir outra).
static CTX: Mutex<Option<egui::Context>> = Mutex::new(None);

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Home,
    Library,
    Train,
    Settings,
    Guide,
}

struct Clip {
    path: PathBuf,
    name: String,
    detail: String,
    /// Data e nome (a hora) para ordenar do mais novo ao mais velho.
    order: String,
}

fn latest_clips(engine: &Engine) -> Vec<Clip> {
    let lib = engine.library();
    let base = engine.config().output_dir;
    let mut clips = Vec::new();
    for day in lib["days"].as_array().into_iter().flatten() {
        let date = day["date"].as_str().unwrap_or_default();
        let game = day["game_label"].as_str().unwrap_or_default();
        let in_matches = day["matches"].as_array().into_iter().flatten().flat_map(|m| m["clips"].as_array().into_iter().flatten());
        for c in in_matches.chain(day["loose"].as_array().into_iter().flatten()) {
            let (Some(file), Some(name)) = (c["file"].as_str(), c["name"].as_str()) else { continue };
            clips.push(Clip {
                path: file.split('/').fold(base.clone(), |p, part| p.join(part)),
                name: name.to_string(),
                detail: format!("{game} · {date}"),
                order: format!("{date} {name}"),
            });
        }
    }
    clips.sort_by(|a, b| b.order.cmp(&a.order));
    clips.truncate(8);
    clips
}

/// Um print automático: tela, seção das configurações, tema só para desenhar e tamanho da janela.
struct Shot {
    name: String,
    screen: Screen,
    section: Option<usize>,
    theme: Option<&'static str>,
    size: [f32; 2],
}

/// Tira os prints de todas as telas e fecha a janela (`CLUTCH_PRINTS=pasta`, só para a revisão de UX).
/// O próprio app lê os pixels da janela: não depende de captura de tela externa.
struct Prints {
    dir: PathBuf,
    steps: Vec<Shot>,
    at: usize,
    frames: u32,
    asked: bool,
    done: Arc<std::sync::atomic::AtomicBool>,
}

impl Prints {
    fn new(dir: PathBuf) -> Self {
        let mut steps = Vec::new();
        for (label, size) in [("largo", [1280.0, 800.0]), ("estreito", [760.0, 640.0])] {
            steps.push(Shot { name: format!("{label}-01-inicio"), screen: Screen::Home, section: None, theme: None, size });
            steps.push(Shot { name: format!("{label}-02-biblioteca"), screen: Screen::Library, section: None, theme: None, size });
            for (i, name) in crate::settings::SECTIONS.iter().enumerate() {
                steps.push(Shot { name: format!("{label}-{:02}-config-{}", 3 + i, name.to_lowercase().replace(' ', "-")), screen: Screen::Settings, section: Some(i), theme: None, size });
            }
            steps.push(Shot { name: format!("{label}-13-treino"), screen: Screen::Train, section: None, theme: None, size });
            steps.push(Shot { name: format!("{label}-14-guia"), screen: Screen::Guide, section: None, theme: None, size });
        }
        // O Início em cada tema, só no desenho (a configuração salva não muda).
        for t in THEMES {
            steps.push(Shot { name: format!("tema-{t}-1-inicio"), screen: Screen::Home, section: None, theme: Some(t), size: [1280.0, 800.0] });
            steps.push(Shot { name: format!("tema-{t}-2-biblioteca"), screen: Screen::Library, section: None, theme: Some(t), size: [1280.0, 800.0] });
            steps.push(Shot { name: format!("tema-{t}-3-config"), screen: Screen::Settings, section: Some(10), theme: Some(t), size: [1280.0, 800.0] });
        }
        Self { dir, steps, at: 0, frames: 0, asked: false, done: Arc::default() }
    }
}

struct App {
    engine: Arc<Engine>,
    screen: Screen,
    theme: String,
    /// Tema cujas fontes já estão carregadas.
    fonts: String,
    clips: Vec<Clip>,
    loaded: Instant,
    error: Option<String>,
    settings: Option<Settings>,
    library: Option<ClipsView>,
    thumbs: Thumbs,
    submenu: bool,
    /// A janela está em tela cheia (player ampliado).
    fullscreen: bool,
    /// Barra lateral recolhida pelo usuário (só ícones), mesmo com a janela larga.
    collapsed: bool,
    prints: Option<Prints>,
    train: Option<TrainTab>,
    guide: crate::guide::GuideState,
    /// Tela mostrada no quadro anterior e quando mudou (para o fade da troca).
    shown: Screen,
    switched: Instant,
}

impl App {
    fn home(&mut self, ui: &mut egui::Ui, p: Palette) {
        let config = self.engine.config();
        if let Some(exe) = clutch_core::capture::detect::candidate() {
            look::card(ui, p, 12, |ui| {
                ui.horizontal(|ui| {
                    ui.label(format!("Programa em tela cheia: {exe}. É um jogo?"));
                    if ui.add(look::primary(p, "É um jogo")).clicked() {
                        self.error = self.engine.answer_game(&exe, Some(true)).err().map(|e| e.join(" "));
                    }
                    if ui.button("Não é").clicked() {
                        self.error = self.engine.answer_game(&exe, Some(false)).err().map(|e| e.join(" "));
                    }
                });
            });
        }
        let game = self.engine.current_game().map(clutch_core::overlay::game_label).unwrap_or("Nenhum");
        let audio = self.engine.sources().into_iter().find(|s| s["id"] == "audio").and_then(|s| s["status"].as_str().map(String::from)).unwrap_or_else(|| "Parado".into());
        let key = if config.manual_enabled { clutch_core::overlay::key_name(config.hotkey_vk) } else { "Desligado".into() };
        ui.add_space(14.0);
        ui.label(look::strong("Status"));
        // Cartões em linhas feitas à mão: o egui não quebra linha com cartões dentro.
        let status = [("Jogo detectado", game.to_string()), ("Áudio dos clips", audio), ("Clip manual", key)];
        let per_row = ((ui.available_width() / 200.0) as usize).max(1);
        for row in status.chunks(per_row) {
            ui.horizontal_top(|ui| {
                for (title, value) in row {
                    look::card(ui, p, 10, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(166.0);
                            ui.label(RichText::new(*title).small().color(p.muted));
                            ui.label(look::strong(value));
                        });
                    });
                }
            });
        }
        ui.horizontal(|ui| {
            if ui.button("Salvar clip agora").clicked() {
                self.engine.clip_now();
            }
            if let Some(open) = self.engine.manual_match() {
                if ui.button(if open { "Encerrar partida" } else { "Iniciar partida" }).clicked() {
                    self.engine.toggle_match();
                }
                if config.match_hotkey_vk != 0 {
                    let key = clutch_core::overlay::key_name(config.match_hotkey_vk);
                    let state = if open { "Partida aberta" } else { "Sem partida" };
                    ui.label(RichText::new(format!("{state} · {key} marca início e fim")).color(p.muted));
                }
            }
        });
        ui.add_space(10.0);
        let mut c = self.engine.config();
        let before = (c.auto_enabled, c.triggers.cs2.enabled, c.triggers.lol.enabled, c.triggers.pubg.enabled);
        ui.label(look::strong("Clips automáticos"));
        ui.horizontal_wrapped(|ui| {
            look::switch(ui, p, &mut c.auto_enabled, "Clips automáticos");
            ui.add_enabled_ui(c.auto_enabled, |ui| {
                for (name, flag) in [("CS2", &mut c.triggers.cs2.enabled), ("LoL", &mut c.triggers.lol.enabled), ("PUBG", &mut c.triggers.pubg.enabled)] {
                    ui.checkbox(flag, name);
                }
            });
        });
        if before != (c.auto_enabled, c.triggers.cs2.enabled, c.triggers.lol.enabled, c.triggers.pubg.enabled) {
            self.error = self.engine.set_config(c).err().map(|e| e.join(" "));
        }
        ui.add_space(18.0);
        ui.label(look::strong("Últimos clips"));
        if self.clips.is_empty() {
            ui.label(RichText::new("Nenhum clip ainda. Abra um jogo e aperte a tecla de clip.").color(p.muted));
        }
        let mut play = None;
        let per_row = ((ui.available_width() / 214.0) as usize).max(1);
        // Os cartões dividem a largura toda da linha (a miniatura cresce junto, até um teto).
        let cell = ((ui.available_width() + 8.0) / per_row as f32 - 8.0 - 24.0).clamp(160.0, 300.0);
        let shown: Vec<&Clip> = self.clips.iter().take(8).collect();
        for row in shown.chunks(per_row) {
          ui.horizontal_top(|ui| {
            for clip in row {
                let thumb = self.thumbs.get(ui.ctx(), &clip.path).cloned();
                let response = look::card(ui, p, 10, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(cell);
                        let size = egui::vec2(cell, (cell * 9.0 / 16.0).round());
                        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                        ui.painter().rect_filled(rect, look::control_radius(), p.surface2);
                        if let Some(t) = &thumb {
                            look::thumb(ui.painter(), rect, t);
                        }
                        ui.label(look::strong(&clip.name));
                        ui.label(RichText::new(&clip.detail).small().color(p.muted));
                    });
                    ui.min_rect()
                });
                let card = ui.interact(response.expand(10.0), ui.scope_id().with(&clip.path), egui::Sense::click());
                let glow = ui.ctx().animate_bool(card.id, card.hovered());
                if glow > 0.0 {
                    ui.painter().rect_stroke(response.expand(10.0), look::card_radius(), egui::Stroke::new(2.0, p.accent.gamma_multiply(glow)), egui::StrokeKind::Inside);
                }
                if card.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    play = Some(clip.path.clone());
                }
            }
          });
        }
        if let Some(path) = play {
            // Assiste dentro do app; na Biblioteca há o botão para o player do Windows.
            self.screen = Screen::Library;
            let engine = self.engine.clone();
            self.library.get_or_insert_with(|| ClipsView::new(&engine)).watch(ui.ctx(), &engine, &path);
        }
    }

    /// Barra estreita: só os ícones, com o nome na dica.
    fn sidebar_icons(&mut self, ui: &mut egui::Ui, p: Palette) {
        look::logo(ui, p, 40.0);
        // Só dá para expandir se a janela tem largura; estreita, a barra fica em ícones.
        if !look::narrow(ui) && look::chevron_button(ui, p, false, "Expandir a barra lateral") {
            self.collapsed = false;
        }
        ui.add_space(10.0);
        for (screen, glyph, name) in [(Screen::Home, Some(Icon::Home), "Início"), (Screen::Library, Some(Icon::Library), "Biblioteca"), (Screen::Train, Some(Icon::Target), "Treino"), (Screen::Settings, Some(Icon::Settings), "Configurações"), (Screen::Guide, None, "Guia de uso")] {
            if look::nav_icon(ui, p, glyph, name, self.screen == screen) {
                self.screen = screen;
            }
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
            if let Some(t) = look::theme_button(ui, p, &self.theme) {
                self.set_theme(t);
            }
            if look::animation_button(ui, p, self.engine.config().animations) {
                self.toggle_animations();
            }
            let game = self.engine.current_game();
            let (rect, response) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
            ui.painter().circle_filled(rect.center(), 6.0, if game.is_some() { p.accent } else { p.muted });
            response.on_hover_text(game.map_or("Aguardando um jogo".to_string(), |g| format!("{} detectado", clutch_core::overlay::game_label(g))));
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, p: Palette, icons: bool) {
        if icons {
            return self.sidebar_icons(ui, p);
        }
        ui.horizontal(|ui| {
            look::logo(ui, p, 42.0);
            ui.label(RichText::new("Clutch Replay").font(look::bold(17.0)));
        });
        ui.horizontal(|ui| {
            egui::Frame::new().fill(p.surface2).corner_radius(look::control_radius()).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
                ui.label(RichText::new(concat!("v", env!("CARGO_PKG_VERSION"))).small().color(p.muted));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if look::chevron_button(ui, p, true, "Recolher a barra lateral") {
                    self.collapsed = true;
                }
            });
        });
        ui.add_space(10.0);
        if look::nav_item(ui, p, Some(Icon::Home), "Início", self.screen == Screen::Home) {
            self.screen = Screen::Home;
        }
        if look::nav_item(ui, p, Some(Icon::Library), "Biblioteca", self.screen == Screen::Library) {
            self.screen = Screen::Library;
        }
        if look::nav_item(ui, p, Some(Icon::Target), "Treino", self.screen == Screen::Train) {
            self.screen = Screen::Train;
        }
        ui.horizontal(|ui| {
            ui.allocate_ui(egui::vec2(ui.available_width() - 36.0, 38.0), |ui| {
                if look::nav_item(ui, p, Some(Icon::Settings), "Configurações", self.screen == Screen::Settings) {
                    self.screen = Screen::Settings;
                }
            });
            let (rect, response) = ui.allocate_exact_size(egui::vec2(28.0, 38.0), egui::Sense::click());
            let c = rect.center();
            let points = if self.submenu { [(-5.0, -2.0), (5.0, -2.0), (0.0, 4.0)] } else { [(-2.0, -5.0), (4.0, 0.0), (-2.0, 5.0)] };
            ui.painter().add(egui::Shape::convex_polygon(points.map(|(x, y)| c + egui::vec2(x, y)).to_vec(), p.text, egui::Stroke::NONE));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Mostrar ou recolher as seções"));
            if response.on_hover_text("Mostrar ou recolher as seções").clicked() {
                self.submenu = !self.submenu;
            }
        });
        let height = (ui.available_height() - 150.0).max(60.0);
        egui::ScrollArea::vertical().id_salt("menu").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            if self.submenu {
                ui.indent("secoes", |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    let current = (self.screen == Screen::Settings).then(|| self.settings.as_ref().map_or(0, Settings::current));
                    for (i, name) in crate::settings::SECTIONS.iter().enumerate() {
                        if look::sub_item(ui, p, name, current == Some(i)) {
                            self.screen = Screen::Settings;
                            let engine = self.engine.clone();
                            self.settings.get_or_insert_with(|| Settings::new(&engine)).go_to(i);
                        }
                    }
                });
            }
            if look::nav_item(ui, p, None, "?  Guia de uso", self.screen == Screen::Guide) {
                self.screen = Screen::Guide;
            }
        });
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            let status = self.engine.current_game().map_or("Aguardando um jogo".to_string(), |g| format!("{} detectado", clutch_core::overlay::game_label(g)));
            let mut chosen = None;
            ui.horizontal(|ui| {
                chosen = look::theme_button(ui, p, &self.theme);
                if look::animation_button(ui, p, self.engine.config().animations) {
                    self.toggle_animations();
                }
                egui::Frame::new().fill(p.surface2).corner_radius(look::control_radius()).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(look::strong(format!("●  {status}")));
                });
            });
            if let Some(t) = chosen {
                self.set_theme(t);
            }
        });
    }

    fn toggle_animations(&mut self) {
        let mut c = self.engine.config();
        c.animations = !c.animations;
        self.error = self.engine.set_config(c).err().map(|e| e.join(" "));
    }

    /// Troca o tema na hora e guarda na configuração.
    fn set_theme(&mut self, theme: &str) {
        self.theme = theme.to_string();
        let mut c = self.engine.config();
        c.theme = theme.to_string();
        self.error = self.engine.set_config(c).err().map(|e| e.join(" "));
    }
}

impl App {
    /// Um passo por vez: põe a tela, espera ela assentar, pede os pixels, salva o PNG e segue.
    fn drive_prints(&mut self, ctx: &egui::Context) {
        let Some(mut pr) = self.prints.take() else { return };
        let Some(step) = pr.steps.get(pr.at) else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        };
        if pr.frames == 0 {
            self.screen = step.screen;
            if let Some(i) = step.section {
                let engine = self.engine.clone();
                self.settings.get_or_insert_with(|| Settings::new(&engine)).go_to(i);
            }
            if let Some(t) = step.theme {
                self.theme = t.to_string();
            } else if step.screen != Screen::Settings {
                self.theme = self.engine.config().theme;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(step.size[0], step.size[1])));
        }
        pr.frames += 1;
        ctx.request_repaint();
        // Miniaturas e a janela precisam de uns quadros para assentar.
        if !pr.asked && pr.frames >= 120 {
            pr.asked = true;
            let (path, done) = (pr.dir.join(format!("{}.png", step.name)), pr.done.clone());
            let _ = std::fs::create_dir_all(&pr.dir);
            ctx.request_screenshot(move |image| {
                if let Some(png) = image::RgbaImage::from_raw(image.width() as u32, image.height() as u32, image.as_raw().to_vec()) {
                    let _ = png.save(path);
                }
                done.store(true, std::sync::atomic::Ordering::SeqCst);
            });
        }
        if pr.asked && pr.done.swap(false, std::sync::atomic::Ordering::SeqCst) {
            pr.at += 1;
            (pr.frames, pr.asked) = (0, false);
        }
        self.prints = Some(pr);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.loaded.elapsed() > Duration::from_secs(10) {
            self.clips = latest_clips(&self.engine);
            self.loaded = Instant::now();
        }
        let animations = self.engine.config().animations && self.prints.is_none();
        look::apply(ui.ctx(), &self.theme, &mut self.fonts, animations);
        if self.screen != self.shown {
            (self.shown, self.switched) = (self.screen, Instant::now());
        }
        // Entrada da tela nova: surge e sobe uns pontos em 0,18 s. Desligado, aparece direto.
        let fade = if animations { (self.switched.elapsed().as_secs_f32() / 0.18).min(1.0) } else { 1.0 };
        if fade < 1.0 {
            ui.ctx().request_repaint();
        }
        self.drive_prints(ui.ctx());
        let p = look::palette(&self.theme);
        // As fontes novas só valem no quadro seguinte.
        // O estado do jogo muda sem clique: redesenha uma vez por segundo.
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        if self.screen != Screen::Library {
            if let Some(library) = &mut self.library {
                library.stop();
            }
        }
        let zoomed = self.library.as_ref().is_some_and(|l| self.screen == Screen::Library && l.zoomed());
        if zoomed != self.fullscreen {
            self.fullscreen = zoomed;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Fullscreen(zoomed));
        }
        if !zoomed {
        // A barra desliza entre os dois tamanhos; no meio do caminho mostra só os ícones.
        let target = if look::narrow(ui) || self.collapsed { 64.0 } else { 230.0 };
        let time = ui.style().animation_time * 1.5;
        let width = ui.ctx().animate_value_with_time(egui::Id::unique("barra"), target, time);
        let icons = width < 150.0;
        egui::Panel::left("nav").exact_size(width).frame(egui::Frame::new().fill(p.surface).inner_margin(if icons { 8 } else { 12 })).show(ui, |ui| self.sidebar(ui, p, icons));
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg)).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(if look::narrow(ui) { 12 } else { 28 }, 12)).show(ui, |ui| {
                ui.set_opacity(fade * fade * (3.0 - 2.0 * fade));
                ui.add_space((1.0 - fade) * 10.0);
                if let Some(e) = &self.error {
                    ui.colored_label(p.accent, e);
                }
                let engine = self.engine.clone();
                match self.screen {
                    Screen::Home => {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.home(ui, p));
                    }
                    // Criadas só quando abertas: listar microfones e ler a biblioteca custa um pouco.
                    Screen::Settings => {
                        self.settings.get_or_insert_with(|| Settings::new(&engine)).show(ui, &engine, p);
                        if self.prints.is_none() {
                            self.theme = engine.config().theme;
                        }
                    }
                    Screen::Library => self.library.get_or_insert_with(|| ClipsView::new(&engine)).show(ui, &engine, p, &mut self.thumbs),
                    Screen::Train => self.train.get_or_insert_with(TrainTab::default).show(ui, &engine, p),
                    Screen::Guide => {
                        let mut goto = None;
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| goto = crate::guide::show(ui, p, &mut self.guide));
                        if let Some(target) = goto {
                            use crate::guide::Goto;
                            match target {
                                Goto::Home => self.screen = Screen::Home,
                                Goto::Library => self.screen = Screen::Library,
                                Goto::Train => self.screen = Screen::Train,
                                Goto::Settings(i) => {
                                    self.screen = Screen::Settings;
                                    self.settings.get_or_insert_with(|| Settings::new(&engine)).go_to(i);
                                }
                            }
                        }
                    }
                }
            });
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        *CTX.lock().unwrap() = None;
    }
}

/// A imagem de 32 px do .ico, convertida de BMP (BGRA, de baixo para cima) para RGBA.
fn icon() -> egui::IconData {
    let at = |o: usize| u32::from_le_bytes(ICO[o..o + 4].try_into().unwrap()) as usize;
    let pixels = &ICO[at(6 + 16 + 12) + 40..][..32 * 32 * 4];
    let rgba = pixels.chunks_exact(32 * 4).rev().flat_map(|row| row.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]])).collect();
    egui::IconData { rgba, width: 32, height: 32 }
}

fn run_window(engine: Arc<Engine>) -> eframe::Result {
    // CLUTCH_JANELA=LARGURAxALTURA abre num tamanho dado (para conferir o layout em telas pequenas).
    let size = std::env::var("CLUTCH_JANELA").ok().and_then(|s| s.split_once('x').and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]))).unwrap_or([1180.0, 780.0]);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size(size).with_min_inner_size([700.0, 480.0]).with_icon(icon()),
        // A thread principal é da bandeja: o laço da janela roda nesta.
        event_loop_builder: Some(Box::new(|builder| {
            #[cfg(windows)]
            {
                use winit::platform::windows::EventLoopBuilderExtWindows;
                builder.with_any_thread(true);
            }
        })),
        ..Default::default()
    };
    eframe::run_native(
        "Clutch Replay",
        options,
        Box::new(move |cc| {
            *CTX.lock().unwrap() = Some(cc.egui_ctx.clone());
            let theme = engine.config().theme;
            let mut fonts = String::new();
            // Antes do primeiro quadro, para a fonte "negrito" já existir.
            look::apply(&cc.egui_ctx, &theme, &mut fonts, true);
            let clips = latest_clips(&engine);
            let thumbs = Thumbs::new(&cc.egui_ctx);
            Ok(Box::new(App { engine, screen: Screen::Home, theme, fonts, clips, loaded: Instant::now(), error: None, settings: None, library: None, thumbs, submenu: true, fullscreen: false, collapsed: false, prints: std::env::var_os("CLUTCH_PRINTS").map(|d| Prints::new(d.into())), train: None, guide: Default::default(), shown: Screen::Home, switched: Instant::now() }))
        }),
    )
}

/// Abre a janela, ou traz a que já está aberta para a frente.
pub fn show(engine: &Arc<Engine>) {
    if let Some(ctx) = CTX.lock().unwrap().as_ref() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        return;
    }
    let tx = OPEN.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        let engine = engine.clone();
        // O laço de eventos só pode nascer uma vez: a mesma thread abre a janela sempre.
        thread::spawn(move || {
            while rx.recv().is_ok() {
                let result = run_window(engine.clone());
                *CTX.lock().unwrap() = None;
                match result {
                    Err(e) => clutch_core::clog!("[janela] não consegui abrir: {e}"),
                    // Com jogo aberto não reinicia: o buffer seria perdido.
                    Ok(()) if engine.current_game().is_none() => {
                        RESTART.store(true, SeqCst);
                        engine.shutdown();
                    }
                    Ok(()) => {}
                }
                // Pedidos repetidos enquanto a janela abria não reabrem depois de fechar.
                while rx.try_recv().is_ok() {}
            }
        });
        tx
    });
    let _ = tx.send(());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_icon_is_32px_rgba() {
        assert_eq!(icon().rgba.len(), 32 * 32 * 4);
    }
}
