//! Visual da janela, igual ao da 0.3.8: cores e fontes de cada tema, fundo, ícones e componentes.
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, FontData, FontFamily, FontId, Rect, RichText, Sense, Stroke, StrokeKind};
use std::sync::Arc;

/// As cores vêm de um arquivo só, com uma linha por tema.
const CSS: &str = include_str!("themes.css");

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub surface2: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
}

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

// Formato do tema atual (cantos e espessura da borda), lido pelos componentes.
static CARD_RADIUS: AtomicU8 = AtomicU8::new(10);
static CONTROL_RADIUS: AtomicU8 = AtomicU8::new(8);
static STROKE_TENTHS: AtomicU8 = AtomicU8::new(10);

/// Canto dos cartões.
pub fn card_radius() -> u8 {
    CARD_RADIUS.load(Relaxed)
}

/// Canto dos botões, campos e itens de menu.
pub fn control_radius() -> u8 {
    CONTROL_RADIUS.load(Relaxed)
}

/// Espessura das bordas, em pontos.
pub fn stroke_width() -> f32 {
    f32::from(STROKE_TENTHS.load(Relaxed)) / 10.0
}

/// (canto do cartão, canto do controle, borda em décimos de ponto). O Rack de áudio é a referência:
/// cantos redondos e borda fina. Os temas técnicos ficam mais retos e o brutalista, seco e grosso.
fn shape(theme: &str) -> (u8, u8, u8) {
    match base(theme) {
        "brutalista" => (4, 3, 20),
        "lcd" | "prancha" | "instrumentacao" | "cartao-perfurado" => (6, 4, 15),
        _ => (10, 8, 10),
    }
}

/// Janela estreita: a barra lateral vira só ícones e as telas se empilham.
pub fn narrow(ui: &egui::Ui) -> bool {
    ui.ctx().content_rect().width() < 820.0
}

fn luminance(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// A borda precisa aparecer: se ficar fraca contra o cartão, ganha um pouco da cor do texto.
fn visible_line(line: Color32, surface: Color32, text: Color32) -> Color32 {
    (0..=20).map(|i| line.lerp_to_gamma(text, i as f32 * 0.05)).find(|c| contrast(*c, surface) >= 2.4).unwrap_or(text)
}

/// `#rgb` ou `#rrggbb` do valor `--nome` dentro de uma linha de tema.
fn color(block: &str, name: &str) -> Option<Color32> {
    let start = block.find(&format!("--{name}:#"))? + name.len() + 4;
    let hex: String = block[start..].chars().take_while(char::is_ascii_hexdigit).collect();
    let full: String = match hex.len() {
        3 => hex.chars().flat_map(|c| [c, c]).collect(),
        6 => hex,
        _ => return None,
    };
    let v = u32::from_str_radix(&full, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

fn find(theme: &str) -> Option<Palette> {
    let prefix = format!("html[data-theme={theme}]{{--bg:");
    let block = CSS.lines().find(|l| l.starts_with(&prefix))?;
    let c = |n| color(block, n);
    let (surface, text) = (c("surface")?, c("text")?);
    Some(Palette { bg: c("bg")?, surface, surface2: c("surface2")?, text, muted: c("muted")?, line: visible_line(c("line")?, surface, text), accent: c("accent")?, on_accent: c("on-accent")? })
}

pub fn palette(theme: &str) -> Palette {
    find(theme).or_else(|| find("carta-registro")).expect("o tema padrão existe no arquivo")
}

fn base(theme: &str) -> &str {
    theme.trim_end_matches("-escuro")
}

pub fn theme_name(theme: &str) -> String {
    let name = match base(theme) {
        "instrumentacao" => "Instrumentação",
        "carta-registro" => "Carta de registro",
        "avionica" => "Aviônica",
        "rack-audio" => "Rack de áudio",
        "cartao-perfurado" => "Cartão perfurado",
        "suico" => "Suíço",
        "brutalista" => "Brutalista",
        "carta-nautica" => "Carta náutica",
        "lcd" => "LCD portátil",
        "prancha" => "Prancha de engenharia",
        other => other,
    };
    if theme.ends_with("-escuro") { format!("{name} (escuro)") } else { name.to_string() }
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("negrito".into()))
}

pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).font(bold(14.0))
}

/// Fontes do Windows equivalentes às de cada tema (normal, negrito).
fn font_files(theme: &str) -> (&'static str, &'static str) {
    match base(theme) {
        "carta-nautica" => ("pala.ttf", "palab.ttf"),
        "carta-registro" | "cartao-perfurado" | "lcd" => ("cour.ttf", "courbd.ttf"),
        "avionica" => ("bahnschrift.ttf", "bahnschrift.ttf"),
        "instrumentacao" => ("ARIALN.TTF", "ARIALNB.TTF"),
        "prancha" => ("consola.ttf", "consolab.ttf"),
        _ => ("arial.ttf", "arialbd.ttf"),
    }
}

fn install_fonts(ctx: &egui::Context, theme: &str) {
    let mut fonts = egui::FontDefinitions::default();
    let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_default().join("Fonts");
    let (regular, heavy) = font_files(theme);
    // A família "negrito" sempre existe, mesmo se a fonte do Windows faltar.
    let mut bold_chain = fonts.families[&FontFamily::Proportional].clone();
    for (key, file, strong) in [("tema", regular, false), ("tema-negrito", heavy, true)] {
        let Ok(bytes) = std::fs::read(dir.join(file)) else { continue };
        fonts.font_data.insert(key.into(), Arc::new(FontData::from_owned(bytes)));
        if strong {
            bold_chain.insert(0, key.into());
        } else {
            fonts.families.entry(FontFamily::Proportional).or_default().insert(0, key.into());
        }
    }
    fonts.families.insert(FontFamily::Name("negrito".into()), bold_chain);
    ctx.set_fonts(fonts);
}

/// Aplica cores, cantos e (quando o tema muda) as fontes.
pub fn apply(ctx: &egui::Context, theme: &str, fonts: &mut String) {
    if fonts != theme {
        install_fonts(ctx, theme);
        *fonts = theme.to_string();
    }
    let p = palette(theme);
    let (card, control, stroke) = shape(theme);
    CARD_RADIUS.store(card, Relaxed);
    CONTROL_RADIUS.store(control, Relaxed);
    STROKE_TENTHS.store(stroke, Relaxed);
    // Pela luminância, não pela soma dos canais: o fundo verde do LCD é claro, e tratá-lo como escuro
    // deixava a marca das caixas de seleção quase invisível.
    let dark = luminance(p.bg) < 0.18;
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.window_stroke = Stroke::new(stroke_width(), p.line);
    v.window_corner_radius = CornerRadius::same(card);
    v.menu_corner_radius = CornerRadius::same(control);
    v.handle_shape = egui::style::HandleShape::Circle;
    v.extreme_bg_color = p.surface2;
    v.override_text_color = Some(p.text);
    v.selection.bg_fill = p.accent;
    v.selection.stroke.color = p.on_accent;
    v.hyperlink_color = p.accent;
    v.slider_trailing_fill = true;
    v.widgets.noninteractive.bg_stroke = Stroke::new(stroke_width(), p.line);
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.bg_fill = p.surface2;
        w.weak_bg_fill = p.surface2;
        w.corner_radius = CornerRadius::same(control);
        w.bg_stroke = Stroke::new(stroke_width(), p.line);
    }
    // Marcas, setas e ícones dos controles na cor do texto do tema, em qualquer estado.
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.fg_stroke = Stroke::new(1.5, p.text);
    }
    v.widgets.hovered.bg_stroke = Stroke::new(stroke_width(), p.accent);
    v.widgets.active.bg_stroke = Stroke::new(stroke_width() + 0.5, p.accent);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.button_padding = vec2(12.0, 7.0);
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.slider_width = 260.0;
        for (style, size) in [(egui::TextStyle::Body, 14.0), (egui::TextStyle::Button, 14.0), (egui::TextStyle::Small, 12.0), (egui::TextStyle::Heading, 18.0)] {
            if let Some(font) = s.text_styles.get_mut(&style) {
                font.size = size;
            }
        }
    });
}

/// Textura de fundo dos temas de carta: arcos (náutica) ou grade (registro e prancha).
pub fn background(painter: &egui::Painter, rect: Rect, theme: &str) {
    let p = palette(theme);
    let faint = Stroke::new(1.0, p.line.gamma_multiply(0.28));
    match base(theme) {
        "carta-nautica" => {
            let center = pos2(rect.right(), rect.top());
            let reach = rect.size().length();
            let mut r = 31.0;
            while r < reach {
                painter.circle_stroke(center, r, faint);
                r += 31.0;
            }
        }
        "carta-registro" | "prancha" => {
            let mut x = rect.left();
            while x < rect.right() {
                painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], faint);
                x += 22.0;
            }
            let mut y = rect.top();
            while y < rect.bottom() {
                painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], faint);
                y += 22.0;
            }
        }
        _ => {}
    }
}

#[derive(Clone, Copy)]
pub enum Icon {
    Brand,
    Home,
    Library,
    Settings,
    Target,
    Plus,
}

type Lines = &'static [&'static [(f32, f32)]];

/// Desenhos numa grade de 24, como os ícones SVG da versão anterior: (linhas, círculos).
fn strokes(icon: Icon) -> (Lines, &'static [(f32, f32, f32)]) {
    match icon {
        Icon::Brand => (&[&[(15.0, 6.0), (15.0, 18.0)], &[(16.5, 12.5), (21.0, 18.0)]], &[]),
        Icon::Home => (&[&[(3.0, 11.0), (12.0, 3.0), (21.0, 11.0)], &[(5.0, 10.0), (5.0, 20.0), (19.0, 20.0), (19.0, 10.0)]], &[]),
        Icon::Library => (&[&[(3.0, 5.0), (21.0, 5.0), (21.0, 19.0), (3.0, 19.0), (3.0, 5.0)], &[(10.0, 9.0), (15.0, 12.0), (10.0, 15.0), (10.0, 9.0)]], &[]),
        Icon::Settings => (&[&[(4.0, 7.0), (14.0, 7.0)], &[(18.0, 7.0), (20.0, 7.0)], &[(4.0, 17.0), (6.0, 17.0)], &[(10.0, 17.0), (20.0, 17.0)]], &[(16.0, 7.0, 2.0), (8.0, 17.0, 2.0)]),
        Icon::Target => (&[&[(12.0, 2.0), (12.0, 8.0)], &[(12.0, 16.0), (12.0, 22.0)], &[(2.0, 12.0), (8.0, 12.0)], &[(16.0, 12.0), (22.0, 12.0)]], &[(12.0, 12.0, 7.0)]),
        Icon::Plus => (&[&[(12.0, 5.0), (12.0, 19.0)], &[(5.0, 12.0), (19.0, 12.0)]], &[]),
    }
}

pub fn icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let at = |(x, y): (f32, f32)| rect.min + vec2(x, y) * (rect.width() / 24.0);
    let stroke = Stroke::new((rect.width() / 24.0 * if matches!(icon, Icon::Brand) { 2.2 } else { 1.7 }).max(1.0), color);
    if matches!(icon, Icon::Brand) {
        for t in [[(7.0, 6.5), (1.5, 12.0), (7.0, 17.5)], [(12.0, 6.5), (6.5, 12.0), (12.0, 17.5)], [(15.0, 6.0), (22.5, 9.5), (15.0, 13.0)]] {
            painter.add(egui::Shape::convex_polygon(t.map(at).to_vec(), color, Stroke::NONE));
        }
    }
    let (lines, circles) = strokes(icon);
    for line in lines {
        painter.add(egui::Shape::line(line.iter().map(|&p| at(p)).collect(), stroke));
    }
    for &(x, y, r) in circles {
        painter.circle_stroke(at((x, y)), r * rect.width() / 24.0, stroke);
    }
}

/// Miniatura inteira dentro de `rect`, sem esticar: o vídeo que não é 16:9 (jogo em janela 4:3, por
/// exemplo) fica centralizado com faixas pretas dos lados.
pub fn thumb(painter: &egui::Painter, rect: Rect, texture: &egui::TextureHandle) {
    let radius = CornerRadius::same(control_radius());
    painter.rect_filled(rect, radius, Color32::BLACK);
    let [w, h] = texture.resolution();
    let scale = (rect.width() / w.max(1) as f32).min(rect.height() / h.max(1) as f32);
    let shown = Rect::from_center_size(rect.center(), vec2(w as f32, h as f32) * scale);
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    // Os cantos redondos só valem quando a imagem ocupa o quadro todo.
    let radius = if (shown.width() - rect.width()).abs() < 1.0 && (shown.height() - rect.height()).abs() < 1.0 { radius } else { CornerRadius::ZERO };
    painter.add(egui::epaint::RectShape::filled(shown, radius, Color32::WHITE).with_texture(texture.id(), uv));
}

/// Estrela de cinco pontas, cheia ou só o contorno (desenhada: as fontes dos temas variam).
pub fn star(painter: &egui::Painter, center: egui::Pos2, radius: f32, color: Color32, filled: bool) {
    let points: Vec<egui::Pos2> = (0..10)
        .map(|i| {
            let angle = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);
            center + vec2(angle.cos(), angle.sin()) * if i % 2 == 0 { radius } else { radius * 0.45 }
        })
        .collect();
    if filled {
        for i in 0..10 {
            painter.add(egui::Shape::convex_polygon(vec![center, points[i], points[(i + 1) % 10]], color, Stroke::NONE));
        }
    } else {
        painter.add(egui::Shape::closed_line(points, Stroke::new(1.5, color)));
    }
}

/// Quadrado na cor de destaque com a marca do app.
pub fn logo(ui: &mut egui::Ui, p: Palette, size: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(control_radius()), p.accent);
    icon(ui.painter(), rect.shrink(size * 0.1), Icon::Brand, p.on_accent);
}

/// Item da barra lateral: ícone, nome e destaque quando é a tela atual.
pub fn nav_item(ui: &mut egui::Ui, p: Palette, glyph: Option<Icon>, label: &str, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let color = if on { p.on_accent } else { p.text };
    if on {
        ui.painter().rect_filled(rect, CornerRadius::same(control_radius()), p.accent);
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, CornerRadius::same(control_radius()), p.surface2);
    }
    let mut x = rect.left() + 12.0;
    if let Some(glyph) = glyph {
        icon(ui.painter(), Rect::from_min_size(pos2(x, rect.center().y - 9.0), vec2(18.0, 18.0)), glyph, color);
        x += 28.0;
    }
    let font = if on { bold(14.0) } else { FontId::proportional(14.0) };
    ui.painter().text(pos2(x, rect.center().y), Align2::LEFT_CENTER, label, font, color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response.clicked()
}

/// Item da barra estreita: só o ícone (ou "?" para o guia), com o nome na dica.
pub fn nav_icon(ui: &mut egui::Ui, p: Palette, glyph: Option<Icon>, label: &str, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let color = if on { p.on_accent } else { p.text };
    if on {
        ui.painter().rect_filled(rect, CornerRadius::same(control_radius()), p.accent);
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, CornerRadius::same(control_radius()), p.surface2);
    }
    match glyph {
        Some(glyph) => icon(ui.painter(), Rect::from_center_size(rect.center(), vec2(20.0, 20.0)), glyph, color),
        None => {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "?", bold(16.0), color);
        }
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response.on_hover_text(label).clicked()
}

/// Botão quadrado com uma seta (para a esquerda ou a direita), desenhada para não depender da fonte.
pub fn chevron_button(ui: &mut egui::Ui, p: Palette, left: bool, tip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, CornerRadius::same(control_radius()), p.surface2);
    }
    let d = if left { -1.0 } else { 1.0 };
    let c = rect.center();
    let line = Stroke::new(2.0, p.text);
    ui.painter().add(egui::Shape::line(vec![c + vec2(-3.0 * d, -6.0), c + vec2(3.0 * d, 0.0), c + vec2(-3.0 * d, 6.0)], line));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    response.on_hover_text(tip).clicked()
}

/// Item recuado do submenu, com a barra de destaque no atual.
pub fn sub_item(ui: &mut egui::Ui, p: Palette, label: &str, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 27.0), Sense::click());
    if on {
        ui.painter().rect_filled(rect, CornerRadius::same(control_radius()), p.surface2);
        ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), CornerRadius::same(2), p.accent);
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, CornerRadius::same(control_radius()), p.surface2);
    }
    let font = if on { bold(13.0) } else { FontId::proportional(13.0) };
    ui.painter().text(pos2(rect.left() + 10.0, rect.center().y), Align2::LEFT_CENTER, label, font, p.text);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    response.clicked()
}

pub fn card<R>(ui: &mut egui::Ui, p: Palette, margin: i8, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new().fill(p.surface).stroke(Stroke::new(stroke_width(), p.line)).corner_radius(card_radius()).inner_margin(margin).show(ui, add).inner
}

pub fn heading(ui: &mut egui::Ui, p: Palette, glyph: Icon, title: &str) -> egui::Response {
    ui.add_space(14.0);
    let response = ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
        icon(ui.painter(), rect, glyph, p.text);
        ui.label(RichText::new(title).font(bold(15.0)));
    });
    ui.add_space(4.0);
    response.response
}

/// Separador acima do bloco que vai começar; o primeiro do cartão não precisa.
pub fn divider(ui: &egui::Ui, p: Palette) {
    let top = ui.cursor().top();
    if top > ui.max_rect().top() + 1.0 {
        ui.painter().hline(ui.max_rect().x_range(), top - ui.spacing().item_spacing.y / 2.0, Stroke::new(1.0, p.line));
    }
}

/// Linha de duas colunas: nome e explicação à esquerda, controle à direita.
pub fn row(ui: &mut egui::Ui, p: Palette, label: &str, note: &str, control: impl FnOnce(&mut egui::Ui)) {
    let width = ui.available_width();
    divider(ui, p);
    // Pouca largura: o nome em cima e o controle embaixo, os dois com a largura toda.
    if width < 560.0 {
        ui.vertical(|ui| {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.vertical(|ui| {
                    ui.label(label);
                    if !note.is_empty() {
                        ui.label(RichText::new(note).small().color(p.muted));
                    }
                });
            });
            ui.horizontal_wrapped(|ui| {
                ui.add_space(16.0);
                control(ui);
            });
            ui.add_space(10.0);
        });
        return;
    }
    ui.horizontal(|ui| {
        // As duas colunas somam a largura toda: o espaço automático entre itens empurraria o cartão para fora.
        let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, 0.0);
        ui.add_space(16.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.set_width(width * 0.5 - 32.0);
            ui.add_space(12.0);
            ui.label(label);
            if !note.is_empty() {
                ui.label(RichText::new(note).small().color(p.muted));
            }
            ui.add_space(12.0);
        });
        ui.add_space(16.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.set_width(width * 0.5 - 24.0);
            ui.add_space(12.0);
            ui.horizontal_wrapped(control);
            ui.add_space(8.0);
        });
    });
}

/// Bloco de linha inteira dentro do cartão.
pub fn wide(ui: &mut egui::Ui, p: Palette, add: impl FnOnce(&mut egui::Ui)) {
    divider(ui, p);
    egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

/// Liga/desliga com o estado escrito ao lado.
pub fn switch(ui: &mut egui::Ui, p: Palette, on: &mut bool, label: &str) {
    let (rect, mut response) = ui.allocate_exact_size(vec2(46.0, 26.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, *on, label));
    let how = ui.ctx().animate_bool(response.id, *on);
    let (fill, edge, knob) = if *on { (p.accent, p.accent, p.on_accent) } else { (p.surface, p.muted, p.muted) };
    ui.painter().rect(rect, CornerRadius::same(13), fill, Stroke::new(2.0, edge), StrokeKind::Inside);
    ui.painter().circle_filled(pos2(egui::lerp((rect.left() + 13.0)..=(rect.right() - 13.0), how), rect.center().y), 8.0, knob);
    ui.label(if *on { "Ativado" } else { "Desativado" });
}

/// Número com botões − e +, como os campos da 0.3.8.
pub fn stepper<N: egui::emath::Numeric>(ui: &mut egui::Ui, value: &mut N, min: N, max: N) {
    let step = |v: N, by: f64| N::from_f64((v.to_f64() + by).clamp(min.to_f64(), max.to_f64()));
    if ui.add(egui::Button::new("−").min_size(vec2(34.0, 34.0))).on_hover_text("Diminuir").clicked() {
        *value = step(*value, -1.0);
    }
    ui.add_sized([96.0, 34.0], egui::DragValue::new(value).range(min..=max));
    if ui.add(egui::Button::new("+").min_size(vec2(34.0, 34.0))).on_hover_text("Aumentar").clicked() {
        *value = step(*value, 1.0);
    }
}

/// Caixa com o valor e a barra ao lado.
pub fn slider<N: egui::emath::Numeric>(ui: &mut egui::Ui, value: &mut N, min: N, max: N, shown: &str) {
    egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(control_radius()).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_min_width(60.0);
        ui.label(shown);
    });
    // Cabe na coluna: em janela estreita a barra encolhe em vez de passar da borda.
    ui.spacing_mut().slider_width = (ui.available_width() - 20.0).clamp(80.0, 260.0);
    ui.add(egui::Slider::new(value, min..=max).show_value(false));
}

pub fn primary(p: Palette, text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).font(bold(14.0)).color(p.on_accent)).fill(p.accent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clutch_core::base::config::THEMES;

    #[test]
    fn every_theme_has_colors_and_a_readable_name() {
        for t in THEMES {
            assert!(find(t).is_some(), "tema sem cores: {t}");
            assert_ne!(theme_name(t), t, "tema sem nome: {t}");
            let p = palette(t);
            assert!(contrast(p.line, p.surface) >= 2.2, "borda quase invisível em {t}");
            assert!(contrast(p.text, p.bg) >= 6.0 && contrast(p.on_accent, p.accent) >= 4.5, "texto ilegível em {t}");
        }
        assert_eq!(theme_name("carta-nautica-escuro"), "Carta náutica (escuro)");
        assert_eq!(color("--bg:#fff;", "bg"), Some(Color32::WHITE));
    }
}
