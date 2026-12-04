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
        Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*, Dxgi::*, Gdi::*},
        Media::MediaFoundation::*,
        System::{Com::*, Variant::*, WinRT::{Direct3D11::*, Graphics::Capture::*}},
    },
};

#[derive(Clone, Copy)]
pub struct Settings {
    pub fps: u32,
    pub bitrate_bps: u32,
    pub adapter: Option<usize>,
    pub vendor_kw: &'static str,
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
pub fn run(s: Settings, ring: SharedRing, stop: &std::sync::atomic::AtomicBool, sink: crate::triggers::pubg::SmallSink) -> Result<()> {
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

        // --- Captura do monitor principal ---
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForMonitor(hmon)?;
        let size = item.Size()?;
        let (w, h) = ((size.Width as u32) & !1, (size.Height as u32) & !1); // NV12 exige par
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
            OutputWidth: w, OutputHeight: h,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED, ..Default::default()
        };
        let venum = vdev.CreateVideoProcessorEnumerator(&desc)?;
        let vproc = vdev.CreateVideoProcessor(&venum, 0)?;
        let mut nv12 = None;
        dev.CreateTexture2D(&D3D11_TEXTURE2D_DESC {
            Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_NV12,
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
        let (_, act) = encoders.iter().find(|(n, _)| !kw.is_empty() && n.to_lowercase().contains(kw))
            .or(encoders.first())
            .ok_or_else(|| anyhow!("nenhum encoder H.264 de hardware encontrado"))?;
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
        out_t.SetUINT64(&MF_MT_FRAME_SIZE, pack(w, h))?;
        out_t.SetUINT64(&MF_MT_FRAME_RATE, pack(s.fps, 1))?;
        out_t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
        mft.SetOutputType(0, &out_t, 0)?;
        let in_t = MFCreateMediaType()?;
        in_t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        in_t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        in_t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        in_t.SetUINT64(&MF_MT_FRAME_SIZE, pack(w, h))?;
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
        let tex_desc = |usage: D3D11_USAGE, bind: u32, cpu: u32| D3D11_TEXTURE2D_DESC {
            Width: crate::triggers::pubg::W as u32, Height: crate::triggers::pubg::H as u32, MipLevels: 1, ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: usage, BindFlags: bind, CPUAccessFlags: cpu, ..Default::default()
        };
        let (mut small, mut staging) = (None, None);
        dev.CreateTexture2D(&tex_desc(D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET.0 as u32, 0), None, Some(&mut small))?;
        dev.CreateTexture2D(&tex_desc(D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32), None, Some(&mut staging))?;
        let (small, staging) = (small.ok_or(anyhow!("sem textura reduzida"))?, staging.ok_or(anyhow!("sem textura de staging"))?);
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
        while !stop.load(Relaxed) {
            let ev = events.GetEvent(MF_EVENT_FLAG_NONE)?;
            match MF_EVENT_TYPE(ev.GetType()? as i32) {
                METransformNeedInput => {
                    // Espera o próximo frame da captura (sem busy-loop).
                    let wait_start = std::time::Instant::now();
                    let frame = loop {
                        if stop.load(Relaxed) { return Ok(()); }
                        if let Ok(f) = pool.TryGetNextFrame() { break f; }
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    };
                    stat_wait += wait_start.elapsed();
                    stat_n += 1;
                    if stat_t.elapsed() >= std::time::Duration::from_secs(30) {
                        let secs = stat_t.elapsed().as_secs_f64();
                        crate::clog!("[rec] {:.1} quadros/s; espera média por quadro da captura {:.1} ms", stat_n as f64 / secs, stat_wait.as_secs_f64() * 1000.0 / stat_n.max(1) as f64);
                        (stat_t, stat_n, stat_wait) = (std::time::Instant::now(), 0, std::time::Duration::ZERO);
                    }
                    let surf = frame.Surface()?;
                    let tex: ID3D11Texture2D = surf.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
                    blt(&vdev, &vctx, &venum, &vproc, &out_view, &tex)?;
                    // Quadro reduzido para o PUBG: ~4x por segundo, só se o recurso estiver ativo.
                    if sink.active.load(Relaxed) && last_small.elapsed() >= std::time::Duration::from_millis(250) {
                        last_small = std::time::Instant::now();
                        match small_frame(&vdev, &vctx, &ctx, &venum_s, &vproc_s, &out_view_s, &small, &staging, &tex) {
                            Ok(g) => { let _ = sink.tx.try_send(g); } // fila cheia = descarta
                            Err(e) => crate::clog!("[pubg] falha ao ler quadro reduzido: {e}"),
                        }
                    }
                    let buf = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, &nv12, 0, false)?;
                    let sample = MFCreateSample()?;
                    sample.AddBuffer(&buf)?;
                    sample.SetSampleTime(frame.SystemRelativeTime()?.Duration)?; // unidades de 100 ns
                    sample.SetSampleDuration(10_000_000 / s.fps as i64)?;
                    mft.ProcessInput(0, &sample, 0)?;
                }
                METransformHaveOutput => {
                    let mut out = [MFT_OUTPUT_DATA_BUFFER::default()];
                    let mut status = 0u32;
                    if mft.ProcessOutput(0, &mut out, &mut status).is_err() { continue; }
                    let Some(sample) = out[0].pSample.take() else { continue };
                    let key = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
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

/// Reduz o frame na GPU para 640x360, copia para a CPU e converte para cinza.
#[allow(clippy::too_many_arguments)]
unsafe fn small_frame(
    vdev: &ID3D11VideoDevice, vctx: &ID3D11VideoContext, ctx: &ID3D11DeviceContext,
    venum: &ID3D11VideoProcessorEnumerator, vproc: &ID3D11VideoProcessor, out_view: &ID3D11VideoProcessorOutputView,
    small: &ID3D11Texture2D, staging: &ID3D11Texture2D, src: &ID3D11Texture2D,
) -> Result<crate::triggers::pubg::Gray> {
    blt(vdev, vctx, venum, vproc, out_view, src)?;
    ctx.CopyResource(staging, small);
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
