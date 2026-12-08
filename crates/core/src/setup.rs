//! Tudo o que uma tela de configuração e uma biblioteca precisam, sem tela nenhuma.
//!
//! São métodos do [`Engine`]: quem embute o motor desenha a própria interface e chama
//! estas funções onde a nossa página chamaria. Os erros vêm em português, prontos para mostrar.
use crate::{
    audio,
    base::config::{available_triggers, clip_dir, presets, Config},
    base::events::Game,
    capture::gpu,
    library,
    triggers::{pubg, voice},
    Engine,
};
use serde_json::{json, Value};
use std::path::PathBuf;

/// Pedido para criar um modelo de reconhecimento do PUBG a partir de um quadro guardado.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct PubgTemplateReq {
    /// Número do quadro guardado (veja `state()["pubg_status"]["shots"]`).
    pub shot: usize,
    /// Retângulo recortado do quadro de 640x360.
    pub x: usize,
    /// Retângulo recortado do quadro de 640x360.
    pub y: usize,
    /// Largura do recorte.
    pub w: usize,
    /// Altura do recorte.
    pub h: usize,
    /// Tipo do aviso: `kill`, `knockout`, `headshot`, `death`, `knocked` ou `win`.
    pub kind: String,
    /// Sensibilidade do reconhecimento (0 a 1).
    pub threshold: f32,
    /// Um print enviado por você, já em cinza (640x360, um byte por ponto). Com ele, `shot` é ignorado.
    #[serde(default)]
    pub gray: Option<Vec<u8>>,
    /// Nome que você deu ao gatilho.
    #[serde(default)]
    pub name: String,
}

impl Engine {
    /// Foto completa do estado, em JSON: configuração, presets, relatório de GPU, dispositivos de
    /// áudio, estado da voz e do PUBG, saúde das fontes, versão e exemplos de pastas.
    /// É o mesmo JSON que a nossa tela de configuração usa.
    pub fn state(&self) -> Value {
        let cfg = self.config();
        let report = self.gpu_report();
        let today = chrono::Local::now().date_naive();
        let pdir = pubg::pubg_dir();
        let (samples, trained) = voice::status(&voice::voice_dir());
        json!({
            "config": cfg,
            "candidate": crate::capture::detect::candidate(),
            "game": self.current_game().map(crate::overlay::game_label),
            "presets": presets(),
            "gpu": report,
            "trigger_available": {
                "cs2": available_triggers(Game::Cs2), "lol": available_triggers(Game::Lol), "pubg": available_triggers(Game::Pubg),
            },
            "pubg_status": {
                "templates": pubg::load_templates(&pdir).iter().map(|t| json!({
                    "id": t.id, "kind": t.kind, "w": t.w, "h": t.h, "threshold": t.threshold })).collect::<Vec<_>>(),
                "shots": pubg::shots_count(&pdir),
                "max_templates": pubg::MAX_TEMPLATES, "frame_w": pubg::W, "frame_h": pubg::H,
            },
            "audio_devices": audio::list_capture_devices(),
            "voice_status": { "samples": samples, "trained": trained, "min_samples": voice::MIN_SAMPLES, "max_samples": voice::MAX_SAMPLES },
            "sources": crate::base::health::snapshot(),
            "version": env!("CARGO_PKG_VERSION"),
            "log_dir": crate::base::logfile::dir(),
            "raw_dir": crate::base::rawlog::dir(),
            "buffer_mb": cfg.buffer_mb(),
            "effective_max_clip": cfg.effective_max_clip(),
            "example_paths": {
                "cs2": clip_dir(&cfg, Game::Cs2, today),
                "lol": clip_dir(&cfg, Game::Lol, today),
                "pubg": clip_dir(&cfg, Game::Pubg, today),
                "outros": clip_dir(&cfg, Game::Manual, today),
            },
        })
    }

    /// Sua resposta para "isto é um jogo?" (ou a remoção de um adicionado, com `None`).
    pub fn answer_game(&self, exe: &str, is_game: Option<bool>) -> Result<(), Vec<String>> {
        let mut c = self.config();
        c.custom_games.retain(|x| !x.eq_ignore_ascii_case(exe));
        c.ignored_programs.retain(|x| !x.eq_ignore_ascii_case(exe));
        match is_game {
            Some(true) if crate::capture::detect::worth_asking(exe, &[], &[]) => c.custom_games.push(exe.to_string()),
            Some(true) => return Err(vec!["Esse programa não pode ser adicionado.".into()]),
            Some(false) => c.ignored_programs.push(exe.to_string()),
            None => {}
        }
        crate::capture::detect::set_candidate(None);
        self.set_config(c)
    }

    /// Espaço usado pelos clips e o limite escolhido (0 = sem limite).
    pub fn storage(&self) -> Value {
        let cfg = self.config();
        json!({ "used_bytes": crate::library::usage_bytes(&cfg), "limit_gb": cfg.storage_limit_gb })
    }

    /// Relatório de GPU e encoders (guardado; use [`Engine::refresh_gpu`] para refazer).
    pub fn gpu_report(&self) -> gpu::Report {
        self.gpu.lock().unwrap().get_or_insert_with(gpu::detect).clone()
    }

    /// Refaz a detecção de GPU e encoders.
    pub fn refresh_gpu(&self) -> gpu::Report {
        let r = gpu::detect();
        *self.gpu.lock().unwrap() = Some(r.clone());
        r
    }

    /// Dispositivos de captura de áudio (microfones).
    pub fn audio_devices(&self) -> Vec<audio::Device> {
        audio::list_capture_devices()
    }

    /// Valida, salva e aplica a configuração (buffer, dados crus e o resto valem na hora; vídeo e áudio
    /// reabrem sozinhos). Se algo estiver errado, nada muda e voltam os motivos.
    pub fn set_config(&self, new: Config) -> Result<(), Vec<String>> {
        let errs = new.validate();
        if !errs.is_empty() {
            return Err(errs);
        }
        if new.voice.enabled && !voice::status(&voice::voice_dir()).1 {
            return Err(vec!["Treine a frase de voz antes de ativar o gatilho por voz.".into()]);
        }
        new.save(&self.path).map_err(|e| vec![format!("Falha ao salvar: {e}")])?;
        self.ring.lock().unwrap().set_keep(new.buffer_secs);
        crate::base::rawlog::set_enabled(new.record_raw);
        *self.cfg.write().unwrap() = new;
        Ok(())
    }

    /// Aplica um preset (`leve`, `equilibrado` ou `qualidade`) sobre a configuração atual.
    pub fn apply_preset(&self, name: &str) -> Result<(), Vec<String>> {
        let mut new = self.config();
        if !new.apply_preset(name) {
            return Err(vec!["Preset inexistente.".into()]);
        }
        self.set_config(new)
    }

    /// Grava o arquivo de integração do CS2 (GSI) na pasta do jogo. O CS2 precisa ser reiniciado.
    pub fn install_cs2_integration(&self) -> Result<PathBuf, String> {
        let mut c = self.config();
        if crate::base::config::ensure_cs2_token(&mut c) {
            c.save(&self.path).map_err(|e| format!("Falha ao salvar a configuração: {e}"))?;
            *self.cfg.write().unwrap() = c.clone();
        }
        cep::cs2::install_cfg(&cep::cs2::default_steam_roots(), c.cs2_port, &c.cs2_token)
    }

    /// Grava 2,5 s do microfone configurado como amostra da frase de voz.
    pub fn voice_record_sample(&self) -> Result<(), String> {
        let dev = self.config().voice.device;
        audio::record_voice_sample(&dev, 2.5)
            .and_then(|pcm| voice::save_sample(&voice::voice_dir(), &pcm))
            .map(|_| ())
            .map_err(|e| format!("Falha ao gravar a amostra: {e}"))
    }

    /// Treina o detector com as amostras gravadas e a frase da configuração.
    pub fn voice_train(&self) -> Result<(), String> {
        voice::train(&voice::voice_dir(), &self.config().voice.phrase).map(|_| ()).map_err(|e| e.to_string())
    }

    /// Grava 3 s do microfone e diz se a frase treinada seria reconhecida, com a sensibilidade
    /// atual. Devolve (reconheceu, pico do microfone de 0 a 1). Não salva o áudio nem gera clip.
    pub fn voice_test(&self) -> Result<(bool, f32), String> {
        let v = self.config().voice;
        let model = voice::model_path(&voice::voice_dir());
        if !model.exists() {
            return Err("Treine a frase antes de testar.".into());
        }
        let mut det = voice::Detector::new(&model, v.sensitivity).map_err(|e| e.to_string())?;
        let pcm = audio::record_voice_sample(&v.device, 3.0).map_err(|e| format!("Falha ao ouvir o microfone: {e}"))?;
        let peak = pcm.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let heard = voice::heard(&mut det, &pcm);
        crate::clog!("[voz] teste: reconheceu={heard} pico={peak:.3} sensibilidade={}", v.sensitivity);
        Ok((heard, peak))
    }

    /// Apaga as amostras e o modelo de voz (e desliga o gatilho por voz, que ficaria sem modelo).
    pub fn voice_clear(&self) {
        voice::clear(&voice::voice_dir());
        let mut new = self.config();
        if new.voice.enabled {
            new.voice.enabled = false;
            let _ = new.save(&self.path);
            *self.cfg.write().unwrap() = new;
        }
    }

    /// Pasta dos modelos de tela de um jogo, pelo nome da pasta dos clips dele.
    fn screen_dir(&self, game: &str) -> Result<PathBuf, String> {
        let c = self.config();
        if game == c.folders.pubg {
            Ok(pubg::pubg_dir())
        } else if [&c.folders.cs2, &c.folders.lol, &c.folders.other].contains(&&game.to_string()) {
            Err("Esse jogo já manda os próprios eventos; não precisa de reconhecimento por tela.".into())
        } else {
            pubg::folder_dir(game).ok_or_else(|| "Nome de jogo inválido.".to_string())
        }
    }

    /// Jogos que aceitam reconhecimento por tela: o PUBG e os que você adicionou (nome da pasta dos clips).
    pub fn screen_games(&self) -> Vec<String> {
        let c = self.config();
        std::iter::once(c.folders.pubg.clone()).chain(c.custom_games.iter().map(|e| crate::capture::detect::exe_stem(e).to_string())).collect()
    }

    /// Adiciona um jogo treinado pelo executável. Devolve a pasta dos clips dele (a chave dos modelos).
    /// O reconhecimento por tela começa desligado para ele.
    pub fn add_trained_game(&self, exe: &str, display: &str) -> Result<String, String> {
        let exe = exe.trim();
        if !exe.to_ascii_lowercase().ends_with(".exe") {
            return Err("Informe o nome do processo, como jogo.exe.".into());
        }
        let folder = match crate::capture::detect::match_game(exe) {
            Some(crate::base::events::Game::Other(name)) => name.to_string(),
            Some(_) => return Err("Esse jogo já manda os próprios eventos; não precisa de treino.".into()),
            None => crate::capture::detect::exe_stem(exe).to_string(),
        };
        let mut c = self.config();
        if !c.custom_games.iter().any(|x| x.eq_ignore_ascii_case(exe)) && crate::capture::detect::match_game(exe).is_none() {
            if !crate::capture::detect::worth_asking(exe, &[], &[]) {
                return Err("Esse programa não pode ser adicionado.".into());
            }
            c.custom_games.push(exe.to_string());
            c.ignored_programs.retain(|x| !x.eq_ignore_ascii_case(exe));
        }
        c.game_names.insert(folder.clone(), display.trim().chars().take(40).collect());
        self.set_config(c).map_err(|e| e.join(" "))?;
        Ok(folder)
    }

    /// Jogos que têm modelos treinados ou foram adicionados: (pasta, nome exibido, processo, ligado).
    pub fn trained_games(&self) -> Vec<(String, String, String, bool)> {
        let c = self.config();
        let mut games: Vec<(String, String)> = c.custom_games.iter().map(|e| (crate::capture::detect::exe_stem(e).to_string(), e.clone())).collect();
        for (exe, name) in crate::capture::detect::OTHER_GAMES {
            if c.game_names.contains_key(*name) && !games.iter().any(|g| g.0 == *name) {
                games.push((name.to_string(), format!("{exe}.exe")));
            }
        }
        games.into_iter().map(|(folder, exe)| (folder.clone(), c.game_names.get(&folder).cloned().filter(|n| !n.is_empty()).unwrap_or_else(|| folder.clone()), exe, c.screen_games_on.iter().any(|g| g.eq_ignore_ascii_case(&folder)))).collect()
    }

    /// Tira o jogo da lista e apaga os modelos dele. Os clips já gravados ficam.
    pub fn remove_trained_game(&self, folder: &str) -> Result<(), String> {
        for t in self.screen_templates(folder) {
            self.screen_delete_template(folder, &t.id);
        }
        let mut c = self.config();
        c.custom_games.retain(|e| !crate::capture::detect::exe_stem(e).eq_ignore_ascii_case(folder));
        c.game_names.remove(folder);
        c.screen_games_on.retain(|g| !g.eq_ignore_ascii_case(folder));
        self.set_config(c).map_err(|e| e.join(" "))
    }

    /// Liga ou desliga o reconhecimento por tela de um jogo treinado.
    pub fn set_game_screen(&self, folder: &str, on: bool) -> Result<(), String> {
        let mut c = self.config();
        c.screen_games_on.retain(|g| !g.eq_ignore_ascii_case(folder));
        if on {
            c.screen_games_on.push(folder.to_string());
        }
        self.set_config(c).map_err(|e| e.join(" "))
    }

    /// Muda só o nome exibido; a pasta de clips e o processo continuam os mesmos.
    pub fn rename_game(&self, folder: &str, display: &str) -> Result<(), String> {
        let mut c = self.config();
        c.game_names.insert(folder.to_string(), display.trim().chars().take(40).collect());
        self.set_config(c).map_err(|e| e.join(" "))
    }

    /// Modelos de tela treinados de um jogo.
    pub fn screen_templates(&self, game: &str) -> Vec<pubg::Template> {
        self.screen_dir(game).map(|d| pubg::load_templates(&d)).unwrap_or_default()
    }

    /// Cria um modelo de reconhecimento por tela para um jogo, recortando um quadro (guardado ou enviado).
    pub fn screen_add_template(&self, game: &str, r: PubgTemplateReq) -> Result<(), String> {
        let dir = self.screen_dir(game)?;
        if pubg::load_templates(&dir).len() >= pubg::MAX_TEMPLATES {
            return Err(format!("Limite de {} modelos; apague algum.", pubg::MAX_TEMPLATES));
        }
        let shot = match r.gray {
            Some(px) if px.len() == pubg::W * pubg::H => pubg::Gray { w: pubg::W, h: pubg::H, px },
            Some(_) => return Err("O quadro enviado tem tamanho inválido.".into()),
            None => std::fs::read(pubg::shot_path(&dir, r.shot)).ok().and_then(|b| pubg::read_bmp(&b)).ok_or("Quadro não encontrado.")?,
        };
        let mut t = pubg::make_template(&shot, r.x, r.y, r.w, r.h, &r.kind, r.threshold)?;
        t.name = r.name.trim().chars().take(40).collect();
        pubg::save_template(&dir, &t).map_err(|e| e.to_string())
    }

    /// Liga ou desliga um gatilho treinado, sem apagar o modelo.
    pub fn screen_set_template_enabled(&self, game: &str, id: &str, on: bool) -> Result<(), String> {
        let dir = self.screen_dir(game)?;
        let mut t = pubg::load_templates(&dir).into_iter().find(|t| t.id == id).ok_or("Gatilho não encontrado.")?;
        t.enabled = on;
        pubg::save_template(&dir, &t).map_err(|e| e.to_string())
    }

    /// Apaga um modelo de tela. `false` se não existia.
    pub fn screen_delete_template(&self, game: &str, id: &str) -> bool {
        self.screen_dir(game).is_ok_and(|d| pubg::delete_template(&d, id))
    }

    /// Quadro guardado para calibração do PUBG (BMP), se existir.
    pub fn pubg_shot_bmp(&self, n: usize) -> Option<Vec<u8>> {
        (n < 99).then(|| std::fs::read(pubg::shot_path(&pubg::pubg_dir(), n)).ok()).flatten()
    }

    /// Lista dias, partidas e clips gravados (os dias mais recentes de cada jogo).
    pub fn library(&self) -> Value {
        library::scan(&self.config())
    }

    /// Linha do tempo de uma partida (`dir` é o caminho relativo que `library()` informa).
    pub fn match_timeline(&self, dir: &str) -> Option<Value> {
        library::timeline(&self.config().output_dir, dir)
    }

    /// Exclui uma partida; os clips dela voltam para a pasta do dia. Devolve quantos foram movidos.
    pub fn delete_match(&self, dir: &str) -> Result<usize, String> {
        library::delete_match(&self.config().output_dir, dir)
    }

    /// Exclui a partida e os clips dela. Devolve quantos clips foram apagados.
    pub fn delete_match_all(&self, dir: &str) -> Result<usize, String> {
        library::delete_match_all(&self.config().output_dir, dir)
    }

    /// Marca ou desmarca um clip como favorito.
    pub fn set_favorite(&self, file: &str, on: bool) -> Result<(), String> {
        library::set_favorite(&self.config().output_dir, file, on)
    }

    /// Troca o nome do arquivo de um clip; devolve o caminho novo.
    pub fn rename_clip(&self, file: &str, new_stem: &str) -> Result<String, String> {
        library::rename_clip(&self.config().output_dir, file, new_stem)
    }

    /// Dá um nome a uma partida (vazio volta ao padrão).
    pub fn rename_match(&self, dir: &str, title: &str) -> Result<(), String> {
        library::rename_match(&self.config().output_dir, dir, title)
    }

    /// Move um clip para outra partida do mesmo dia (`dest` vazio = pasta do dia).
    pub fn move_clip(&self, file: &str, dest: &str) -> Result<String, String> {
        library::move_clip(&self.config().output_dir, file, dest)
    }

    /// Salva um corte do clip (segundos) como outro arquivo; devolve o caminho novo.
    pub fn trim_clip(&self, file: &str, start: f64, end: f64) -> Result<String, String> {
        library::trim_clip(&self.config().output_dir, file, start, end)
    }

    /// Junta os clips da partida num vídeo só; devolve o caminho novo.
    pub fn join_match(&self, dir: &str) -> Result<String, String> {
        library::join_match(&self.config().output_dir, dir)
    }

    /// Apaga um clip (`file` é o caminho relativo que `library()` informa). Só `.mp4` dentro da pasta base.
    pub fn delete_clip(&self, file: &str) -> Result<(), String> {
        library::delete_clip(&self.config().output_dir, file)
    }
}
