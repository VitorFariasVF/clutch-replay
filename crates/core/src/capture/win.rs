#![allow(non_upper_case_globals)]
//! Captura (Windows Graphics Capture) + conversão BGRA→NV12 na GPU
//! (D3D11 Video Processor) + encoder H.264 por hardware (Media Foundation).
//! O frame nunca passa pela CPU: só os pacotes já codificados chegam à RAM.
use crate::clips::ring::{Packet, SharedRing};
use anyhow::{anyhow, Result};
use windows::{
    core::{factory, Interface},
    Graphics::{Capture::*, DirectX::DirectXPixelFormat, DirectX::Direct3D11::IDirect3DDevice},
    Win32::{
        Foundation::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
        Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*, Dxgi::*, Gdi::*},
        Media::MediaFoundation::*,
        System::{Com::*, Variant::*, WinRT::{Direct3D11::*, Graphics::Capture::*}},
    },
};

#[derive(Clone)]
pub struct Settings {
    /// Encoder pedido pelo nome; vazio ou ausente = o do fabricante da GPU.
    pub encoder: String,
    pub fps: u32,
    pub bitrate_bps: u32,
    /// Altura de saída (0 = a do jogo).
    pub resolution: u32,
    pub adapter: Option<usize>,
    pub vendor_kw: &'static str,
    /// Processo do jogo: a gravação recorta a área da janela dele (sem o desktop em volta).
    pub pid: u32,
}

fn u32_variant(v: u32) -> VARIANT {
    let mut var = VARIANT::default();
    unsafe {
        let inner = &mut var.Anonymous.Anonymous;
        inner.vt = VT_UI4;
        inner.Anonymous.ulVal = v;
    }
    var
}

fn pack(w: u32, h: u32) -> u64 { ((w as u64) << 32) | h as u64 }

/// Roda para sempre (ou até erro): captura o monitor principal e empurra
/// pacotes H.264 em `ring`. `stop` encerra o laço.
pub fn run(s: Settings, ring: SharedRing, stop: &std::sync::atomic::AtomicBool, sink: crate::triggers::pubg::SmallSink, changed: &dyn Fn() -> bool) -> Result<()> {
    use std::sync::atomic::Ordering::Relaxed;
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;

        // --- D3D11 ---
        let (mut dev, mut ctx) = (None, None);
        let adapter: Option<IDXGIAdapter> = s.adapter
            .and_then(|i| crate::capture::gpu::adapters().into_iter().find(|(a, _)| a.index == i))
            .and_then(|(_, a)| a.cast().ok());
        D3D11CreateDevice(adapter.as_ref(),
            if adapter.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE }, HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT, None,
            D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
        let (dev, ctx) = (dev.ok_or(anyhow!("sem D3D11"))?, ctx.ok_or(anyhow!("sem ctx"))?);
        let _ = dev.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
        let dxgi: IDXGIDevice = dev.cast()?;
        let winrt_dev: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;

        // --- Captura do monitor onde está o jogo, recortada na janela dele ---
        // Se o jogo roda numa resolução menor que a do monitor (janela ou sem bordas), o recorte
        // tira o desktop que aparecia em volta. Em tela cheia o recorte é o monitor inteiro.
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let t_wait = std::time::Instant::now();
        let mut prev = None;
        let found = loop {
            let cur = game_area(s.pid);
            if cur.is_some() && cur == prev { break cur; }
            if t_wait.elapsed() > std::time::Duration::from_secs(8) || stop.load(Relaxed) { break cur; }
            prev = cur;
            std::thread::sleep(std::time::Duration::from_millis(500));
        };
        let (hmon, mut crop, start_monitor) = match found {
            Some((m, c, ms)) => (HMONITOR(m as *mut _), c, ms),
            None => (MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY), None, (0, 0)),
        };
        let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForMonitor(hmon)?;
        let size = item.Size()?;
        let (w, h) = match crop {
            Some([l, t, r, b]) => (((r - l) as u32) & !1, ((b - t) as u32) & !1),
            None => ((size.Width as u32) & !1, (size.Height as u32) & !1), // NV12 exige par
        };
        let (ow, oh) = crate::capture::output_size(w, h, s.resolution);
        crate::clog!("[rec] saída do vídeo: {ow}x{oh}");
        crate::clog!("[rec] área gravada: {w}x{h} (monitor {}x{}, recorte {:?})", size.Width, size.Height, crop);
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt_dev, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture()?;

        // --- Conversor de cor na GPU ---
        let vdev: ID3D11VideoDevice = dev.cast()?;
        let vctx: ID3D11VideoContext = ctx.cast()?;
        let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputWidth: size.Width as u32, InputHeight: size.Height as u32,
            OutputWidth: ow, OutputHeight: oh,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED, ..Default::default()
        };
        let venum = vdev.CreateVideoProcessorEnumerator(&desc)?;
        let vproc = vdev.CreateVideoProcessor(&venum, 0)?;
        set_crop(&vctx, &vproc, crop);
        let mut nv12 = None;
        dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC {
            Width: ow, Height: oh, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default()
        }, None, Some(&mut nv12))?;
        let nv12 = nv12.ok_or(anyhow!("sem textura NV12"))?;
        let mut out_view = None;
        vdev.CreateVideoProcessorOutputView(&nv12, &venum,
            &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() }, Some(&mut out_view))?;
        let out_view = out_view.ok_or(anyhow!("sem output view"))?;

        // --- Encoder H.264 por hardware ---
        // Usa o encoder do mesmo fabricante da GPU escolhida (importante em notebooks com 2 GPUs).
        let encoders = crate::capture::gpu::enum_encoders();
        let kw = s.vendor_kw;
        let (name, act) = encoders.iter().find(|(n, _)| *n == s.encoder)
            .or_else(|| encoders.iter().find(|(n, _)| !kw.is_empty() && n.to_lowercase().contains(kw)))
            .or(encoders.first())
            .ok_or_else(|| anyhow!("nenhum encoder H.264 de hardware encontrado"))?;
        crate::clog!("[rec] encoder: {name}");
        let mft: IMFTransform = act.ActivateObject()?;

        let attrs = mft.GetAttributes()?;
        attrs.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
        let (mut token, mut mgr) = (0u32, None);
        MFCreateDXGIDeviceManager(&mut token, &mut mgr)?;
        let mgr = mgr.ok_or(anyhow!("sem device manager"))?;
        mgr.ResetDevice(&dev, token)?;
        mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, mgr.as_raw() as usize)?;

        let codec: ICodecAPI = mft.cast()?;
        let _ = codec.SetValue(&CODECAPI_AVLowLatencyMode, &u32_variant(1));
        let _ = codec.SetValue(&CODECAPI_AVEncMPVGOPSize, &u32_variant(s.fps * 2)); // keyframe a cada 2 s
        let _ = codec.SetValue(&CODECAPI_AVEncCommonRateControlMode, &u32_variant(eAVEncCommonRateControlMode_UnconstrainedVBR.0 as u32));
        let _ = codec.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &u32_variant(0));

        let out_t = MFCreateMediaType()?;
        out_t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        out_t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        out_t.SetUINT32(&MF_MT_AVG_BITRATE, s.bitrate_bps)?;
        out_t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        out_t.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
        out_t.SetUINT64(&MF_MT_FRAME_SIZE, pack(ow, oh))?;
        out_t.SetUINT64(&MF_MT_FRAME_RATE, pack(s.fps, 1))?;
        out_t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
        mft.SetOutputType(0, &out_t, 0)?;
        let in_t = MFCreateMediaType()?;
        in_t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        in_t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        in_t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        in_t.SetUINT64(&MF_MT_FRAME_SIZE, pack(ow, oh))?;
        in_t.SetUINT64(&MF_MT_FRAME_RATE, pack(s.fps, 1))?;
        in_t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
        mft.SetInputType(0, &in_t, 0)?;
        mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0)?;
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        let events: IMFMediaEventGenerator = mft.cast()?;

        // --- Quadro reduzido (640x360) para o reconhecimento de avisos do PUBG ---
        // A GPU reduz e converte; só ~1 MB chega à CPU, e só quando o recurso está ativo.
        let small_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputWidth: size.Width as u32, InputHeight: size.Height as u32,
            OutputWidth: crate::triggers::pubg::W as u32, OutputHeight: crate::triggers::pubg::H as u32,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED, ..Default::default()
        };
        let venum_s = vdev.CreateVideoProcessorEnumerator(&small_desc)?;
        let vproc_s = vdev.CreateVideoProcessor(&venum_s, 0)?;
        set_crop(&vctx, &vproc_s, crop);
        let mut last_area = std::time::Instant::now();
        let tex_desc = |usage: D3D11_USAGE, bind: u32, cpu: u32| D3D11_TEXTURE2D_DESC {
            Width: crate::triggers::pubg::W as u32, Height: crate::triggers::pubg::H as u32, MipLevels: 1, ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: usage, BindFlags: bind, CPUAccessFlags: cpu, ..Default::default()
        };
        let (mut small, mut staging_a, mut staging_b) = (None, None, None);
        dev.CreateTexture2D(&tex_desc(D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0 as u32, 0), None, Some(&mut small))?;
        dev.CreateTexture2D(&tex_desc(D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32), None, Some(&mut staging_a))?;
        dev.CreateTexture2D(&tex_desc(D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32), None, Some(&mut staging_b))?;
        let small = small.ok_or(anyhow!("sem textura reduzida"))?;
        // Duas texturas de leitura: a cópia de agora só é lida no ciclo seguinte. Ler logo depois de
        // copiar faz a CPU esperar a GPU terminar e travava a captura do jogo.
        let staging = [staging_a.ok_or(anyhow!("sem textura de staging"))?, staging_b.ok_or(anyhow!("sem textura de staging"))?];
        let mut pending: Option<usize> = None;
        let mut next = 0usize;
        let mut out_view_s = None;
        vdev.CreateVideoProcessorOutputView(&small, &venum_s, &D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() }, Some(&mut out_view_s))?;
        let out_view_s = out_view_s.ok_or(anyhow!("sem output view reduzida"))?;
        let mut last_small = std::time::Instant::now();

        // --- Laço principal: o encoder (assíncrono) pede entrada e entrega saída ---
        let t0 = std::time::Instant::now();
        // Medição para o log: quadros por segundo entregues ao encoder e tempo de espera por quadro.
        let (mut stat_t, mut stat_n, mut stat_wait) = (std::time::Instant::now(), 0u32, std::time::Duration::ZERO);
        crate::clog!("[rec] captura iniciada: {} fps pedidos, {} kbps", s.fps, s.bitrate_bps / 1000);
        let mut next_due = 0i64;
        // O encoder conta o GOP em quadros, e a captura só entrega quadro quando a tela muda: numa tela
        // parada os quadros-chave ficavam a dezenas de segundos um do outro. Pedimos um a cada 2 s.
        let (mut last_key, mut forced) = (std::time::Instant::now(), std::time::Instant::now());
        let mut last_check = std::time::Instant::now();
        // Mudança de monitor, de resolução ou de tamanho da janela vista há pouco, e desde quando.
        // O Windows avisa pelo ContentSize que a imagem do monitor mudou de tamanho (o jogo trocou a
        // resolução da tela): o buffer antigo fica com a imagem num canto e o resto preto.
        let mut content_changed: Option<std::time::Instant> = None;
        let mut geometry_change: Option<((usize, Option<(i32, i32)>, (i32, i32)), std::time::Instant)> = None;
        while !stop.load(Relaxed) {
            let ev = events.GetEvent(MF_EVENT_FLAG_NONE)?;
            match MF_EVENT_TYPE(ev.GetType()? as i32) {
                METransformNeedInput => {
                    // Espera o próximo frame da captura (sem busy-loop).
                    let wait_start = std::time::Instant::now();
                    let frame = loop {
                        if stop.load(Relaxed) { return Ok(()); }
                        // Vídeo mudou na configuração: sai para o chamador reabrir com os valores novos.
                        if last_check.elapsed() >= std::time::Duration::from_secs(1) {
                            last_check = std::time::Instant::now();
                            if changed() { let _ = session.Close(); return Ok(()); }
                        }
                        if let Ok(f) = pool.TryGetNextFrame() {
                            // A captura segue o monitor; descarta o que passa do FPS pedido.
                            if crate::capture::take_frame(f.SystemRelativeTime()?.Duration, &mut next_due, s.fps) { break f; }
                            continue;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    };
                    stat_wait += wait_start.elapsed();
                    stat_n += 1;
                    let content = frame.ContentSize()?;
                    if (content.Width, content.Height) != (size.Width, size.Height) {
                        let since = *content_changed.get_or_insert_with(std::time::Instant::now);
                        if since.elapsed() >= std::time::Duration::from_secs(1) {
                            crate::clog!("[rec] a imagem do monitor agora tem {}x{} (a captura abriu com {}x{}); reabrindo", content.Width, content.Height, size.Width, size.Height);
                            ring.lock().unwrap().clear_video();
                            let _ = session.Close();
                            return Ok(());
                        }
                    } else {
                        content_changed = None;
                    }
                    if stat_t.elapsed() >= std::time::Duration::from_secs(30) {
                        let secs = stat_t.elapsed().as_secs_f64();
                        crate::clog!("[rec] {:.1} quadros/s; espera média por quadro da captura {:.1} ms", stat_n as f64 / secs, stat_wait.as_secs_f64() * 1000.0 / stat_n.max(1) as f64);
                        (stat_t, stat_n, stat_wait) = (std::time::Instant::now(), 0, std::time::Duration::ZERO);
                    }
                    // Acompanha a janela (movida ou redimensionada) uma vez por segundo.
                    if last_area.elapsed() >= std::time::Duration::from_secs(1) {
                        last_area = std::time::Instant::now();
                        if let Some((m, c, monitor)) = game_area(s.pid) {
                            let size_of = |c: Option<[i32; 4]>| c.map(|[l, t, r, b]| (r - l, b - t));
                            if m == hmon.0 as usize && monitor == start_monitor && size_of(c) == size_of(crop) {
                                // Só a posição da janela mudou: acompanha sem reabrir.
                                geometry_change = None;
                                if c != crop {
                                    crop = c;
                                    set_crop(&vctx, &vproc, crop);
                                    set_crop(&vctx, &vproc_s, crop);
                                }
                            } else {
                                // O jogo trocou de resolução, de monitor ou de tamanho de janela depois que a gravação
                                // abriu: o vídeo precisa nascer de novo no tamanho certo, senão a imagem sai pequena
                                // num quadro preto. Espera 2 s estáveis para não reabrir ao arrastar a janela.
                                let now = (m, size_of(c), monitor);
                                match geometry_change {
                                    Some((seen, since)) if seen == now => {
                                        if since.elapsed() >= std::time::Duration::from_secs(2) {
                                            crate::clog!("[rec] o jogo mudou de tela ou de tamanho ({:?} → {:?}, monitor {:?} → {:?}); reabrindo a captura", size_of(crop), size_of(c), start_monitor, monitor);
                                            ring.lock().unwrap().clear_video();
                                            let _ = session.Close();
                                            return Ok(());
                                        }
                                    }
                                    _ => geometry_change = Some((now, std::time::Instant::now())),
                                }
                            }
                        }
                    }
                    let surf = frame.Surface()?;
                    let tex: ID3D11Texture2D = surf.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
                    blt(&vdev, &vctx, &venum, &vproc, &out_view, &tex)?;
                    // Quadro reduzido para o PUBG: ~4x por segundo, só se o recurso estiver ativo.
                    if sink.active.load(Relaxed) && last_small.elapsed() >= std::time::Duration::from_millis(250) {
                        last_small = std::time::Instant::now();
                        if let Some(i) = pending.take() {
                            match read_small(&ctx, &staging[i]) {
                                Ok(g) => { let _ = sink.tx.try_send(g); } // fila cheia = descarta
                                Err(e) => crate::clog!("[tela] falha ao ler quadro reduzido: {e}"),
                            }
                        }
                        match queue_small(&vdev, &vctx, &ctx, &venum_s, &vproc_s, &out_view_s, &small, &staging[next], &tex) {
                            Ok(()) => { pending = Some(next); next ^= 1; }
                            Err(e) => crate::clog!("[tela] falha ao reduzir o quadro: {e}"),
                        }
                    }
                    let buf = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, &nv12, 0, false)?;
                    let sample = MFCreateSample()?;
                    sample.AddBuffer(&buf)?;
                    sample.SetSampleTime(frame.SystemRelativeTime()?.Duration)?; // unidades de 100 ns
                    sample.SetSampleDuration(10_000_000 / s.fps as i64)?;
                    if last_key.elapsed() >= std::time::Duration::from_secs(2) && forced.elapsed() >= std::time::Duration::from_secs(1) {
                        forced = std::time::Instant::now();
                        let _ = codec.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &u32_variant(1));
                    }
                    mft.ProcessInput(0, &sample, 0)?;
                }
                METransformHaveOutput => {
                    let mut out = [MFT_OUTPUT_DATA_BUFFER::default()];
                    let mut status = 0u32;
                    if mft.ProcessOutput(0, &mut out, &mut status).is_err() { continue; }
                    let Some(sample) = out[0].pSample.take() else { continue };
                    let key = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
                    if key {
                        last_key = std::time::Instant::now();
                    }
                    let pts_us = (sample.GetSampleTime()? / 10) as u64;
                    let buf = sample.ConvertToContiguousBuffer()?;
                    let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
                    buf.Lock(&mut p, None, Some(&mut len))?;
                    let data = std::slice::from_raw_parts(p, len as usize).to_vec();
                    buf.Unlock()?;
                    ring.lock().unwrap().push(Packet { data, pts_us, key });
                }
                _ => {}
            }
        }
        let _ = (t0, session.Close());
        Ok(())
    }
}


/// Define a área da entrada que vira vídeo (`None` = tudo).
unsafe fn set_crop(vctx: &ID3D11VideoContext, vproc: &ID3D11VideoProcessor, crop: Option<[i32; 4]>) {
    match crop {
        Some([left, top, right, bottom]) => vctx.VideoProcessorSetStreamSourceRect(vproc, 0, true, Some(&RECT { left, top, right, bottom })),
        None => vctx.VideoProcessorSetStreamSourceRect(vproc, 0, false, None),
    }
}

/// Maior janela visível do processo (sem dona, não minimizada).
unsafe fn game_window(pid: u32) -> Option<HWND> {
    struct St { pid: u32, best: HWND, area: i64 }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> windows_core::BOOL {
        let st = &mut *(l.0 as *mut St);
        let mut p = 0u32;
        GetWindowThreadProcessId(h, Some(&mut p));
        if p != st.pid || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() { return true.into(); }
        if GetWindow(h, GW_OWNER).is_ok_and(|o| !o.0.is_null()) { return true.into(); }
        let mut r = RECT::default();
        if GetClientRect(h, &mut r).is_err() { return true.into(); }
        let a = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
        if a > st.area { st.area = a; st.best = h; }
        true.into()
    }
    let mut st = St { pid, best: HWND::default(), area: 0 };
    let _ = EnumWindows(Some(cb), LPARAM(&mut st as *mut St as isize));
    if st.best.0.is_null() { None } else { Some(st.best) }
}

/// Monitor da janela do jogo e o recorte (em pixels do monitor) da área útil dela.
/// Recorte `None` = monitor inteiro (jogo em tela cheia ou janela pequena demais para ser o jogo).
unsafe fn game_area(pid: u32) -> Option<(usize, Option<[i32; 4]>, (i32, i32))> {
    let h = game_window(pid)?;
    let mut r = RECT::default();
    GetClientRect(h, &mut r).ok()?;
    let mut tl = POINT { x: r.left, y: r.top };
    if !ClientToScreen(h, &mut tl).as_bool() { return None; }
    let hmon = MonitorFromWindow(h, MONITOR_DEFAULTTOPRIMARY);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !GetMonitorInfoW(hmon, &mut mi).as_bool() { return None; }
    let m = mi.rcMonitor;
    let (mw, mh) = (m.right - m.left, m.bottom - m.top);
    let l = (tl.x.max(m.left) - m.left) & !1;
    let t = (tl.y.max(m.top) - m.top) & !1;
    let rt = (tl.x + (r.right - r.left)).min(m.right) - m.left;
    let bt = (tl.y + (r.bottom - r.top)).min(m.bottom) - m.top;
    let (cw, ch) = ((rt - l) & !1, (bt - t) & !1);
    if cw < 320 || ch < 180 || (cw as i64 * ch as i64) * 100 >= (mw as i64 * mh as i64) * 97 {
        return Some((hmon.0 as usize, None, (mw, mh)));
    }
    Some((hmon.0 as usize, Some([l, t, l + cw, t + ch]), (mw, mh)))
}

/// Converte `src` para o alvo do processador de vídeo. Libera a view de entrada ao final
/// (antes ela era criada a cada frame sem ser liberada: vazamento de referência COM).
unsafe fn blt(
    vdev: &ID3D11VideoDevice, vctx: &ID3D11VideoContext, venum: &ID3D11VideoProcessorEnumerator,
    vproc: &ID3D11VideoProcessor, out_view: &ID3D11VideoProcessorOutputView, src: &ID3D11Texture2D,
) -> Result<()> {
    let mut in_view = None;
    vdev.CreateVideoProcessorInputView(src, venum, &D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
        ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, ..Default::default() }, Some(&mut in_view))?;
    let mut streams = [D3D11_VIDEO_PROCESSOR_STREAM {
        Enable: true.into(), pInputSurface: std::mem::ManuallyDrop::new(in_view), ..Default::default() }];
    let r = vctx.VideoProcessorBlt(vproc, out_view, 0, &streams);
    std::mem::ManuallyDrop::drop(&mut streams[0].pInputSurface);
    Ok(r?)
}

/// Reduz o frame na GPU para 640x360 e pede a cópia para a memória de leitura (sem esperar).
#[allow(clippy::too_many_arguments)]
unsafe fn queue_small(
    vdev: &ID3D11VideoDevice, vctx: &ID3D11VideoContext, ctx: &ID3D11DeviceContext,
    venum: &ID3D11VideoProcessorEnumerator, vproc: &ID3D11VideoProcessor, out_view: &ID3D11VideoProcessorOutputView,
    small: &ID3D11Texture2D, staging: &ID3D11Texture2D, src: &ID3D11Texture2D,
) -> Result<()> {
    blt(vdev, vctx, venum, vproc, out_view, src)?;
    ctx.CopyResource(staging, small);
    Ok(())
}

/// Lê a cópia pedida no ciclo anterior e converte para cinza.
unsafe fn read_small(ctx: &ID3D11DeviceContext, staging: &ID3D11Texture2D) -> Result<crate::triggers::pubg::Gray> {
    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
    ctx.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
    let (w, h) = (crate::triggers::pubg::W, crate::triggers::pubg::H);
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        let row = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w * 4);
        for x in 0..w {
            let (b, g, r) = (row[x * 4] as u32, row[x * 4 + 1] as u32, row[x * 4 + 2] as u32);
            px.push(((r * 299 + g * 587 + b * 114) / 1000) as u8);
        }
    }
    ctx.Unmap(staging, 0);
    Ok(crate::triggers::pubg::Gray { w, h, px })
}
