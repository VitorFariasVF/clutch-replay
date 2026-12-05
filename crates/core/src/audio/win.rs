//! Áudio no Windows (WASAPI):
//!  - jogo:    loopback só do processo do jogo (Windows 10 2004+)
//!  - sistema: loopback do dispositivo de saída padrão
//!  - mic:     dispositivo de captura (padrão ou escolhido)
//! Tudo chega em f32 estéreo 48 kHz → mixer → AAC (Media Foundation) → buffer em RAM.
use crate::{
    audio::Device,
    base::clock,
    base::config::{SharedCfg, SourceKind},
    audio::mixer::{self, Mixer},
    clips::mux,
    clips::ring::{AudioPacket, SharedRing},
    triggers::voice,
};
use crate::base::events::{Game, Kind, SharedGame, TriggerEvent};
use anyhow::{anyhow, Result};
use std::{
    sync::{atomic::{AtomicBool, Ordering::Relaxed}, mpsc, Arc},
    time::Duration,
};
use windows::{
    core::*,
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Media::{Audio::*, MediaFoundation::*},
        System::Com::{StructuredStorage::*, *},
        System::Variant::*,
    },
};

/// Atraso do relógio do mixer: dá tempo das fontes entregarem dados.
const LATENCY_US: u64 = 60_000;

fn wave_format() -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
        nChannels: mixer::CHANNELS as u16,
        nSamplesPerSec: mixer::RATE,
        nAvgBytesPerSec: mixer::RATE * 8,
        nBlockAlign: 8,
        wBitsPerSample: 32,
        cbSize: 0,
    }
}

struct Capture {
    _client: IAudioClient,
    cap: IAudioCaptureClient,
}

impl Capture {
    fn start(client: IAudioClient, loopback: bool) -> Result<Self> {
        unsafe {
            let fmt = wave_format();
            let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            if loopback {
                flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
            }
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &fmt, None)?;
            let cap: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok(Self { _client: client, cap })
        }
    }

    /// Anexa em `out` tudo que chegou desde a última leitura.
    fn read(&self, out: &mut Vec<f32>) -> Result<()> {
        unsafe {
            while self.cap.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                self.cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let n = frames as usize * mixer::CHANNELS;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    out.extend(std::iter::repeat(0.0).take(n));
                } else {
                    out.extend_from_slice(std::slice::from_raw_parts(data as *const f32, n));
                }
                self.cap.ReleaseBuffer(frames)?;
            }
            Ok(())
        }
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _op: Ref<'_, IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// Loopback de um processo (e filhos): só ele, ou, com `exclude`, todo o PC menos ele.
fn process_loopback(pid: u32, exclude: bool) -> Result<IAudioClient> {
    unsafe {
        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS::default();
        params.ActivationType = AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK;
        params.Anonymous.ProcessLoopbackParams = AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
            TargetProcessId: pid,
            ProcessLoopbackMode: if exclude { PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE } else { PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE },
        };
        let mut pv = PROPVARIANT::default();
        let inner = &mut *pv.Anonymous.Anonymous;
        inner.vt = VT_BLOB;
        inner.Anonymous.blob = BLOB { cbSize: std::mem::size_of_val(&params) as u32, pBlobData: &mut params as *mut _ as *mut u8 };

        let (tx, rx) = mpsc::channel();
        let handler: IActivateAudioInterfaceCompletionHandler = Done(tx).into();
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&pv), &handler)?;
        rx.recv_timeout(Duration::from_secs(5)).map_err(|_| anyhow!("timeout ativando o áudio do processo"))?;
        let (mut hr, mut unk) = (HRESULT(0), None);
        op.GetActivateResult(&mut hr, &mut unk)?;
        hr.ok()?;
        std::mem::forget(pv); // o blob aponta para `params` na pilha; nada a liberar
        Ok(unk.ok_or_else(|| anyhow!("sem interface de áudio"))?.cast()?)
    }
}

fn endpoint_client(flow: EDataFlow, id: &str) -> Result<IAudioClient> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let dev = if id.is_empty() { en.GetDefaultAudioEndpoint(flow, eConsole)? } else { en.GetDevice(&HSTRING::from(id))? };
        Ok(dev.Activate::<IAudioClient>(CLSCTX_ALL, None)?)
    }
}

pub fn list_capture_devices() -> Vec<Device> {
    let mut out = vec![];
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return out };
        let Ok(coll) = en.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) else { return out };
        for i in 0..coll.GetCount().unwrap_or(0) {
            let Ok(dev) = coll.Item(i) else { continue };
            let Ok(idp) = dev.GetId() else { continue };
            let id = idp.to_string().unwrap_or_default();
            CoTaskMemFree(Some(idp.0 as _));
            let name = dev
                .OpenPropertyStore(STGM_READ)
                .and_then(|ps| ps.GetValue(&PKEY_Device_FriendlyName))
                .and_then(|v| PropVariantToStringAlloc(&v))
                .map(|p| { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s })
                .unwrap_or_else(|_| id.clone());
            out.push(Device { id, name });
        }
    }
    out
}

struct Aac {
    mft: IMFTransform,
    out_size: u32,
}

impl Aac {
    fn new(kbps: u32) -> Result<Self> {
        unsafe {
            let mft: IMFTransform = CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER)?;
            let o = MFCreateMediaType()?;
            o.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            o.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
            o.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            o.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, mixer::RATE)?;
            o.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            o.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, kbps * 125)?;
            o.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 1)?; // ADTS
            o.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?;
            mft.SetOutputType(0, &o, 0)?;
            let i = MFCreateMediaType()?;
            i.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            i.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
            i.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            i.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, mixer::RATE)?;
            i.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
            i.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            i.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, mixer::RATE * 4)?;
            mft.SetInputType(0, &i, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let out_size = mft.GetOutputStreamInfo(0)?.cbSize.max(4096);
            Ok(Self { mft, out_size })
        }
    }

    /// Codifica um quadro PCM; devolve quadros AAC brutos (sem ADTS).
    fn encode(&self, pcm: &[i16], pts_us: u64) -> Result<Vec<Vec<u8>>> {
        unsafe {
            let bytes = std::slice::from_raw_parts(pcm.as_ptr() as *const u8, pcm.len() * 2);
            let buf = MFCreateMemoryBuffer(bytes.len() as u32)?;
            let (mut p, mut max) = (std::ptr::null_mut(), 0u32);
            buf.Lock(&mut p, Some(&mut max), None)?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            buf.Unlock()?;
            buf.SetCurrentLength(bytes.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buf)?;
            // O encoder AAC recusa amostra sem horário (MF_E_NO_SAMPLE_TIMESTAMP). Unidade: 100 ns.
            sample.SetSampleTime(pts_us as i64 * 10)?;
            sample.SetSampleDuration((pcm.len() / mixer::CHANNELS) as i64 * 10_000_000 / mixer::RATE as i64)?;
            self.mft.ProcessInput(0, &sample, 0)?;

            let mut frames = vec![];
            loop {
                let out_sample = MFCreateSample()?;
                out_sample.AddBuffer(&MFCreateMemoryBuffer(self.out_size)?)?;
                let mut out = [MFT_OUTPUT_DATA_BUFFER { pSample: std::mem::ManuallyDrop::new(Some(out_sample)), ..Default::default() }];
                let mut status = 0u32;
                match self.mft.ProcessOutput(0, &mut out, &mut status) {
                    Ok(()) => {
                        let s = std::mem::ManuallyDrop::take(&mut out[0].pSample).ok_or_else(|| anyhow!("sem saída"))?;
                        let b = s.ConvertToContiguousBuffer()?;
                        let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
                        b.Lock(&mut p, None, Some(&mut len))?;
                        let data = std::slice::from_raw_parts(p, len as usize).to_vec();
                        b.Unlock()?;
                        frames.extend(mux::adts_frames(&data).into_iter().map(|f| f.to_vec()));
                    }
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                    Err(e) => return Err(e.into()),
                }
            }
            Ok(frames)
        }
    }
}

/// Roda até `stop`. Erros são só registrados: sem áudio o clip sai mudo, não falha.
pub fn run(cfg: SharedCfg, pid: u32, ring: SharedRing, stop: Arc<AtomicBool>) {
    while !stop.load(Relaxed) {
        let used = layout(&cfg);
        if used.0.is_empty() {
            crate::base::health::status("audio", "Desligado (modo sem áudio)");
        } else {
            crate::base::health::status("audio", "Abrindo as fontes de áudio...");
            if let Err(e) = run_inner(&cfg, pid, &ring, &stop) {
                crate::clog!("[audio] erro: {e}. Os clips sairão sem áudio.");
                crate::base::health::status("audio", &format!("Erro: {e}. Os clips saem sem áudio; veja o log."));
            }
        }
        // Espera o jogo fechar ou as fontes mudarem (aí reabre com a configuração nova).
        while !stop.load(Relaxed) && layout(&cfg) == used {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    crate::base::health::status("audio", "Parado (jogo fechado)");
}

/// O que obriga a reabrir o áudio: fontes ligadas, dispositivos e qualidade (volume muda ao vivo).
fn layout(cfg: &SharedCfg) -> (Vec<String>, u32) {
    let a = cfg.read().unwrap().audio.clone();
    (a.active_sources().iter().map(|(k, _, dev)| format!("{k:?} {dev}")).collect(), a.bitrate_kbps)
}

fn run_inner(cfg: &SharedCfg, pid: u32, ring: &SharedRing, stop: &AtomicBool) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
    }
    let audio = cfg.read().unwrap().audio.clone();
    let sources = audio.active_sources();
    let mut caps: Vec<Option<Capture>> = vec![];
    let loopback = |c: Result<IAudioClient>| c.and_then(|c| Capture::start(c, true));
    let whole_pc = || loopback(endpoint_client(eRender, ""));
    let with_system = sources.iter().any(|s| s.0 == SourceKind::System);
    // Jogo e sistema juntos: o sistema grava "tudo menos o jogo", senão o jogo entraria duas vezes.
    let mut game_apart = false;
    for (kind, _, dev) in &sources {
        let cap = match kind {
            SourceKind::Game => match loopback(process_loopback(pid, false)) {
                Ok(c) => {
                    game_apart = true;
                    Ok(c)
                }
                // Com o sistema ligado, o jogo já vem por ele.
                Err(e) if with_system => Err(e),
                Err(e) => {
                    crate::clog!("[audio] áudio só do jogo falhou ({e:?}); usando o áudio do sistema no lugar");
                    whole_pc()
                }
            },
            SourceKind::System if game_apart => loopback(process_loopback(pid, true)).or_else(|e| {
                crate::clog!("[audio] não consegui separar o jogo do sistema ({e:?}); gravando o PC inteiro");
                // O jogo vem dentro do PC inteiro: a fonte própria sairia em dobro.
                if let Some(i) = sources.iter().position(|s| s.0 == SourceKind::Game) {
                    caps[i] = None;
                }
                whole_pc()
            }),
            SourceKind::System => whole_pc(),
            SourceKind::Mic => endpoint_client(eCapture, dev).and_then(|c| Capture::start(c, false)),
        };
        match cap {
            Ok(c) => caps.push(Some(c)),
            Err(e) => { crate::clog!("[audio] fonte {kind:?} indisponível (pid {pid}): {e:?}"); caps.push(None); }
        }
    }
    if caps.iter().all(Option::is_none) {
        return Err(anyhow!("nenhuma fonte de áudio pôde ser aberta"));
    }
    let aac = Aac::new(audio.bitrate_kbps)?;
    let open: Vec<String> = sources.iter().zip(&caps).filter(|(_, c)| c.is_some()).map(|((k, _, _), _)| format!("{k:?}")).collect();
    crate::clog!("[audio] gravando: {}", open.join(", "));
    crate::base::health::status("audio", &format!("Gravando ({})", open.join(", ")));
    let mut got_sound = false;
    let mut mx = Mixer::new(sources.len());
    for (i, (_, gain, _)) in sources.iter().enumerate() {
        mx.set_gain(i, *gain);
    }

    let anchor = clock::now_us();
    let mut produced: u64 = 0; // amostras já enviadas ao encoder
    let mut buf = Vec::new();
    // Picos desde a última publicação: um por fonte e, no fim, a mistura que vai para o clip.
    let mut peaks = vec![0f32; sources.len() + 1];
    let mut last_levels = std::time::Instant::now();
    let mut last_gain_check = std::time::Instant::now();
    let used = layout(cfg);
    while !stop.load(Relaxed) && layout(cfg) == used {
        // Volumes e mudo valem ao vivo.
        if last_gain_check.elapsed() > Duration::from_millis(500) {
            last_gain_check = std::time::Instant::now();
            let now = cfg.read().unwrap().audio.active_sources();
            for (i, (kind, _, _)) in sources.iter().enumerate() {
                mx.set_gain(i, now.iter().find(|n| n.0 == *kind).map(|n| n.1).unwrap_or(0.0));
            }
        }
        for (i, cap) in caps.iter_mut().enumerate() {
            let Some(c) = cap else { continue };
            buf.clear();
            if let Err(e) = c.read(&mut buf) {
                crate::clog!("[audio] fonte {:?} caiu: {e}", sources[i].0);
                *cap = None;
                continue;
            }
            if !got_sound && buf.iter().any(|x| x.abs() > 1e-4) {
                got_sound = true;
                crate::clog!("[audio] chegou som da fonte {:?}", sources[i].0);
            }
            let gain = mx.gain(i);
            peaks[i] = buf.iter().fold(peaks[i], |m, x| m.max(x.abs() * gain));
            mx.push(i, &buf);
        }
        let elapsed = clock::now_us().saturating_sub(anchor);
        while produced * 1_000_000 / mixer::RATE as u64 + LATENCY_US <= elapsed {
            let pts = anchor + produced * 1_000_000 / mixer::RATE as u64;
            let pcm = mx.mix();
            let out = peaks.len() - 1;
            peaks[out] = pcm.iter().fold(peaks[out], |m, &x| m.max(x.unsigned_abs() as f32 / 32767.0));
            for f in aac.encode(&pcm, pts)? {
                ring.lock().unwrap().push_audio(AudioPacket { data: f, pts_us: pts });
            }
            produced += mixer::CHUNK as u64;
        }
        if last_levels.elapsed() >= Duration::from_millis(100) {
            last_levels = std::time::Instant::now();
            let names = sources.iter().map(|(k, _, _)| format!("{k:?}")).chain(["Mix".to_string()]);
            crate::base::health::set_levels(names.zip(peaks.iter().copied()).collect());
            peaks.fill(0.0);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// Grava `secs` do microfone para treinar a frase de voz (mono 16 kHz).
pub fn record_mic(device: &str, secs: f32) -> Result<Vec<f32>> {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let cap = Capture::start(endpoint_client(eCapture, device)?, false)?;
    let (mut raw, end) = (Vec::new(), std::time::Instant::now() + Duration::from_secs_f32(secs));
    while std::time::Instant::now() < end {
        cap.read(&mut raw)?;
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(voice::downmix_16k(&raw))
}

/// Gatilho por voz: escuta o microfone SÓ enquanto o jogo estiver aberto (`stop` desliga)
/// e a configuração tiver a voz ligada e um modelo treinado. Áudio só em memória.
pub fn run_voice(cfg: SharedCfg, game: SharedGame, tx: std::sync::mpsc::Sender<TriggerEvent>, stop: Arc<AtomicBool>) {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    while !stop.load(Relaxed) {
        let v = cfg.read().unwrap().voice.clone();
        let model = voice::model_path(&voice::voice_dir());
        if !v.enabled || !model.exists() {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        if let Err(e) = listen(&cfg, &game, &tx, &stop, &v, &model) {
            crate::clog!("[voz] erro: {e}; tentando de novo em 5 s");
            std::thread::sleep(Duration::from_secs(5));
        }
    }
}

fn listen(
    cfg: &SharedCfg,
    game: &SharedGame,
    tx: &std::sync::mpsc::Sender<TriggerEvent>,
    stop: &AtomicBool,
    v: &crate::base::config::VoiceCfg,
    model: &std::path::Path,
) -> Result<()> {
    let cap = Capture::start(endpoint_client(eCapture, &v.device)?, false)?;
    let mut det = voice::Detector::new(model, v.sensitivity)?;
    crate::clog!("[voz] ouvindo a frase \"{}\"", v.phrase);
    let (mut raw, mut carry) = (Vec::new(), Vec::new());
    let mut last_hit = std::time::Instant::now() - Duration::from_secs(60);
    while !stop.load(Relaxed) {
        let now = cfg.read().unwrap().voice.clone();
        if !now.enabled || now.device != v.device || now.sensitivity != v.sensitivity {
            return Ok(()); // recarrega com a configuração nova
        }
        raw.clear();
        cap.read(&mut raw)?;
        carry.extend_from_slice(&raw);
        let n = carry.len() / 6 * 6; // 6 amostras f32 = 3 quadros estéreo → 1 amostra de 16 kHz
        if n > 0 && det.feed(&voice::downmix_16k(&carry[..n])) && last_hit.elapsed() > Duration::from_secs(4) {
            last_hit = std::time::Instant::now();
            let g = game.lock().unwrap().unwrap_or(Game::Manual);
            let _ = tx.send(TriggerEvent::now(g, Kind::Voice));
        }
        carry.drain(..n);
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}
