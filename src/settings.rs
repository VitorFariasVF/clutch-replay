//! Configurações na janela nativa. Tudo é salvo quando você solta o controle ou sai do campo;
//! "Desfazer" volta a configuração anterior.
use crate::{
    autostart,
    look::{self, Icon, Palette},
    pick,
    pubg_view::PubgView,
    update,
};
use clutch_core::{
    base::{
        config::{self, Config},
        events::Game,
        health,
    },
    overlay::key_name,
    Engine,
};
use eframe::egui::{self, Align, RichText};
use std::{
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

pub const SECTIONS: [&str; 11] = ["Vídeo", "Memória e tempos", "Áudio", "Gatilhos e atalho", "Gatilho por voz", "Jogos", "Armazenamento", "Placa de vídeo", "Avisos visuais e sonoros", "Diagnóstico", "Sistema"];
const KINDS: [(&str, &str); 12] = [("kill", "Kill"), ("multikill", "Multikill"), ("assist", "Assistência"), ("death", "Morte"), ("objective", "Objetivo"), ("knockout", "Derrubou"), ("headshot", "Headshot"), ("knocked", "Foi derrubado"), ("first_blood", "First blood"), ("ace", "Ace"), ("victory", "Vitória"), ("defeat", "Derrota")];

#[derive(Clone, Copy)]
enum Confirm {
    ClearVoice,
    Quit,
    Install { game_open: bool },
    /// Apagar os clips marcados na limpeza (quantos).
    Cleanup,
}

/// Um clip na lista da limpeza assistida.
struct CleanRow {
    file: String,
    name: String,
    date: String,
    mb: f64,
    favorite: bool,
    on: bool,
}

/// Todos os clips da biblioteca, em linhas para marcar.
fn clean_rows(library: &serde_json::Value) -> Vec<CleanRow> {
    let mut rows = Vec::new();
    for day in library["days"].as_array().into_iter().flatten() {
        let date = day["date"].as_str().unwrap_or_default();
        let matches = day["matches"].as_array().into_iter().flatten().flat_map(|m| m["clips"].as_array().into_iter().flatten());
        for c in matches.chain(day["loose"].as_array().into_iter().flatten()) {
            let (Some(file), Some(name)) = (c["file"].as_str(), c["name"].as_str()) else { continue };
            rows.push(CleanRow { file: file.into(), name: name.into(), date: date.into(), mb: c["size_mb"].as_f64().unwrap_or(0.0), favorite: c["favorite"].as_bool().unwrap_or(false), on: false });
        }
    }
    rows
}

/// Resultado de um trabalho demorado, feito fora da thread da janela.
type Job = Arc<Mutex<Option<String>>>;

pub struct Settings {
    /// Seção no alto da tela (marcada no menu) e a que o menu pediu para mostrar.
    section: usize,
    jump: Option<usize>,
    search: String,
    draft: Config,
    saved: String,
    previous: Option<Config>,
    message: String,
    confirm: Option<Confirm>,
    job: Job,
    busy: bool,
    devices: Vec<(String, String)>,
    storage: Option<(Instant, u64)>,
    autostart: bool,
    folder: Arc<Mutex<Option<std::path::PathBuf>>>,
    pubg: PubgView,
    cleanup: Vec<CleanRow>,
    /// 0 = maiores primeiro, 1 = mais antigos primeiro.
    cleanup_sort: u8,
}

fn json(c: &Config) -> String {
    serde_json::to_string(c).unwrap_or_default()
}

/// Os modos prontos de áudio: (modo, jogo, sistema, microfone).
pub fn audio_preset(c: &Config) -> &'static str {
    let on = (c.audio.game.enabled, c.audio.system.enabled, c.audio.mic.enabled);
    match (c.audio.mode.as_str(), on) {
        ("none", _) => "Sem áudio",
        ("game", _) => "Só o jogo",
        ("mixer", (true, true, true)) => "Jogo, sistema e microfone",
        ("mixer", (true, false, true)) => "Jogo e microfone",
        ("mixer", (false, true, true)) => "Tudo do PC e microfone",
        _ => "Personalizado",
    }
}

pub fn set_audio_preset(c: &mut Config, name: &str) {
    let (mode, on) = match name {
        "Sem áudio" => ("none", None),
        "Só o jogo" => ("game", None),
        "Jogo, sistema e microfone" => ("mixer", Some((true, true, true))),
        "Jogo e microfone" => ("mixer", Some((true, false, true))),
        "Tudo do PC e microfone" => ("mixer", Some((false, true, true))),
        _ => ("mixer", None),
    };
    c.audio.mode = mode.into();
    if let Some((game, system, mic)) = on {
        (c.audio.game.enabled, c.audio.system.enabled, c.audio.mic.enabled) = (game, system, mic);
    }
}

fn choice<T: PartialEq + Clone>(ui: &mut egui::Ui, id: &str, value: &mut T, options: &[(T, String)]) {
    let selected = options.iter().find(|o| o.0 == *value).map(|o| o.1.clone()).unwrap_or_else(|| "(salvo, desconectado)".into());
    egui::ComboBox::from_id_salt(id).selected_text(selected).show_ui(ui, |ui| {
        for (v, name) in options {
            ui.selectable_value(value, v.clone(), name);
        }
    });
}

/// Sem maiúsculas nem acentos, para a busca.
fn plain(s: &str) -> String {
    s.to_lowercase().chars().map(|c| match c {
        'á' | 'à' | 'â' | 'ã' => 'a',
        'é' | 'ê' => 'e',
        'í' => 'i',
        'ó' | 'ô' | 'õ' => 'o',
        'ú' => 'u',
        'ç' => 'c',
        other => other,
    }).collect()
}

/// Palavras de cada seção, na ordem de SECTIONS, para a busca.
const WORDS: [&str; 11] = [
    "vídeo perfil resolução fps taxa de bits qualidade",
    "memória buffer ram segundos antes depois duração partida tempos",
    "áudio som volume microfone sistema jogo mistura qualidade",
    "gatilhos kill morte tecla atalho f8 f9 manual automático partida início fim clip longo marcador",
    "voz frase sensibilidade amostra treinar testar microfone",
    "jogos pasta cs2 integração pubg calibração adicionados",
    "armazenamento disco espaço limite pasta base",
    "placa de vídeo gpu encoder",
    "avisos tela canto tamanho opacidade som clip salvo voz retrô pixel estilo",
    "diagnóstico fontes registro log dados crus",
    "sistema atualização iniciar com o windows encerrar",
];

fn same(values: &[&str]) -> Vec<(String, String)> {
    values.iter().map(|v| (v.to_string(), v.to_string())).collect()
}

impl Settings {
    pub fn new(engine: &Engine) -> Self {
        let draft = engine.config();
        let mut devices = vec![(String::new(), "Padrão do Windows".to_string())];
        devices.extend(engine.audio_devices().into_iter().map(|d| (d.id, d.name)));
        Self { section: 0, jump: None, search: String::new(), saved: json(&draft), draft, previous: None, message: String::new(), confirm: None, job: Job::default(), busy: false, devices, storage: None, autostart: autostart::enabled(), folder: Default::default(), pubg: PubgView::default(), cleanup: Vec::new(), cleanup_sort: 0 }
    }

    fn run(&mut self, ctx: &egui::Context, working: &str, work: impl FnOnce() -> String + Send + 'static) {
        self.busy = true;
        self.message = working.into();
        let (job, ctx) = (self.job.clone(), ctx.clone());
        thread::spawn(move || {
            let result = work();
            *job.lock().unwrap() = Some(result);
            ctx.request_repaint();
        });
    }

    fn commit(&mut self, engine: &Engine) {
        let before = engine.config();
        match engine.set_config(self.draft.clone()) {
            Ok(()) => {
                self.previous = Some(before);
                self.message = "Salvo.".into();
            }
            Err(errors) => {
                self.message = format!("Não salvou: {}", errors.join(" "));
                self.draft = before;
            }
        }
        self.saved = json(&engine.config());
    }

    pub fn current(&self) -> usize {
        self.section
    }

    pub fn go_to(&mut self, section: usize) {
        self.search.clear();
        self.jump = Some(section);
        self.section = section;
    }

    pub fn show(&mut self, ui: &mut egui::Ui, engine: &Arc<Engine>, p: Palette) {
        if let Some(done) = self.job.lock().unwrap().take() {
            self.message = done;
            self.busy = false;
        }
        // Mudou por fora (tema, resposta de "é um jogo?"): recarrega.
        let current = engine.config();
        if json(&current) != self.saved {
            self.saved = json(&current);
            self.draft = current;
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Buscar configuração").desired_width(220.0).margin(8));
            ui.label(RichText::new(&self.message).color(p.muted));
            if self.previous.is_some() && ui.button("Desfazer").clicked() {
                self.draft = self.previous.take().expect("conferido acima");
                self.commit(engine);
                self.previous = None;
            }
        });
        if look::narrow(ui) {
            // Sem o submenu da barra lateral, um seletor leva à seção.
            let mut go = None;
            egui::ComboBox::from_id_salt("ir-para").selected_text(format!("Ir para: {}", SECTIONS[self.section.min(SECTIONS.len() - 1)])).show_ui(ui, |ui| {
                for (i, name) in SECTIONS.iter().enumerate() {
                    if ui.selectable_label(i == self.section, *name).clicked() {
                        go = Some(i);
                    }
                }
            });
            if let Some(i) = go {
                self.go_to(i);
            }
        }
        ui.separator();
        let query = plain(&self.search);
        let ctx = ui.ctx().clone();
        let top = ui.cursor().top();
        let mut on_screen = None;
        let area = egui::ScrollArea::vertical().id_salt("config").auto_shrink([false, false]).show(ui, |ui| {
            // Folga para a barra de rolagem, que flutua sobre o conteúdo e cortava a borda dos cartões.
            ui.set_max_width((ui.available_width() - 14.0).min(984.0));
            let mut shown = 0;
            for (i, title) in SECTIONS.iter().enumerate() {
                if !query.is_empty() && !plain(&format!("{title} {}", WORDS[i])).contains(&query) {
                    continue;
                }
                shown += 1;
                let glyph = match i {
                    0 => Icon::Library,
                    2 | 4 | 8 => Icon::Plus,
                    3 | 5 => Icon::Target,
                    6 => Icon::Home,
                    _ => Icon::Settings,
                };
                let heading = look::heading(ui, p, glyph, title);
                if self.jump == Some(i) {
                    heading.scroll_to_me(Some(Align::TOP));
                }
                if heading.rect.top() <= top + 120.0 {
                    on_screen = Some(i);
                }
                look::card(ui, p, 0, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 4.0;
                    match i {
                        0 => self.video(ui, p),
                        1 => self.memory(ui, p),
                        2 => self.audio(ui, p),
                        3 => self.triggers(ui, p),
                        4 => self.voice(ui, p, engine),
                        5 => self.games(ui, p, engine),
                        6 => self.disk(ui, p, engine),
                        7 => self.gpu(ui, p, engine),
                        8 => self.overlay(ui, p, engine),
                        9 => self.diagnostics(ui, p, engine),
                        _ => self.system(ui, p, engine),
                    }
                });
            }
            if shown == 0 {
                ui.label("Nenhuma opção encontrada.");
            }
            ui.label(RichText::new("As mudanças são salvas na hora.").small().color(p.muted));
            ui.add_space(300.0);
        });
        // Enquanto o menu manda rolar, o destaque fica na seção pedida.
        if self.jump.take().is_none() && area.state.velocity() == egui::Vec2::ZERO && ctx.input(|i| i.smooth_scroll_delta() != egui::Vec2::ZERO || i.pointer.any_down()) {
            self.section = on_screen.unwrap_or(0);
        }
        self.modal(&ctx, engine);
        // Só grava quando você solta o controle e termina de digitar.
        if json(&self.draft) != self.saved && !ctx.input(|i| i.pointer.any_down()) && !ctx.egui_wants_keyboard_input() {
            self.commit(engine);
        }
    }

    fn video(&mut self, ui: &mut egui::Ui, p: Palette) {
        let custom = !config::presets().iter().any(|x| x.name == self.draft.preset);
        let note = config::presets().iter().find(|x| x.name == self.draft.preset).map_or("Ajuste resolução, FPS e bitrate.", |x| x.description);
        look::row(ui, p, "Perfil", note, |ui| {
            let mut preset = self.draft.preset.clone();
            let mut options: Vec<(String, String)> = config::presets().iter().map(|x| (x.name.to_string(), x.name[..1].to_uppercase() + &x.name[1..])).collect();
            options.push(("personalizado".into(), "Personalizado".into()));
            choice(ui, "perfil", &mut preset, &options);
            if preset != self.draft.preset && !self.draft.apply_preset(&preset) {
                self.draft.preset = preset;
            }
        });
        let c = &mut self.draft;
        look::row(ui, p, "Resolução de saída", "Nunca é ampliada além da do jogo.", |ui| {
            ui.add_enabled_ui(custom, |ui| {
                let list: Vec<(u32, String)> = config::RESOLUTIONS.iter().map(|&r| (r, if r == 0 { "A mesma do jogo".into() } else { format!("{r}p") })).collect();
                choice(ui, "resolucao", &mut c.resolution, &list);
            });
        });
        look::row(ui, p, "FPS", "", |ui| {
            ui.add_enabled_ui(custom, |ui| {
                ui.horizontal(|ui| {
                    let shown = c.fps.to_string();
                    look::slider(ui, &mut c.fps, 15, 144, &shown);
                })
            });
        });
        look::row(ui, p, "Taxa de bits de vídeo", "Confortável: até 20 Mbps (1440p: 30). Mudar o vídeo esvazia o buffer.", |ui| {
            ui.add_enabled_ui(custom, |ui| {
                ui.horizontal(|ui| {
                    let mut mbps = c.bitrate_kbps / 1000;
                    let shown = format!("{mbps} Mbps");
                    look::slider(ui, &mut mbps, 1, 100, &shown);
                    if mbps != c.bitrate_kbps / 1000 {
                        c.bitrate_kbps = mbps * 1000;
                    }
                })
            });
        });
    }

    fn memory(&mut self, ui: &mut egui::Ui, p: Palette) {
        let c = &mut self.draft;
        let before = (c.buffer_secs, c.pre_secs, c.post_secs, c.manual_pre_secs, c.manual_post_secs, c.max_clip_secs);
        let ram = c.buffer_mb();
        look::row(ui, p, "Duração do buffer (s)", "Vídeo guardado na RAM.", |ui| {
            let shown = format!("{} s", c.buffer_secs);
            look::slider(ui, &mut c.buffer_secs, 10, 600, &shown);
            ui.add(egui::Label::new(format!("≈ {ram} MB de RAM")).extend());
        });
        for (label, value) in [("Automático: segundos antes", &mut c.pre_secs), ("Automático: segundos depois", &mut c.post_secs), ("Manual: segundos antes", &mut c.manual_pre_secs), ("Manual: segundos depois", &mut c.manual_post_secs)] {
            look::row(ui, p, label, "", |ui| look::stepper(ui, value, 1, 300));
        }
        let effective = c.effective_max_clip();
        look::row(ui, p, "Duração máxima ao fundir eventos (s)", "", |ui| {
            look::stepper(ui, &mut c.max_clip_secs, 5, 600);
            ui.label(format!("(efetivo: {effective} s)"));
        });
        if before != (c.buffer_secs, c.pre_secs, c.post_secs, c.manual_pre_secs, c.manual_post_secs, c.max_clip_secs) {
            c.preset = "personalizado".into();
        }
        look::wide(ui, p, |ui| {
            ui.checkbox(&mut c.separate_matches, "Separar por partida (uma subpasta por partida, com os clips, a linha do tempo e um resumo)");
        });
    }

    fn audio(&mut self, ui: &mut egui::Ui, p: Palette) {
        look::row(ui, p, "O que gravar", "Com jogo e sistema ligados, o sistema grava o resto do PC: o jogo não entra em dobro.", |ui| {
            let mut mode = audio_preset(&self.draft).to_string();
            let before = mode.clone();
            choice(ui, "modo-audio", &mut mode, &same(&["Sem áudio", "Só o jogo", "Jogo, sistema e microfone", "Jogo e microfone", "Tudo do PC e microfone", "Personalizado"]));
            if mode != before {
                set_audio_preset(&mut self.draft, &mode);
            }
        });
        let levels = health::levels();
        let meter = |ui: &mut egui::Ui, name: &str, volume: Option<u32>| {
            let peak = levels.iter().find(|l| l["name"] == name).and_then(|l| l["peak"].as_f64()).unwrap_or(0.0) as f32;
            let db = if peak > 0.0 { (20.0 * peak.log10()).clamp(-60.0, 0.0) } else { -60.0 };
            let text = if levels.is_empty() { "sem sinal".to_string() } else { format!("{db:.0} dB{}", if peak >= 0.8 { " · no limite" } else { "" }) };
            // Barra própria: a do egui desenha um ponto mesmo em zero.
            let (bar, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().clamp(120.0, 360.0), 8.0), egui::Sense::hover());
            ui.painter().rect_filled(bar, 4, p.surface2);
            if db > -60.0 {
                ui.painter().rect_filled(egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * (db + 60.0) / 60.0, bar.height())), 4, p.accent);
            }
            let text = volume.map_or(text.clone(), |v| format!("{v}% · {text}"));
            ui.label(RichText::new(text).small().color(p.muted));
        };
        let devices = &self.devices;
        let audio = &mut self.draft.audio;
        if audio.mode != "none" {
            for (label, name, source) in [("Jogo", "Game", &mut audio.game), ("Sistema", "System", &mut audio.system), ("Microfone", "Mic", &mut audio.mic)] {
                let enabled = &mut source.enabled;
                let volume = &mut source.volume;
                let device = &mut source.device;
                look::divider(ui, p);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() * 0.48);
                        ui.add_space(12.0);
                        ui.checkbox(enabled, label);
                    });
                    ui.vertical(|ui| {
                        ui.add_space(12.0);
                        ui.spacing_mut().slider_width = ui.available_width().clamp(120.0, 360.0);
                        ui.add(egui::Slider::new(volume, 0..=200).show_value(false)).on_hover_text(format!("Volume: {label}"));
                        meter(ui, name, Some(u32::from(*volume)));
                        if name == "Mic" {
                            choice(ui, "microfone", device, devices);
                        }
                        ui.add_space(8.0);
                    });
                });
            }
            look::row(ui, p, "Mistura (vai para o clip)", "Só mede com um jogo aberto.", |ui| {
                ui.vertical(|ui| meter(ui, "Mix", None));
            });
        }
        look::row(ui, p, "Qualidade do áudio (kbps)", "", |ui| choice(ui, "kbps", &mut audio.bitrate_kbps, &[96, 128, 160, 192].map(|k| (k, k.to_string()))));
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }

    fn triggers(&mut self, ui: &mut egui::Ui, p: Palette) {
        // Os campos de cada jogo são lidos pelo nome, como no arquivo de configuração.
        let auto = &mut self.draft.auto_enabled;
        let mut all = serde_json::to_value(&self.draft.triggers).unwrap_or_default();
        look::wide(ui, p, |ui| {
            ui.checkbox(auto, "Automáticos (kills, multikills, objetivos)");
            ui.label(RichText::new("Por jogo (campos cinza = o app não detecta nesse jogo):").small().color(p.muted));
            egui::ScrollArea::horizontal().id_salt("tabela-gatilhos").show(ui, |ui| {
                egui::Grid::new("gatilhos").striped(true).spacing([10.0, 8.0]).show(ui, |ui| {
                    ui.label(look::strong("Jogo"));
                    ui.label(RichText::new("Ativo").small());
                    for (_, label) in KINDS {
                        ui.label(RichText::new(label).small());
                    }
                    ui.end_row();
                    for (key, game, title) in [("cs2", Game::Cs2, "Counter-Strike 2"), ("lol", Game::Lol, "League of Legends"), ("pubg", Game::Pubg, "PUBG")] {
                        ui.label(title);
                        let available = config::available_triggers(game);
                        for (name, label) in std::iter::once(("enabled", "Ativo")).chain(KINDS) {
                            let mut on = all[key][name].as_bool().unwrap_or(false);
                            let usable = name == "enabled" || available.contains(&name);
                            let response = ui.add_enabled(usable, egui::Checkbox::without_text(&mut on)).on_hover_text(format!("{title}: {label}"));
                            if response.changed() {
                                all[key][name] = on.into();
                            }
                        }
                        ui.end_row();
                    }
                });
            });
        });
        if let Ok(triggers) = serde_json::from_value(all) {
            self.draft.triggers = triggers;
        }
        let c = &mut self.draft;
        let mut keys: Vec<(i32, String)> = (0x70..=0x7B).map(|vk| (vk, key_name(vk))).collect();
        if !keys.iter().any(|k| k.0 == c.hotkey_vk) {
            keys.push((c.hotkey_vk, key_name(c.hotkey_vk)));
        }
        look::row(ui, p, "Manual (tecla de atalho)", "", |ui| {
            look::switch(ui, p, &mut c.manual_enabled, "Manual");
            choice(ui, "tecla", &mut c.hotkey_vk, &keys);
        });
        let mut f_keys = vec![(0, "Desligada".to_string())];
        f_keys.extend((0x70..=0x7B).map(|vk| (vk, key_name(vk))));
        let repeated = |k: i32, others: &[i32]| k != 0 && others.contains(&k);
        let clip_key = if c.manual_enabled { c.hotkey_vk } else { 0 };
        let note = if repeated(c.match_hotkey_vk, &[clip_key]) { "Igual à tecla do clip: escolha outra." } else { "Só nos jogos sem reconhecimento. Um toque abre a partida, outro fecha (com um som)." };
        look::row(ui, p, "Início e fim de partida", note, |ui| choice(ui, "tecla-partida", &mut c.match_hotkey_vk, &f_keys));
        let note = if repeated(c.long_hotkey_vk, &[clip_key, c.match_hotkey_vk]) { "Igual a outra tecla: escolha outra." } else { "Salva mais segundos de antes, como um clip manual. Vale com qualquer jogo aberto." };
        look::row(ui, p, "Clip longo", note, |ui| {
            choice(ui, "tecla-longo", &mut c.long_hotkey_vk, &f_keys);
            look::stepper(ui, &mut c.long_pre_secs, 5, 3600);
            ui.label("s antes");
        });
        let note = if repeated(c.marker_hotkey_vk, &[clip_key, c.match_hotkey_vk, c.long_hotkey_vk]) { "Igual a outra tecla: escolha outra." } else { "Marca o momento na linha do tempo da partida, sem salvar clip, com um som." };
        look::row(ui, p, "Marcador", note, |ui| choice(ui, "tecla-marcador", &mut c.marker_hotkey_vk, &f_keys));
        look::row(ui, p, "Como captar a tecla", "", |ui| choice(ui, "modo-tecla", &mut c.hotkey_mode, &[("sistema".into(), "Atalho do sistema (a tecla não chega ao jogo)".into()), ("leitura".into(), "Leitura de teclado (a tecla continua no jogo)".into())]));
    }

    fn voice(&mut self, ui: &mut egui::Ui, p: Palette, engine: &Arc<Engine>) {
        let (samples, trained) = clutch_core::triggers::voice::status(&clutch_core::triggers::voice::voice_dir());
        let devices = self.devices.clone();
        let v = &mut self.draft.voice;
        look::row(ui, p, "Ativar", "Escuta o microfone só com um jogo aberto.", |ui| look::switch(ui, p, &mut v.enabled, "Gatilho por voz"));
        look::row(ui, p, "Frase", "Só um lembrete; vale o que você gravar.", |ui| {
            ui.add(egui::TextEdit::singleline(&mut v.phrase).desired_width(300.0).margin(8));
        });
        look::row(ui, p, "Sensibilidade", "Maior = dispara mais fácil, mas erra mais.", |ui| {
            let shown = v.sensitivity.to_string();
            look::slider(ui, &mut v.sensitivity, 0, 100, &shown);
        });
        look::row(ui, p, "Microfone", "", |ui| choice(ui, "mic-voz", &mut v.device, &devices));
        let enabled = v.enabled;
        let ctx = ui.ctx().clone();
        look::wide(ui, p, |ui| {
            ui.label(format!("Amostras: {samples}/10 (mínimo 3)  |  Modelo treinado: {}", if trained { "sim" } else { "não" }));
            if trained && !enabled {
                ui.label(look::strong("O gatilho por voz está desligado."));
            }
            ui.add_enabled_ui(!self.busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Gravar amostra (2,5 s)").clicked() {
                        let e = engine.clone();
                        self.run(&ctx, "Gravando… fale a frase agora.", move || e.voice_record_sample().map_or_else(|e| e, |()| "Amostra gravada.".into()));
                    }
                    if ui.button("Treinar").clicked() {
                        let e = engine.clone();
                        self.run(&ctx, "Treinando…", move || e.voice_train().map_or_else(|e| e, |()| "Modelo treinado.".into()));
                    }
                    if ui.add_enabled(trained, egui::Button::new("Testar frase (3 s)")).clicked() {
                        let e = engine.clone();
                        self.run(&ctx, "Ouvindo por 3 s… fale a frase agora.", move || match e.voice_test() {
                            Ok((true, _)) => "✔ Reconheci a frase.".into(),
                            Ok((false, peak)) if peak < 0.02 => "✖ Quase não ouvi som: confira o microfone.".into(),
                            Ok((false, _)) => "✖ Não reconheci. Aumente a sensibilidade ou grave mais amostras e treine.".into(),
                            Err(e) => e,
                        });
                    }
                    if ui.button("Apagar amostras").clicked() {
                        self.confirm = Some(Confirm::ClearVoice);
                    }
                });
            });
            ui.label(look::strong(&self.message));
            ui.label(RichText::new("Use uma frase de pelo menos 1 segundo, como \"clipa isso agora\". Grave de 3 a 10 amostras e treine. O áudio é processado só no seu PC.").small().color(p.muted));
        });
    }

    fn games(&mut self, ui: &mut egui::Ui, p: Palette, engine: &Arc<Engine>) {
        let added = self.draft.custom_games.clone();
        look::row(ui, p, "Jogos que você adicionou", "Gravados com F8 e voz, na pasta com o nome do executável.", |ui| {
            if added.is_empty() {
                ui.label("Nenhum ainda");
            }
            for exe in added {
                if ui.button(format!("{exe}  ✖")).on_hover_text(format!("Remover {exe}")).clicked() {
                    self.message = engine.answer_game(&exe, None).map_or_else(|e| e.join(" "), |()| "Removido.".into());
                }
            }
        });
        let f = &mut self.draft.folders;
        for (label, value) in [("Pasta: Counter-Strike 2", &mut f.cs2), ("Pasta: League of Legends", &mut f.lol), ("Pasta: PUBG", &mut f.pubg), ("Pasta: Outros / sem jogo", &mut f.other)] {
            look::row(ui, p, label, "", |ui| {
                ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY).margin(8));
            });
        }
        look::row(ui, p, "Counter-Strike 2", "Grava o arquivo que faz o CS2 enviar kills, mapa e round; reinicie o CS2 depois.", |ui| {
            if ui.button("Instalar integração do CS2").clicked() {
                self.message = engine.install_cs2_integration().map_or_else(|e| e, |path| format!("Gravado em {}. Reinicie o CS2.", path.display()));
            }
        });
        let pubg = &mut self.draft.pubg.enabled;
        look::row(ui, p, "PUBG: reconhecimento pela tela", "Atenção: deixe desativado. A leitura de quadros pode causar perda massiva de desempenho.", |ui| look::switch(ui, p, pubg, "Reconhecimento do PUBG"));
        let screen = &mut self.draft.screen_enabled;
        look::row(ui, p, "Reconhecimento por tela: jogos adicionados", "Para os jogos sem eventos, usando os modelos que você treinou. Pode pesar no jogo: teste o FPS.", |ui| look::switch(ui, p, screen, "Reconhecimento por tela dos jogos adicionados"));
        look::wide(ui, p, |ui| {
            ui.collapsing("Calibração do reconhecimento por tela", |ui| self.pubg.show(ui, engine));
        });
    }

    fn disk(&mut self, ui: &mut egui::Ui, p: Palette, engine: &Engine) {
        look::row(ui, p, "Limite de espaço dos clips (GB)", "0 = sem limite. Ao passar, o app só avisa: nada é apagado.", |ui| look::stepper(ui, &mut self.draft.storage_limit_gb, 0, 100_000));
        // Medir percorre as pastas: só de meio em meio minuto.
        if self.storage.is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(30)) {
            self.storage = Some((Instant::now(), engine.storage()["used_bytes"].as_u64().unwrap_or(0)));
        }
        let used = self.storage.map_or(0, |s| s.1) as f64 / 1_073_741_824.0;
        let limit = self.draft.storage_limit_gb;
        look::row(ui, p, "Uso atual", "", |ui| {
            ui.vertical(|ui| {
                if limit == 0 {
                    ui.label(format!("{used:.1} GB"));
                } else {
                    ui.add(egui::ProgressBar::new((used / f64::from(limit)) as f32).desired_height(8.0));
                    let over = if used >= f64::from(limit) { " · limite atingido" } else { "" };
                    ui.label(format!("{used:.1} GB de {limit} GB{over}"));
                }
            });
        });
        look::wide(ui, p, |ui| {
            ui.collapsing("Limpeza assistida", |ui| self.cleanup_ui(ui, p, engine));
        });
        if let Some(chosen) = { let chosen = self.folder.lock().unwrap().take(); chosen } {
            self.draft.output_dir = chosen;
        }
        let mut path = self.draft.output_dir.display().to_string();
        look::row(ui, p, "Pasta base", "", |ui| {
            if ui.add(egui::TextEdit::singleline(&mut path).desired_width(f32::INFINITY).margin(8)).changed() {
                self.draft.output_dir = path.clone().into();
            }
            if ui.button("Selecionar pasta…").clicked() {
                let (folder, ctx) = (self.folder.clone(), ui.ctx().clone());
                thread::spawn(move || {
                    *folder.lock().unwrap() = pick::pick(true);
                    ctx.request_repaint();
                });
            }
            if ui.button("Abrir pasta").clicked() {
                if let Err(e) = std::process::Command::new("explorer").arg(&self.draft.output_dir).spawn() {
                    self.message = format!("Não consegui abrir: {e}");
                }
            }
            if ui.button("Pasta padrão").clicked() {
                self.draft.output_dir = Config::default().output_dir;
            }
        });
    }

    /// Lista os clips para você escolher o que apagar. O app nunca apaga sozinho.
    fn cleanup_ui(&mut self, ui: &mut egui::Ui, p: Palette, engine: &Engine) {
        ui.horizontal(|ui| {
            if ui.button("Listar clips").clicked() {
                self.cleanup = clean_rows(&engine.library());
                self.cleanup_sort = self.cleanup_sort.min(1);
            }
            let before = self.cleanup_sort;
            egui::ComboBox::from_id_salt("limpeza-ordem").selected_text(if self.cleanup_sort == 0 { "Maiores primeiro" } else { "Mais antigos primeiro" }).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.cleanup_sort, 0, "Maiores primeiro");
                ui.selectable_value(&mut self.cleanup_sort, 1, "Mais antigos primeiro");
            });
            if before != self.cleanup_sort || ui.small_button("Ordenar").clicked() {
                let by_size = self.cleanup_sort == 0;
                self.cleanup.sort_by(|a, b| if by_size { b.mb.total_cmp(&a.mb) } else { a.date.cmp(&b.date).then(a.name.cmp(&b.name)) });
            }
        });
        if self.cleanup.is_empty() {
            ui.label(RichText::new("Clique em Listar clips. Favoritos aparecem com aviso e nunca vêm marcados.").small().color(p.muted));
            return;
        }
        egui::ScrollArea::vertical().id_salt("limpeza").max_height(240.0).show(ui, |ui| {
            for row in &mut self.cleanup {
                let text = format!("{} · {} · {:.0} MB{}", row.date, row.name, row.mb, if row.favorite { " · favorito" } else { "" });
                ui.checkbox(&mut row.on, text);
            }
        });
        let (n, mb) = self.cleanup.iter().filter(|r| r.on).fold((0, 0.0), |(n, mb), r| (n + 1, mb + r.mb));
        ui.horizontal(|ui| {
            ui.label(format!("{n} marcados · {:.1} GB", mb / 1024.0));
            if ui.add_enabled(n > 0, egui::Button::new("Apagar marcados")).clicked() {
                self.confirm = Some(Confirm::Cleanup);
            }
        });
    }

    fn gpu(&mut self, ui: &mut egui::Ui, p: Palette, engine: &Engine) {
        let report = engine.gpu_report();
        look::row(ui, p, "Preferência", "", |ui| {
            choice(ui, "gpu", &mut self.draft.gpu, &same(&["auto", "nvidia", "amd", "intel"]));
            if ui.button("Detectar de novo").clicked() {
                engine.refresh_gpu();
            }
        });
        let mut encoders = report.encoders.clone();
        encoders.dedup();
        let mut options = vec![(String::new(), "Automático".to_string())];
        options.extend(encoders.into_iter().map(|e| (e.clone(), e)));
        look::row(ui, p, "Encoder", "Automático usa o da placa escolhida. Trocar esvazia o buffer.", |ui| choice(ui, "encoder", &mut self.draft.encoder, &options));
        look::wide(ui, p, |ui| {
            ui.label(&report.summary);
            for a in &report.adapters {
                ui.label(format!("•  {} ({} MB): {}", a.adapter.name, a.adapter.vram_mb, a.message));
            }
        });
    }

    fn overlay(&mut self, ui: &mut egui::Ui, p: Palette, engine: &Engine) {
        let o = &mut self.draft.overlay;
        // O som não abre janela nenhuma: não pesa no jogo e funciona com os avisos desligados.
        look::row(ui, p, "Som ao salvar um clip", "Toca quando o clip termina de ser salvo, mesmo com os avisos na tela desligados.", |ui| {
            choice(ui, "som-clip", &mut o.clip_sound, &[("nenhum".into(), "Nenhum".into()), ("bipe".into(), "Bipe do Windows".into()), ("retro".into(), "Retrô (8 bits)".into()), ("voz".into(), "Voz: \"Clipe salvo\"".into())]);
            if ui.button("Testar som").clicked() {
                clutch_core::overlay::play_saved(&o.clip_sound, o.volume);
            }
        });
        look::row(ui, p, "Volume dos sons", "Do som de clip salvo e dos bipes dos avisos. Use Testar som para ouvir.", |ui| {
            let shown = format!("{}%", o.volume);
            look::slider(ui, &mut o.volume, 0, 100, &shown);
        });
        look::row(ui, p, "Avisos na tela", "Podem causar lag no jogo quando a janela aparece ou some.", |ui| look::switch(ui, p, &mut o.enabled, "Avisos na tela"));
        look::row(ui, p, "Estilo do aviso", "Pixelado: moldura em blocos e letras de jogo antigo.", |ui| choice(ui, "estilo-aviso", &mut o.style, &[("padrao".into(), "Padrão".into()), ("pixel".into(), "Pixelado".into())]));
        look::row(ui, p, "Canto e tamanho", "", |ui| {
            choice(ui, "canto", &mut o.corner, &[("topo-direita".into(), "Topo, direita".into()), ("topo-esquerda".into(), "Topo, esquerda".into()), ("baixo-direita".into(), "Baixo, direita".into()), ("baixo-esquerda".into(), "Baixo, esquerda".into())]);
            choice(ui, "tamanho", &mut o.size, &[("pequeno".into(), "Pequeno".into()), ("medio".into(), "Médio".into()), ("grande".into(), "Grande".into())]);
        });
        look::row(ui, p, "Tempo na tela (s)", "", |ui| look::stepper(ui, &mut o.secs, 2, 30));
        look::row(ui, p, "Margem da borda (px)", "", |ui| look::stepper(ui, &mut o.margin, 0, 400));
        look::row(ui, p, "Opacidade (%)", "", |ui| look::stepper(ui, &mut o.opacity, 30, 100));
        look::row(ui, p, "Som dos avisos na tela", "Quando o aviso aparece na tela, ou só quando não puder aparecer.", |ui| {
            choice(ui, "som", &mut o.sound, &[("tela-cheia".into(), "Só se o aviso não puder aparecer".into()), ("sempre".into(), "Sempre".into()), ("nunca".into(), "Nunca".into())]);
            if ui.button("Testar aviso").clicked() {
                engine.overlay_test();
            }
        });
    }

    fn diagnostics(&mut self, ui: &mut egui::Ui, p: Palette, engine: &Engine) {
        let raw = &mut self.draft.record_raw;
        look::wide(ui, p, |ui| {
            let ago = |v: &serde_json::Value| v.as_u64().map_or("nunca".to_string(), |s| if s < 60 { format!("há {s} s") } else { format!("há {} min", s / 60) });
            egui::CollapsingHeader::new("Fontes, dados crus e registro").id_salt("diagnostico").show(ui, |ui| {
                // Nome numa coluna fixa e o estado com o resto da largura: numa Grid o texto longo vira uma tira.
                for s in engine.sources() {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(egui::vec2(180.0, 0.0), egui::Layout::top_down(Align::Min), |ui| {
                            ui.set_width(180.0);
                            ui.label(look::strong(s["name"].as_str().unwrap_or_default()));
                        });
                        ui.vertical(|ui| {
                            let state: Vec<&str> = s["status"].as_str().unwrap_or_default().split_whitespace().collect();
                            ui.add(egui::Label::new(state.join(" ")).wrap());
                            let times = format!("Último dado: {}  ·  Último evento: {}", ago(&s["data_secs_ago"]), ago(&s["event_secs_ago"]));
                            ui.label(RichText::new(times).small().color(p.muted));
                        });
                    });
                    ui.separator();
                }
                ui.checkbox(raw, "Gravar os dados crus do LoL e do CS2 (depuração)");
                ui.label(RichText::new(format!("Registro do app: {}", clutch_core::base::logfile::dir().display())).small().color(p.muted));
            });
        });
    }

    fn system(&mut self, ui: &mut egui::Ui, p: Palette, engine: &Arc<Engine>) {
        let status = update::status();
        let ctx = ui.ctx().clone();
        look::row(ui, p, "Atualização", "Verifica no GitHub e baixa sozinho, com o jogo fechado.", |ui| {
            if ui.add_enabled(!self.busy, egui::Button::new("Verificar agora")).clicked() {
                self.run(&ctx, "Verificando…", || {
                    update::check();
                    update::status()["message"].as_str().unwrap_or_default().to_string()
                });
            }
            if status["ready"].is_string() && ui.add(look::primary(p, "Instalar agora")).clicked() {
                self.confirm = Some(Confirm::Install { game_open: engine.current_game().is_some() });
            }
            ui.label(status["message"].as_str().unwrap_or_default());
        });
        let mut themes: Vec<(String, String)> = config::THEMES.iter().map(|t| (t.to_string(), look::theme_name(t))).collect();
        themes.sort_by_key(|t| t.0 != "rack-audio");
        look::row(ui, p, "Tema", "O visual do app. Também fica no canto da barra lateral.", |ui| choice(ui, "tema-config", &mut self.draft.theme, &themes));
        look::row(ui, p, "Animações", "Transições suaves entre telas. Desligadas, o app fica mais leve e redesenha só quando algo muda.", |ui| look::switch(ui, p, &mut self.draft.animations, "Animações"));
        look::row(ui, p, "Iniciar com o Windows", "Abre em segundo plano, sem janela.", |ui| {
            let before = self.autostart;
            look::switch(ui, p, &mut self.autostart, "Iniciar com o Windows");
            if self.autostart != before {
                if let Err(e) = autostart::set(self.autostart) {
                    self.message = e;
                }
                self.autostart = autostart::enabled();
            }
        });
        look::row(ui, p, "Encerrar o app", "Para a gravação. Para voltar, abra o app de novo.", |ui| {
            if ui.button("Encerrar").clicked() {
                self.confirm = Some(Confirm::Quit);
            }
        });
    }

    fn modal(&mut self, ctx: &egui::Context, engine: &Arc<Engine>) {
        let Some(confirm) = self.confirm else { return };
        let (title, text, ok) = match confirm {
            Confirm::ClearVoice => ("Apagar as amostras de voz?", "As amostras e o modelo são removidos, e o gatilho por voz é desligado.", "Apagar"),
            Confirm::Quit => ("Encerrar o Clutch Replay?", "A gravação para.", "Encerrar"),
            Confirm::Install { game_open: true } => ("Há um jogo aberto", "A gravação para agora e o que está no buffer se perde. O jogo continua aberto.", "Parar gravação e instalar"),
            Confirm::Install { game_open: false } => ("Instalar a versão nova?", "O app fecha e reabre sozinho.", "Instalar"),
            Confirm::Cleanup => ("Apagar os clips marcados?", "Os arquivos são removidos do disco e não dá para desfazer. Clips favoritos marcados também serão apagados.", "Apagar"),
        };
        let mut answer = None;
        let shown = egui::Modal::new(egui::Id::unique("confirmar")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading(title);
            ui.label(RichText::new(text));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button("Cancelar").clicked() {
                    answer = Some(false);
                }
                if ui.button(ok).clicked() {
                    answer = Some(true);
                }
            });
        });
        if shown.should_close() {
            answer = answer.or(Some(false));
        }
        let Some(yes) = answer else { return };
        self.confirm = None;
        if !yes {
            return;
        }
        match confirm {
            Confirm::ClearVoice => engine.voice_clear(),
            Confirm::Cleanup => {
                let (mut done, mut failed) = (0, 0);
                for row in self.cleanup.iter().filter(|r| r.on) {
                    if engine.delete_clip(&row.file).is_ok() { done += 1 } else { failed += 1 }
                }
                self.cleanup.retain(|r| !r.on);
                self.storage = None;
                self.message = format!("{done} clip(s) apagados{}.", if failed > 0 { format!(", {failed} não puderam ser apagados (abertos em outro programa?)") } else { String::new() });
            }
            // O motor para numa thread à parte: parar espera gravar o que falta.
            Confirm::Quit => {
                let e = engine.clone();
                thread::spawn(move || e.shutdown());
            }
            Confirm::Install { game_open } => match update::install(engine, game_open) {
                Ok(update::Install::Ready) => {
                    let e = engine.clone();
                    thread::spawn(move || e.shutdown());
                }
                Ok(update::Install::AskGame) => self.confirm = Some(Confirm::Install { game_open: true }),
                Err(e) => self.message = e,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_rows_lists_every_clip_unmarked() {
        let lib = serde_json::json!({"days": [{"date": "2026-12-05", "matches": [{"clips": [{"file": "a/b.mp4", "name": "b.mp4", "size_mb": 10.0, "favorite": true}]}], "loose": [{"file": "a/c.mp4", "name": "c.mp4", "size_mb": 2.0}]}]});
        let rows = clean_rows(&lib);
        assert_eq!((rows.len(), rows[0].favorite, rows.iter().any(|r| r.on)), (2, true, false));
    }

    #[test]
    fn audio_presets_roundtrip_and_stay_valid() {
        let mut c = Config::default();
        for name in ["Sem áudio", "Só o jogo", "Jogo, sistema e microfone", "Jogo e microfone", "Tudo do PC e microfone"] {
            set_audio_preset(&mut c, name);
            assert_eq!(audio_preset(&c), name);
            assert!(c.validate().is_empty(), "{name}: {:?}", c.validate());
        }
    }
}
