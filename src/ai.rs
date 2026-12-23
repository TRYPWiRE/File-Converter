//! The Background Remover's AI. Everything it needs is downloaded once, from the makers' own GitHub releases, and
//! checked against a SHA-256 fingerprint before it's used. After that it runs offline.

use crate::jobs::Prog;
use crate::settings::{data_dir, write_atomic};
use image::{GrayImage, RgbaImage};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub file: &'static str,
    pub sha: &'static str,
    pub mb: u32,
}

pub const MODELS: &[Model] = &[
    Model { id: "u2netp", name: "Quick — general subjects (5 MB)", file: "u2netp.onnx", mb: 5, sha: "309c8469258dda742793dce0ebea8e6dd393174f89934733ecc8b14c76f4ddd8" },
    Model { id: "silueta", name: "Balanced — general subjects (43 MB)", file: "silueta.onnx", mb: 43, sha: "75da6c8d2f8096ec743d071951be73b4a8bc7b3e51d9a6625d63644f90ffeedb" },
    Model { id: "u2net", name: "Best quality — general subjects (168 MB)", file: "u2net.onnx", mb: 168, sha: "8d10d2f3bb75ae3b6d527c77944fc5e7dcd94b29809d47a739a7a728a912b491" },
    Model { id: "isnet-general-use", name: "Finest edges — slower (171 MB)", file: "isnet-general-use.onnx", mb: 171, sha: "60920e99c45464f2ba57bee2ad08c919a52bbf852739e96947fbb4358c0d964a" },
    Model { id: "u2net_human_seg", name: "People and characters (168 MB)", file: "u2net_human_seg.onnx", mb: 168, sha: "01eb6a29a5c4d8edb30b56adad9bb3a2a0535338e480724a213e0acfd2d1c73c" },
];
const MODEL_BASE: &str = "https://github.com/danielgatis/rembg/releases/download/v0.0.0/";
const ORT: &str = "1.24.1";
const ORT_ZIP: &str = "https://github.com/microsoft/onnxruntime/releases/download/v1.24.1/onnxruntime-win-x64-1.24.1.zip";
const ORT_SHA: &str = "c72736c16442cad417ee4f45e3e2fbd10778e70a0fc1cb0e86f028d766e525af";

fn dir() -> PathBuf {
    // models are big: keep them out of the roaming profile
    std::env::var_os("PRAXEL_DATA_DIR").map(|_| data_dir()).unwrap_or_else(|| dirs::data_local_dir().unwrap_or_else(data_dir).join("Praxel")).join("ai")
}

pub fn model_path(m: &Model) -> PathBuf {
    dir().join("models").join(m.file)
}
pub fn engine_path() -> PathBuf {
    dir().join(format!("onnxruntime-{ORT}")).join("onnxruntime.dll")
}
pub fn engine_ready() -> bool {
    engine_path().exists() || std::env::var_os("PRAXEL_ORT_LIB").is_some()
}
pub fn disk_use() -> u64 {
    fn walk(d: &Path) -> u64 {
        std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => walk(&e.path()),
            Ok(m) => m.len(),
            _ => 0,
        }).sum()
    }
    walk(&dir())
}
/// Delete the downloads; they come back when they're next needed.
pub fn remove_all() -> std::io::Result<()> {
    if dir().exists() { std::fs::remove_dir_all(dir()) } else { Ok(()) }
}

/// A checked download.
pub fn fetch(url: &str, sha: Option<&str>, max: u64, p: &Prog) -> Result<Vec<u8>, String> {
    let agent = ureq::AgentBuilder::new().timeout_connect(std::time::Duration::from_secs(15)).timeout_read(std::time::Duration::from_secs(45)).https_only(true)
        .user_agent(concat!("Praxel/", env!("CARGO_PKG_VERSION"))).build();
    let r = agent.get(url).call().map_err(|e| match e {
        ureq::Error::Status(c, _) => format!("the server answered {c}"),
        _ => "check your internet connection".to_string(),
    })?;
    let total: u64 = r.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut out = Vec::with_capacity(total.min(max) as usize);
    let mut rd = r.into_reader().take(max + 1);
    let mut buf = vec![0u8; 1 << 16];
    loop {
        if p.stopped() {
            return Err(crate::jobs::CANCELLED.into());
        }
        let n = rd.read(&mut buf).map_err(|e| format!("the download was interrupted ({e})"))?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        if out.len() as u64 > max {
            return Err("the file is bigger than expected".into());
        }
        if total > 0 {
            p.set(out.len() as f32 / total as f32);
        }
    }
    if let Some(want) = sha {
        let got: String = Sha256::digest(&out).iter().map(|b| format!("{b:02x}")).collect();
        if got != want {
            return Err("the download didn't match its fingerprint, so it wasn't used".into());
        }
    }
    Ok(out)
}

pub fn ensure_model(m: &Model, p: &Prog) -> Result<PathBuf, String> {
    let path = model_path(m);
    if !path.exists() {
        p.say(format!("Downloading the AI model ({} MB, once only)…", m.mb));
        let b = fetch(&format!("{MODEL_BASE}{}", m.file), Some(m.sha), 400 << 20, p).map_err(|e| if e == crate::jobs::CANCELLED { e } else { format!("Couldn't download the AI model: {e}.") })?;
        write_atomic(&path, &b).map_err(|e| format!("Couldn't save the AI model: {e}"))?;
    }
    Ok(path)
}

fn engine(p: &Prog) -> Result<PathBuf, String> {
    if let Some(l) = std::env::var_os("PRAXEL_ORT_LIB") {
        return Ok(l.into());
    }
    if !cfg!(windows) {
        return Err("The AI cutout needs Windows.".into());
    }
    let dll = engine_path();
    if !dll.exists() {
        p.say("Downloading the AI engine (once only)…");
        let z = fetch(ORT_ZIP, Some(ORT_SHA), 200 << 20, p).map_err(|e| if e == crate::jobs::CANCELLED { e } else { format!("Couldn't download the AI engine: {e}.") })?;
        let mut ar = zip::ZipArchive::new(std::io::Cursor::new(z)).map_err(|e| e.to_string())?;
        for want in ["onnxruntime_providers_shared.dll", "onnxruntime.dll"] {
            let n = ar.file_names().find(|n| n.ends_with(&format!("/lib/{want}"))).map(str::to_string).ok_or("The AI engine download was incomplete.")?;
            let mut b = Vec::new();
            ar.by_name(&n).map_err(|e| e.to_string())?.read_to_end(&mut b).map_err(|e| e.to_string())?;
            write_atomic(&dll.with_file_name(want), &b).map_err(|e| format!("Couldn't save the AI engine: {e}"))?;
        }
    }
    Ok(dll)
}

static ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();
static SESSIONS: OnceLock<Mutex<HashMap<PathBuf, ort::session::Session>>> = OnceLock::new();

/// The subject as a mask (255 = keep), at the picture's own size.
pub fn cutout(img: &RgbaImage, m: &Model, p: &Prog) -> Result<GrayImage, String> {
    use media::ai::{seg_input, seg_prob, seg_refine, SEG_ISNET, SEG_U2NET};
    if ENV.get().is_none() {
        let lib = engine(p)?;
        let r = ort::init_from(&lib).map_err(|e| e.to_string()).and_then(|b| b.with_name("praxel").build().map_err(|e| e.to_string())).map_err(|e| format!("Couldn't start the AI engine: {e}"));
        let _ = ENV.set(r);
    }
    let env = ENV.get().and_then(|r| r.as_ref().ok()).ok_or("The AI engine couldn't start. Remove the AI downloads in Settings and try again.")?;
    let path = ensure_model(m, p)?;
    p.say("Working out what the subject is…");
    p.set(0.0);
    let spec = if m.id.starts_with("isnet") { SEG_ISNET } else { SEG_U2NET };
    let mut map = SESSIONS.get_or_init(Default::default).lock().map_err(|_| "The AI engine is busy.")?;
    if !map.contains_key(&path) {
        map.clear(); // one model in memory at a time
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
        let s = ort::session::Session::builder(env).map_err(|e| e.to_string())?.with_intra_threads(threads).map_err(|e| e.to_string())?
            .commit_from_file(&path).map_err(|e| format!("The AI model couldn't be loaded: {e}"))?;
        map.insert(path.clone(), s);
    }
    let s = map.get_mut(&path).ok_or("The AI model couldn't be loaded.")?;
    let input = s.inputs().first().map(|i| i.name().to_string()).ok_or("The AI model is damaged.")?;
    let n = spec.size as i64;
    let x = ort::value::Tensor::from_array((vec![1i64, 3, n, n], seg_input(img, spec))).map_err(|e| e.to_string())?;
    let v: Vec<(std::borrow::Cow<str>, ort::session::SessionInputValue)> = vec![(input.into(), x.into())];
    let out = s.run(v).map_err(|e| format!("The AI model failed: {e}"))?;
    let (_, data) = out[0].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
    let mut mask = seg_refine(img, &seg_prob(data, spec, true), spec);
    // anything already see-through stays that way
    for (m, px) in mask.iter_mut().zip(img.pixels()) {
        *m = (*m).min(px[3]);
    }
    Ok(mask)
}
