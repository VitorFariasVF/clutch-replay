//! Detecção de GPU e validação de compatibilidade (NVIDIA / AMD / Intel):
//! a placa precisa existir E o driver precisa expor um encoder H.264 por hardware.
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Vendor { Nvidia, Amd, Intel, Other }

impl Vendor {
    pub fn from_id(id: u32) -> Self {
        match id { 0x10DE => Vendor::Nvidia, 0x1002 | 0x1022 => Vendor::Amd, 0x8086 => Vendor::Intel, _ => Vendor::Other }
    }
    /// Trecho do nome do encoder MFT de cada fabricante.
    pub fn keyword(self) -> &'static str {
        match self { Vendor::Nvidia => "nvidia", Vendor::Amd => "amd", Vendor::Intel => "intel", Vendor::Other => "" }
    }
    pub fn from_pref(s: &str) -> Option<Vendor> {
        match s { "nvidia" => Some(Vendor::Nvidia), "amd" => Some(Vendor::Amd), "intel" => Some(Vendor::Intel), _ => None }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Adapter {
    pub index: usize,
    pub name: String,
    pub vendor: Vendor,
    pub vram_mb: u64,
    pub software: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Verdict {
    pub adapter: Adapter,
    /// "ok", "sem_encoder" ou "nao_suportada"
    pub status: &'static str,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub adapters: Vec<Verdict>,
    pub encoders: Vec<String>,
    /// Índice (Adapter.index) da GPU escolhida no modo automático.
    pub recommended: Option<usize>,
    pub summary: String,
}

pub fn build_report(adapters: Vec<Adapter>, encoders: Vec<String>) -> Report {
    let enc_lc: Vec<String> = encoders.iter().map(|e| e.to_lowercase()).collect();
    let verdicts: Vec<Verdict> = adapters
        .into_iter()
        .filter(|a| !a.software)
        .map(|a| {
            let (status, message) = match a.vendor {
                Vendor::Other => ("nao_suportada", "Fabricante não suportado (só NVIDIA, AMD e Intel).".to_string()),
                v if enc_lc.iter().any(|e| e.contains(v.keyword())) => ("ok", "Compatível: encoder H.264 por hardware disponível.".to_string()),
                _ => ("sem_encoder", "Driver sem encoder H.264 por hardware. Atualize o driver da placa.".to_string()),
            };
            Verdict { adapter: a, status, message }
        })
        .collect();
    let recommended = verdicts
        .iter()
        .filter(|v| v.status == "ok")
        .max_by_key(|v| v.adapter.vram_mb) // a dedicada costuma ter mais VRAM que a integrada
        .map(|v| v.adapter.index);
    let summary = match recommended.and_then(|i| verdicts.iter().find(|v| v.adapter.index == i)) {
        Some(v) => format!("Usando {} ({:?}).", v.adapter.name, v.adapter.vendor),
        None if verdicts.is_empty() => "Nenhuma GPU detectada.".into(),
        None => "Nenhuma GPU compatível encontrada.".into(),
    };
    Report { adapters: verdicts, encoders, recommended, summary }
}

/// Escolhe a GPU conforme a preferência ("auto" ou fabricante).
pub fn pick(r: &Report, pref: &str) -> Option<usize> {
    match Vendor::from_pref(pref) {
        None => r.recommended,
        Some(v) => r.adapters.iter().filter(|a| a.status == "ok" && a.adapter.vendor == v).max_by_key(|a| a.adapter.vram_mb).map(|a| a.adapter.index),
    }
}

#[cfg(not(windows))]
pub fn detect() -> Report {
    Report { adapters: vec![], encoders: vec![], recommended: None, summary: "Detecção de GPU só funciona no Windows.".into() }
}

#[cfg(windows)]
pub fn detect() -> Report {
    build_report(adapters().into_iter().map(|(a, _)| a).collect(), enum_encoders().into_iter().map(|(n, _)| n).collect())
}

#[cfg(windows)]
pub fn adapters() -> Vec<(Adapter, windows::Win32::Graphics::Dxgi::IDXGIAdapter1)> {
    use windows::Win32::Graphics::Dxgi::*;
    let mut out = vec![];
    unsafe {
        let Ok(f) = CreateDXGIFactory1::<IDXGIFactory1>() else { return out };
        let mut i = 0;
        while let Ok(a) = f.EnumAdapters1(i) {
            if let Ok(d) = a.GetDesc1() {
                let name = String::from_utf16_lossy(&d.Description).trim_end_matches('\0').to_string();
                out.push((Adapter {
                    index: i as usize, name, vendor: Vendor::from_id(d.VendorId),
                    vram_mb: d.DedicatedVideoMemory as u64 / (1024 * 1024),
                    software: d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0,
                }, a));
            }
            i += 1;
        }
    }
    out
}

/// Encoders H.264 por hardware expostos pelos drivers (nome amigável + ativador).
#[cfg(windows)]
pub fn enum_encoders() -> Vec<(String, windows::Win32::Media::MediaFoundation::IMFActivate)> {
    use windows::Win32::{Media::MediaFoundation::*, System::Com::*};
    let mut out = vec![];
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if MFStartup(MF_VERSION, MFSTARTUP_FULL).is_err() { return out; }
        let mut ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        let ok = MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER, None,
            Some(&MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 }),
            &mut ptr, &mut count).is_ok();
        if !ok || ptr.is_null() { return out; }
        for i in 0..count as usize {
            // Assume a posse de cada ponteiro; depois só libera o array.
            if let Some(act) = std::ptr::read(ptr.add(i)) {
                let mut name = windows::core::PWSTR::null();
                let mut len = 0u32;
                let n = if act.GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut name, &mut len).is_ok() {
                    let s = String::from_utf16_lossy(name.as_wide());
                    CoTaskMemFree(Some(name.0 as _));
                    s
                } else { "encoder desconhecido".into() };
                out.push((n, act));
            }
        }
        CoTaskMemFree(Some(ptr as _));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ad(i: usize, n: &str, id: u32, vram: u64, sw: bool) -> Adapter {
        Adapter { index: i, name: n.into(), vendor: Vendor::from_id(id), vram_mb: vram, software: sw }
    }

    #[test]
    fn nvidia_and_amd_ok_with_their_encoders() {
        let r = build_report(
            vec![ad(0, "AMD Radeon(TM) Graphics", 0x1002, 512, false), ad(1, "NVIDIA GeForce RTX 4060", 0x10DE, 8188, false), ad(2, "Microsoft Basic Render Driver", 0x1414, 0, true)],
            vec!["NVIDIA H.264 Encoder MFT".into(), "AMDh264Encoder".into()],
        );
        assert_eq!(r.adapters.len(), 2, "ignora o adaptador de software");
        assert!(r.adapters.iter().all(|v| v.status == "ok"));
        assert_eq!(r.recommended, Some(1), "prefere a dedicada");
        assert_eq!(pick(&r, "amd"), Some(0));
        assert_eq!(pick(&r, "intel"), None);
    }

    #[test]
    fn flags_missing_encoder_and_unknown_vendor() {
        let r = build_report(vec![ad(0, "NVIDIA GeForce", 0x10DE, 4096, false), ad(1, "Outra GPU", 0x1234, 1024, false)], vec![]);
        assert_eq!(r.adapters[0].status, "sem_encoder");
        assert_eq!(r.adapters[1].status, "nao_suportada");
        assert_eq!(r.recommended, None);
        assert_eq!(r.summary, "Nenhuma GPU compatível encontrada.");
    }
}
