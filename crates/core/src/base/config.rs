use crate::base::events::{Game, Kind};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

pub type SharedCfg = Arc<RwLock<Config>>;

/// Nome da pasta de cada jogo dentro da pasta base.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameFolders {
    pub cs2: String,
    pub lol: String,
    pub pubg: String,
    pub other: String,
}

impl Default for GameFolders {
    fn default() -> Self {
        Self { cs2: "Counter-Strike 2".into(), lol: "League of Legends".into(), pubg: "PUBG".into(), other: "Outros".into() }
    }
}

impl GameFolders {
    pub fn for_game(&self, g: Game) -> &str {
        match g {
            Game::Cs2 => &self.cs2,
            Game::Lol => &self.lol,
            Game::Pubg => &self.pubg,
            Game::Manual => &self.other,
            Game::Other(name) => name,
        }
    }
}

/// Uma fonte do mixer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSource {
    pub enabled: bool,
    /// Volume em % (0 = mudo, 100 = normal, até 200).
    pub volume: u32,
    /// Só para o microfone: id do dispositivo ("" = padrão do Windows).
    pub device: String,
}

impl Default for AudioSource {
    // 80%: com várias fontes somadas, 100% estoura.
    fn default() -> Self { Self { enabled: false, volume: 80, device: String::new() } }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioCfg {
    /// "none" = sem áudio, "game" = só o áudio do jogo, "mixer" = fontes abaixo.
    pub mode: String,
    pub game: AudioSource,
    pub system: AudioSource,
    pub mic: AudioSource,
    /// 96, 128, 160 ou 192 (limites do encoder AAC do Windows).
    pub bitrate_kbps: u32,
}

impl Default for AudioCfg {
    fn default() -> Self {
        Self {
            mode: "game".into(),
            game: AudioSource { enabled: true, ..Default::default() },
            system: AudioSource::default(),
            mic: AudioSource::default(),
            bitrate_kbps: 160,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind { Game, System, Mic }

impl AudioCfg {
    /// Fontes ativas e seu ganho (1.0 = 100 %), conforme o modo.
    pub fn active_sources(&self) -> Vec<(SourceKind, f32, String)> {
        let g = |s: &AudioSource| s.volume as f32 / 100.0;
        match self.mode.as_str() {
            "game" => vec![(SourceKind::Game, g(&self.game), String::new())],
            "mixer" => [(SourceKind::Game, &self.game), (SourceKind::System, &self.system), (SourceKind::Mic, &self.mic)]
                .into_iter()
                .filter(|(_, s)| s.enabled)
                .map(|(k, s)| (k, g(s), s.device.clone()))
                .collect(),
            _ => vec![],
        }
    }
}

/// Gatilho por voz (frase fixa, offline). Só escuta com um jogo aberto.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceCfg {
    pub enabled: bool,
    /// Texto da frase, só para você lembrar (o reconhecimento usa as amostras gravadas).
    pub phrase: String,
    /// 0–100: maior dispara mais fácil (e erra mais).
    pub sensitivity: u32,
    /// Microfone ("" = padrão do Windows).
    pub device: String,
}

impl Default for VoiceCfg {
    fn default() -> Self {
        Self { enabled: false, phrase: "clipa isso".into(), sensitivity: 50, device: String::new() }
    }
}

/// Quais gatilhos automáticos de UM jogo estão ligados (como o filtro por evento do Outplayed).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TriggerSet {
    /// Interruptor geral do jogo.
    pub enabled: bool,
    pub kill: bool,
    pub multikill: bool,
    pub assist: bool,
    pub death: bool,
    pub objective: bool,
    pub knockout: bool,
    pub headshot: bool,
    pub knocked: bool,
    pub first_blood: bool,
    pub ace: bool,
    pub victory: bool,
    pub defeat: bool,
}

impl Default for TriggerSet {
    fn default() -> Self {
        Self { enabled: true, kill: true, multikill: true, assist: false, death: false, objective: true, knockout: true, headshot: false, knocked: false, first_blood: true, ace: true, victory: true, defeat: false }
    }
}

impl TriggerSet {
    pub fn allows(&self, k: Kind) -> bool {
        self.enabled
            && match k {
                Kind::Kill => self.kill,
                Kind::MultiKill(_) => self.multikill,
                Kind::Assist => self.assist,
                Kind::Death => self.death,
                Kind::Objective => self.objective,
                Kind::Knockout => self.knockout,
                Kind::Headshot => self.headshot,
                Kind::Knocked => self.knocked,
                Kind::FirstBlood => self.first_blood,
                Kind::Ace => self.ace,
                Kind::Victory => self.victory,
                Kind::Defeat => self.defeat,
                Kind::MatchStart | Kind::MatchEnd => false,
                Kind::Manual | Kind::Voice | Kind::ManualLong | Kind::Marker => true,
            }
    }
}

/// Avisos na tela ("Partida iniciada", "Partida encerrada"): uma janelinha simples no canto.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayCfg {
    /// Mostrar os avisos.
    pub enabled: bool,
    /// Canto da tela: `topo-direita`, `topo-esquerda`, `baixo-direita` ou `baixo-esquerda`.
    pub corner: String,
    /// Tamanho: `pequeno`, `medio` ou `grande`.
    pub size: String,
    /// Quantos segundos cada aviso fica na tela.
    pub secs: u32,
    /// Distância da borda da tela, em pixels.
    pub margin: u32,
    /// Opacidade de 30 a 100 (%).
    pub opacity: u32,
    /// Som curto junto do aviso: `tela-cheia` (só quando o jogo está em tela cheia exclusiva e a
    /// janela não aparece), `sempre` ou `nunca`.
    pub sound: String,
    /// Som ao salvar um clip, mesmo com os avisos na tela desligados: `nenhum`, `bipe` (do Windows),
    /// `retro` (melodia de 8 bits) ou `voz` (diz "clipe salvo").
    pub clip_sound: String,
    /// Visual do aviso na tela: `padrao` ou `pixel` (blocos, como um jogo antigo).
    pub style: String,
    /// Volume dos sons de clip salvo e dos avisos, de 0 a 100 (%).
    pub volume: u32,
}

/// Sons aceitos em [`OverlayCfg::clip_sound`].
pub const CLIP_SOUNDS: [&str; 4] = ["nenhum", "bipe", "retro", "voz"];
/// Estilos aceitos em [`OverlayCfg::style`].
pub const OVERLAY_STYLES: [&str; 2] = ["padrao", "pixel"];

/// Cantos aceitos em [`OverlayCfg::corner`].
pub const OVERLAY_CORNERS: [&str; 4] = ["topo-direita", "topo-esquerda", "baixo-direita", "baixo-esquerda"];
/// Tamanhos aceitos em [`OverlayCfg::size`].
pub const OVERLAY_SIZES: [&str; 3] = ["pequeno", "medio", "grande"];

impl Default for OverlayCfg {
    fn default() -> Self {
        Self { enabled: false, corner: "topo-direita".into(), size: "medio".into(), secs: 6, margin: 24, opacity: 92, sound: "tela-cheia".into(), clip_sound: "retro".into(), style: "padrao".into(), volume: 100 }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GameTriggers {
    pub cs2: TriggerSet,
    pub lol: TriggerSet,
    pub pubg: TriggerSet,
}

impl GameTriggers {
    /// `None` para o clip manual/sem jogo (não tem filtro por jogo).
    pub fn for_game(&self, g: Game) -> Option<&TriggerSet> {
        match g {
            Game::Cs2 => Some(&self.cs2),
            Game::Lol => Some(&self.lol),
            Game::Pubg => Some(&self.pubg),
            Game::Manual | Game::Other(_) => None,
        }
    }
}

/// Gatilhos que o app consegue detectar em cada jogo (a tela desabilita o resto).
pub fn available_triggers(g: Game) -> &'static [&'static str] {
    match g {
        Game::Cs2 => &["kill", "multikill", "assist", "death"],
        Game::Lol => &["kill", "multikill", "assist", "death", "objective", "first_blood", "ace", "victory", "defeat"],
        Game::Pubg => &["kill", "knockout", "headshot", "death", "knocked", "objective"],
        Game::Manual | Game::Other(_) => &[],
    }
}

/// Reconhecimento do aviso de kill do PUBG na tela (precisa de calibração do usuário).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PubgCfg {
    pub enabled: bool,
}

/// Liga o reconhecimento por tela dos jogos adicionados (o do PUBG tem o interruptor dele).

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub pubg: PubgCfg,
    /// Reconhecimento por tela dos jogos adicionados que têm modelos treinados.
    pub screen_enabled: bool,
    pub triggers: GameTriggers,
    pub audio: AudioCfg,
    pub voice: VoiceCfg,
    /// Pasta base. Estrutura: `<base>/<jogo>/<AAAA-MM-DD>/<clip>.mp4`
    pub output_dir: PathBuf,
    pub folders: GameFolders,
    pub preset: String,
    /// Quanto vídeo fica guardado na RAM.
    pub buffer_secs: u64,
    /// Gatilhos automáticos: segundos antes / depois do evento.
    pub pre_secs: u64,
    pub post_secs: u64,
    /// Gatilho manual (hotkey): segundos antes / depois.
    pub manual_pre_secs: u64,
    pub manual_post_secs: u64,
    /// Duração máxima ao fundir eventos próximos.
    pub max_clip_secs: u64,
    pub fps: u32,
    pub bitrate_kbps: u32,
    /// Altura do vídeo gravado (720, 1080...). 0 = a mesma do jogo. Nunca amplia.
    pub resolution: u32,
    pub manual_enabled: bool,
    pub auto_enabled: bool,
    /// Visual da tela de configuração (um dos de `THEMES`).
    pub theme: String,
    /// Animações da interface (desligar deixa o app mais leve).
    pub animations: bool,
    /// Nome de exibição dos jogos treinados, pela pasta de clips deles.
    pub game_names: std::collections::BTreeMap<String, String>,
    /// Jogos treinados com o reconhecimento por tela ligado (pela pasta de clips).
    pub screen_games_on: Vec<String>,
    /// Grava os dados crus do LoL e do CS2 em %APPDATA%\clutch-replay\raw (depuração).
    pub record_raw: bool,
    /// Avisos na tela no início e no fim da partida.
    pub overlay: OverlayCfg,
    /// Uma subpasta por partida (clips + timeline + match.json).
    pub separate_matches: bool,
    /// Tecla do clip manual (código VK do Windows). 0x77 = F8.
    pub hotkey_vk: i32,
    /// "sistema": atalho registrado no Windows (mais discreto; a tecla NÃO chega ao jogo).
    /// "leitura": consulta o teclado a cada 30 ms (a tecla continua chegando ao jogo).
    pub hotkey_mode: String,
    /// Tecla que marca início e fim de partida nos jogos sem reconhecimento. 0 = desligada.
    pub match_hotkey_vk: i32,
    /// Tecla do clip longo (mais segundos antes). 0 = desligada.
    pub long_hotkey_vk: i32,
    /// Segundos antes no clip longo (limitado pelo buffer).
    pub long_pre_secs: u64,
    /// Tecla que marca um momento sem salvar clip. 0 = desligada.
    pub marker_hotkey_vk: i32,
    /// "auto", "nvidia", "amd" ou "intel".
    pub gpu: String,
    /// Nome do encoder H.264 de hardware. Vazio = o da GPU escolhida.
    pub encoder: String,
    /// Executáveis que você disse que são jogos (gravados com F8 e voz).
    /// Limite de disco para os clips, em GB. 0 = sem limite. Só avisa: nada é apagado.
    pub storage_limit_gb: u32,
    pub custom_games: Vec<String>,
    /// Executáveis que você disse que não são jogos.
    pub ignored_programs: Vec<String>,
    pub cs2_port: u16,
    /// Senha que o CS2 manda junto dos dados (gravada no arquivo de integração). Vazio = não confere
    /// (instalações antigas); a próxima instalação da integração cria uma.
    pub cs2_token: String,
    pub ui_port: u16,
}

impl Default for Config {
    fn default() -> Self {
        let mut c = Self {
            output_dir: default_output_dir(),
            folders: GameFolders::default(),
            pubg: PubgCfg::default(),
            screen_enabled: false,
            triggers: GameTriggers::default(),
            audio: AudioCfg::default(),
            voice: VoiceCfg::default(),
            preset: "equilibrado".into(),
            buffer_secs: 0, pre_secs: 0, post_secs: 0, manual_pre_secs: 0, manual_post_secs: 0,
            max_clip_secs: 0, fps: 0, bitrate_kbps: 0, resolution: 0,
            manual_enabled: true,
            auto_enabled: true,
            theme: "rack-audio".into(),
            animations: true,
            game_names: Default::default(),
            screen_games_on: Vec::new(),
            record_raw: false,
            overlay: OverlayCfg::default(),
            separate_matches: true,
            hotkey_vk: 0x77,
            hotkey_mode: "sistema".into(),
            match_hotkey_vk: 0x78,
            long_hotkey_vk: 0,
            long_pre_secs: 120,
            marker_hotkey_vk: 0,
            gpu: "auto".into(),
            encoder: String::new(),
            storage_limit_gb: 0,
            custom_games: Vec::new(),
            ignored_programs: Vec::new(),
            cs2_port: 3000,
            cs2_token: String::new(),
            ui_port: 7878,
        };
        c.apply_preset("equilibrado");
        c
    }
}

fn default_output_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    match home {
        Some(h) => PathBuf::from(h).join("Videos").join("Clutch Replay"),
        None => PathBuf::from("clips"),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Preset {
    pub name: &'static str,
    pub description: &'static str,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub buffer_secs: u64,
    pub pre_secs: u64,
    pub post_secs: u64,
    pub manual_pre_secs: u64,
    pub manual_post_secs: u64,
    pub max_clip_secs: u64,
}

/// Temas da tela de configuração, na ordem do seletor.
pub const THEMES: [&str; 8] = ["rack-audio", "rack-claro", "grafite-azul", "neve-azul", "floresta", "ambar", "alto-contraste-escuro", "alto-contraste-claro"];

/// O tema novo que substitui um dos 17 antigos (quem já usava um deles passa para o parecido).
/// Nome desconhecido volta ao padrão, o Rack de áudio.
pub fn migrate_theme(old: &str) -> &'static str {
    match old {
        "suico" | "instrumentacao" | "lcd" => "rack-claro",
        "avionica" | "carta-nautica-escuro" | "carta-registro-escuro" | "cartao-perfurado-escuro" | "prancha" => "grafite-azul",
        "carta-nautica" | "carta-registro" | "cartao-perfurado" => "neve-azul",
        "lcd-escuro" => "floresta",
        "instrumentacao-escuro" => "ambar",
        "brutalista-escuro" => "alto-contraste-escuro",
        "brutalista" => "alto-contraste-claro",
        new => THEMES.iter().find(|t| **t == new).copied().unwrap_or("rack-audio"),
    }
}

/// Alturas de saída aceitas (0 = a do jogo).
pub const RESOLUTIONS: [u32; 6] = [0, 480, 720, 900, 1080, 1440];

pub fn presets() -> Vec<Preset> {
    vec![
        Preset { name: "leve", description: "Pouca RAM e GPU: 30 fps, 6 Mbps, buffer de 30 s",
            fps: 30, bitrate_kbps: 6000, buffer_secs: 30, pre_secs: 12, post_secs: 4, manual_pre_secs: 20, manual_post_secs: 4, max_clip_secs: 22 },
        Preset { name: "equilibrado", description: "60 fps, 8 Mbps, buffer de 60 s",
            fps: 60, bitrate_kbps: 8000, buffer_secs: 60, pre_secs: 20, post_secs: 6, manual_pre_secs: 30, manual_post_secs: 6, max_clip_secs: 45 },
        Preset { name: "qualidade", description: "60 fps, 16 Mbps, buffer de 90 s (mais RAM)",
            fps: 60, bitrate_kbps: 16000, buffer_secs: 90, pre_secs: 25, post_secs: 8, manual_pre_secs: 45, manual_post_secs: 8, max_clip_secs: 70 },
    ]
}

impl Config {
    pub fn apply_preset(&mut self, name: &str) -> bool {
        let Some(p) = presets().into_iter().find(|p| p.name == name) else { return false };
        self.preset = p.name.into();
        self.fps = p.fps;
        self.bitrate_kbps = p.bitrate_kbps;
        self.buffer_secs = p.buffer_secs;
        self.pre_secs = p.pre_secs;
        self.post_secs = p.post_secs;
        self.manual_pre_secs = p.manual_pre_secs;
        self.manual_post_secs = p.manual_post_secs;
        self.max_clip_secs = p.max_clip_secs;
        true
    }

    /// Duração máxima efetiva ao fundir eventos: nunca passa do que cabe no buffer.
    pub fn effective_max_clip(&self) -> u64 {
        let post = self.post_secs.max(self.manual_post_secs);
        self.max_clip_secs.min(self.buffer_secs.saturating_sub(post))
    }

    /// Estimativa de RAM do buffer, em MB.
    pub fn buffer_mb(&self) -> u64 {
        self.bitrate_kbps as u64 * self.buffer_secs / 8 / 1000
    }

    /// Lista de problemas; vazia = configuração válida.
    /// O reconhecimento por tela está ligado para este jogo (a chave geral e a dele)?
    pub fn screen_on(&self, game: &str) -> bool {
        self.screen_enabled && self.screen_games_on.iter().any(|g| g.eq_ignore_ascii_case(game))
    }

    pub fn validate(&self) -> Vec<String> {
        let mut e = vec![];
        if self.output_dir.as_os_str().is_empty() {
            e.push("A pasta base não pode ser vazia.".into());
        }
        for (label, name) in [("CS2", &self.folders.cs2), ("LoL", &self.folders.lol), ("PUBG", &self.folders.pubg), ("Outros", &self.folders.other)] {
            if !valid_folder_name(name) {
                e.push(format!("Nome de pasta inválido para {label}: use um nome simples, sem / \\ : * ? \" < > | nem \"..\"."));
            }
        }
        if !THEMES.contains(&self.theme.as_str()) {
            e.push("Tema desconhecido.".into());
        }
        let range = |v: u64, lo: u64, hi: u64, what: &str, e: &mut Vec<String>| {
            if !(lo..=hi).contains(&v) { e.push(format!("{what} deve estar entre {lo} e {hi}.")); }
        };
        range(self.pre_secs, 1, 300, "Segundos antes (automático)", &mut e);
        range(self.post_secs, 1, 300, "Segundos depois (automático)", &mut e);
        range(self.manual_pre_secs, 1, 300, "Segundos antes (manual)", &mut e);
        range(self.manual_post_secs, 1, 300, "Segundos depois (manual)", &mut e);
        range(self.buffer_secs, 10, 600, "Buffer", &mut e);
        range(self.max_clip_secs, 5, 600, "Duração máxima do clip", &mut e);
        range(self.fps as u64, 15, 144, "FPS", &mut e);
        range(self.bitrate_kbps as u64, 1000, 100_000, "Bitrate (kbps)", &mut e);
        if !RESOLUTIONS.contains(&self.resolution) {
            e.push("Resolução deve ser 0 (a do jogo), 480, 720, 900, 1080 ou 1440.".into());
        }
        let need = (self.pre_secs + self.post_secs).max(self.manual_pre_secs + self.manual_post_secs) + 2;
        if self.buffer_secs < need {
            e.push(format!("O buffer ({} s) é menor que o necessário ({need} s = antes + depois + 2 s de margem).", self.buffer_secs));
        }
        if !matches!(self.audio.mode.as_str(), "none" | "game" | "mixer") {
            e.push("Modo de áudio deve ser none, game ou mixer.".into());
        } else if self.audio.mode == "mixer" && self.audio.active_sources().is_empty() {
            e.push("Mixer sem nenhuma fonte ativa: ligue o jogo, o sistema ou o microfone (ou escolha \"sem áudio\").".into());
        }
        for (label, s) in [("jogo", &self.audio.game), ("sistema", &self.audio.system), ("microfone", &self.audio.mic)] {
            if s.volume > 200 { e.push(format!("Volume de {label} deve estar entre 0 e 200.")); }
        }
        if ![96, 128, 160, 192].contains(&self.audio.bitrate_kbps) {
            e.push("Bitrate de áudio deve ser 96, 128, 160 ou 192 kbps.".into());
        }
        if !matches!(self.gpu.as_str(), "auto" | "nvidia" | "amd" | "intel") {
            e.push("GPU deve ser auto, nvidia, amd ou intel.".into());
        }
        if self.cs2_port < 1024 || self.ui_port < 1024 || self.cs2_port == self.ui_port {
            e.push("Portas devem ser ≥ 1024 e diferentes entre si.".into());
        }
        if self.voice.sensitivity > 100 {
            e.push("Sensibilidade da voz deve estar entre 0 e 100.".into());
        }
        let plen = self.voice.phrase.trim().chars().count();
        if plen == 0 || plen > 40 {
            e.push("A frase de voz deve ter de 1 a 40 caracteres.".into());
        }
        if !matches!(self.hotkey_mode.as_str(), "sistema" | "leitura") {
            e.push("Modo do atalho deve ser sistema ou leitura.".into());
        }
        if !(1..=254).contains(&self.hotkey_vk) {
            e.push("Tecla de atalho inválida.".into());
        }
        if ![self.match_hotkey_vk, self.long_hotkey_vk, self.marker_hotkey_vk].iter().all(|k| (0..=254).contains(k)) {
            e.push("Tecla de atalho inválida.".into());
        }
        if !(5..=3600).contains(&self.long_pre_secs) {
            e.push("O clip longo deve voltar entre 5 e 3600 segundos.".into());
        }
        let o = &self.overlay;
        if !CLIP_SOUNDS.contains(&o.clip_sound.as_str()) {
            e.push("Som ao salvar clip inválido.".into());
        }
        if o.volume > 100 {
            e.push("O volume dos sons vai de 0 a 100.".into());
        }
        if !OVERLAY_STYLES.contains(&o.style.as_str()) {
            e.push("Estilo do aviso inválido.".into());
        }
        if !OVERLAY_CORNERS.contains(&o.corner.as_str()) {
            e.push("Canto do aviso inválido.".into());
        }
        if !OVERLAY_SIZES.contains(&o.size.as_str()) {
            e.push("Tamanho do aviso inválido.".into());
        }
        if !(2..=30).contains(&o.secs) {
            e.push("O aviso deve ficar de 2 a 30 segundos na tela.".into());
        }
        if o.margin > 400 {
            e.push("A margem do aviso deve ser de 0 a 400 pixels.".into());
        }
        if !matches!(o.sound.as_str(), "tela-cheia" | "sempre" | "nunca") {
            e.push("Som do aviso deve ser tela-cheia, sempre ou nunca.".into());
        }
        if !(30..=100).contains(&o.opacity) {
            e.push("A opacidade do aviso deve ser de 30 a 100.".into());
        }
        e
    }

    pub fn load(path: &Path) -> anyhow::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(s) => {
                let mut c: Self = toml::from_str(&s)?;
                c.theme = migrate_theme(&c.theme).into();
                Ok(c)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, toml::to_string_pretty(self)?)?;
        Ok(())
    }
}

/// Um único componente de caminho, sem tentativa de escapar da pasta base.
pub fn valid_folder_name(n: &str) -> bool {
    let t = n.trim();
    !t.is_empty()
        && t == n
        && t != "."
        && !t.contains("..")
        && !t.ends_with('.')
        && !t.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control())
}

static DATA_DIR: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);

/// Muda a pasta onde o motor guarda o que não são clips: `config.toml`, `raw/`, `voice/` e `pubg/`.
/// Quem embute o motor no próprio app chama isto (ou passa o caminho ao `Engine::start`, que chama).
pub fn set_data_dir(dir: &std::path::Path) {
    *DATA_DIR.write().unwrap() = Some(dir.to_path_buf());
}

/// Cria o token do CS2 se ainda não houver. Devolve true se criou (salve a configuração).
pub fn ensure_cs2_token(c: &mut Config) -> bool {
    if !c.cs2_token.is_empty() {
        return false;
    }
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for i in 0..2u8 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.write_u32(std::process::id());
        h.write_u8(i);
        out.push_str(&format!("{:016x}", h.finish()));
    }
    c.cs2_token = out;
    true
}

/// Onde fica o config.toml: a pasta definida por [`set_data_dir`], senão
/// `%APPDATA%\clutch-replay` no Windows, senão a pasta atual.
pub fn config_path() -> PathBuf {
    if let Some(d) = DATA_DIR.read().unwrap().as_ref() {
        return d.join("config.toml");
    }
    match std::env::var_os("APPDATA") {
        Some(a) => PathBuf::from(a).join("clutch-replay").join("config.toml"),
        None => PathBuf::from("config.toml"),
    }
}

/// `<base>/<jogo>/<AAAA-MM-DD>`
pub fn clip_dir(cfg: &Config, game: Game, date: chrono::NaiveDate) -> PathBuf {
    cfg.output_dir.join(cfg.folders.for_game(game)).join(date.format("%Y-%m-%d").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_presets_are_valid() {
        assert!(Config::default().validate().is_empty());
        for p in presets() {
            let mut c = Config::default();
            assert!(c.apply_preset(p.name));
            assert!(c.validate().is_empty(), "{}: {:?}", p.name, c.validate());
        }
        assert!(!Config::default().clone().apply_preset("nao-existe"));
    }

    #[test]
    fn folder_per_game_and_day() {
        let c = Config { output_dir: "/base".into(), ..Config::default() };
        let d = chrono::NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        assert_eq!(clip_dir(&c, Game::Cs2, d), PathBuf::from("/base/Counter-Strike 2/2026-12-04"));
        assert_eq!(clip_dir(&c, Game::Manual, d), PathBuf::from("/base/Outros/2026-12-04"));
    }

    #[test]
    fn rejects_path_traversal_and_small_buffer() {
        let mut c = Config::default();
        c.folders.cs2 = "../fora".into();
        c.buffer_secs = 10;
        let e = c.validate();
        assert!(e.iter().any(|m| m.contains("CS2")));
        assert!(e.iter().any(|m| m.contains("buffer")));
        assert!(!valid_folder_name("a/b") && !valid_folder_name("C:") && valid_folder_name("Counter-Strike 2"));
    }

    #[test]
    fn max_clip_never_exceeds_buffer() {
        let mut c = Config::default();
        c.buffer_secs = 40; c.max_clip_secs = 300; c.post_secs = 6; c.manual_post_secs = 10;
        assert_eq!(c.effective_max_clip(), 30);
    }

    #[test]
    fn audio_modes_pick_sources() {
        let mut a = AudioCfg::default();
        assert_eq!(a.active_sources().len(), 1); // game
        a.mode = "none".into();
        assert!(a.active_sources().is_empty());
        a.mode = "mixer".into();
        a.system.enabled = true; a.mic.enabled = true; a.mic.volume = 150; a.game.volume = 80;
        let s = a.active_sources();
        assert_eq!(s.iter().map(|x| x.0).collect::<Vec<_>>(), [SourceKind::Game, SourceKind::System, SourceKind::Mic]);
        assert!((s[0].1 - 0.8).abs() < 1e-6 && (s[2].1 - 1.5).abs() < 1e-6);
    }

    #[test]
    fn audio_validation() {
        let mut c = Config::default();
        c.audio.mode = "mixer".into(); c.audio.game.enabled = false;
        assert!(c.validate().iter().any(|m| m.contains("Mixer sem nenhuma fonte")));
        c.audio.mode = "none".into(); c.audio.bitrate_kbps = 100;
        assert!(c.validate().iter().any(|m| m.contains("Bitrate de áudio")));
    }

    #[test]
    fn temas_antigos_migram_para_um_dos_novos() {
        for old in ["instrumentacao", "carta-registro", "avionica", "cartao-perfurado", "suico", "brutalista", "carta-nautica", "lcd", "prancha", "instrumentacao-escuro", "carta-registro-escuro", "cartao-perfurado-escuro", "suico-escuro", "brutalista-escuro", "carta-nautica-escuro", "lcd-escuro"] {
            assert!(THEMES.contains(&migrate_theme(old)), "{old} não migra");
        }
        assert_eq!(migrate_theme("rack-audio"), "rack-audio");
        assert_eq!(migrate_theme("floresta"), "floresta", "tema novo fica como está");
        assert_eq!(migrate_theme("nome-que-nao-existe"), "rack-audio");
        let dir = std::env::temp_dir().join(format!("cr-theme-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.toml");
        std::fs::write(&file, "theme = \"lcd-escuro\"
").unwrap();
        assert_eq!(Config::load(&file).unwrap().theme, "floresta");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hotkey_mode_validation() {
        let mut c = Config::default();
        assert_eq!(c.hotkey_mode, "sistema", "padrão é o modo mais discreto");
        c.hotkey_mode = "leitura".into();
        assert!(c.validate().is_empty());
        c.hotkey_mode = "outro".into();
        assert!(c.validate().iter().any(|m| m.contains("Modo do atalho")));
    }

    #[test]
    fn voice_validation() {
        let mut c = Config::default();
        assert!(!c.voice.enabled, "voz desligada por padrão");
        c.voice.sensitivity = 150;
        c.voice.phrase = " ".into();
        let e = c.validate();
        assert!(e.iter().any(|m| m.contains("Sensibilidade")) && e.iter().any(|m| m.contains("frase")));
    }

    #[test]
    fn per_game_trigger_filters() {
        let mut t = GameTriggers::default();
        assert!(t.cs2.allows(Kind::Kill) && t.cs2.allows(Kind::MultiKill(3)) && !t.cs2.allows(Kind::Death));
        t.lol.assist = true;
        assert!(t.lol.allows(Kind::Assist) && !t.cs2.allows(Kind::Assist));
        t.lol.enabled = false;
        assert!(!t.lol.allows(Kind::Kill), "interruptor geral do jogo desliga tudo");
        assert!(t.for_game(Game::Manual).is_none());
        assert!(available_triggers(Game::Pubg).contains(&"objective") && available_triggers(Game::Cs2).contains(&"assist") && !available_triggers(Game::Cs2).contains(&"objective"));
    }

    #[test]
    fn screen_recognition_needs_the_master_switch_and_the_game_switch() {
        let mut c = Config::default();
        c.screen_games_on.push("Valorant".into());
        assert!(!c.screen_on("valorant"), "chave geral desligada");
        c.screen_enabled = true;
        assert!(c.screen_on("valorant") && !c.screen_on("outro"));
        assert!(c.animations && !Config::default().screen_on("x"));
    }

    #[test]
    fn toml_roundtrip() {
        let c = Config::default();
        let back: Config = toml::from_str(&toml::to_string_pretty(&c).unwrap()).unwrap();
        assert_eq!(back.fps, c.fps);
        assert_eq!(back.folders, c.folders);
    }
}
