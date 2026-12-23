//! Looks for a newer release on GitHub, downloads its installer, checks it, and runs it when you say so.

use crate::jobs::Prog;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    pub notes: String,
    pub page: String,
    /// Installer address and its SHA-256, when the release has them.
    pub setup: Option<(String, Option<String>)>,
}

/// "v2.10.1" → [2, 10, 1]; anything after a dash (beta…) sorts before the finished version.
fn parts(v: &str) -> (Vec<u64>, bool) {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let (n, pre) = v.split_once('-').map_or((v, false), |x| (x.0, true));
    let mut p: Vec<u64> = n.split('.').map(|x| x.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)).collect();
    while p.last() == Some(&0) {
        p.pop();
    }
    (p, pre)
}

pub fn newer(a: &str, than: &str) -> bool {
    let ((a, ap), (b, bp)) = (parts(a), parts(than));
    a > b || (a == b && bp && !ap)
}

fn read(j: &serde_json::Value) -> Option<Update> {
    let version = j["tag_name"].as_str()?.trim_start_matches(['v', 'V']).to_string();
    let setup = j["assets"].as_array()?.iter().find(|a| {
        let n = a["name"].as_str().unwrap_or("").to_ascii_lowercase();
        n.starts_with("praxelsetup") && n.ends_with(".exe")
    }).and_then(|a| {
        let url = a["browser_download_url"].as_str()?.to_string();
        // only ever from this app's own releases
        url.starts_with(&format!("https://github.com/{}/releases/download/", crate::REPO)).then(|| (url, a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(str::to_string)))
    });
    Some(Update { version, notes: j["body"].as_str().unwrap_or("").into(), page: format!("https://github.com/{}/releases/latest", crate::REPO), setup })
}

/// The newest release if it's newer than this one.
pub fn check(p: &Prog) -> Result<Option<Update>, String> {
    let b = crate::ai::fetch(&format!("https://api.github.com/repos/{}/releases/latest", crate::REPO), None, 4 << 20, p).map_err(|e| if e.contains("404") { "There are no releases yet.".into() } else { format!("Couldn't check for updates: {e}.") })?;
    let j: serde_json::Value = serde_json::from_slice(&b).map_err(|_| "GitHub's answer couldn't be read.".to_string())?;
    Ok(read(&j).filter(|u| newer(&u.version, crate::VERSION)))
}

pub fn download(u: &Update, p: &Prog) -> Result<PathBuf, String> {
    let (url, sha) = u.setup.clone().ok_or("This release has no installer attached.")?;
    let sha = sha.ok_or("GitHub didn't give a fingerprint for the installer, so it can't be checked. Use Open the download page instead.")?;
    let b = crate::ai::fetch(&url, Some(&sha), 400 << 20, p).map_err(|e| if e == crate::jobs::CANCELLED { e } else { format!("Couldn't download the update: {e}.") })?;
    let f = std::env::temp_dir().join(format!("PraxelSetup-{}.exe", parts(&u.version).0.iter().map(u64::to_string).collect::<Vec<_>>().join(".")));
    std::fs::write(&f, b).map_err(|e| format!("Couldn't save the update: {e}"))?;
    Ok(f)
}

/// Start the installer; it waits for Praxel to close, updates it and opens it again.
pub fn install(setup: &std::path::Path) -> Result<(), String> {
    std::process::Command::new(setup).args(["/S", "/RELAUNCH"]).spawn().map(|_| ()).map_err(|e| format!("Couldn't start the installer: {e}"))
}

/// Coming from the old Python ImageGen, its updater drops this program in as ImageGen.exe and leaves the old Python
/// files behind (about 400 MB). Clear them out, but only when they're clearly that.
pub fn tidy() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(dir) = exe.parent() else { return };
    let old = dir.join("_internal");
    if exe.file_stem().is_some_and(|s| s.eq_ignore_ascii_case("ImageGen")) && old.join("base_library.zip").is_file() && old.join("PyQt6").is_dir() {
        std::thread::spawn(move || {
            let _ = std::fs::remove_dir_all(old);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("v2.0.0", "1.13.0") && newer("2.0.1", "2.0") && newer("2.10", "2.9.9") && newer("2.0.0", "2.0.0-beta.1"));
        assert!(!newer("2.0", "2.0.0") && !newer("1.13.0", "2.0.0") && !newer("2.0.0-beta.1", "2.0.0") && !newer("runtimes", "2.0.0"));
    }

    #[test]
    fn only_trusts_its_own_releases() {
        let mk = |url: &str| serde_json::json!({"tag_name": "v9.0.0", "body": "n", "assets": [{"name": "ImageGen.zip", "browser_download_url": "x"}, {"name": "PraxelSetup-9.0.0.exe", "browser_download_url": url, "digest": "sha256:ab"}]});
        let good = format!("https://github.com/{}/releases/download/v9.0.0/PraxelSetup-9.0.0.exe", crate::REPO);
        assert_eq!(read(&mk(&good)).unwrap().setup, Some((good, Some("ab".into()))));
        assert_eq!(read(&mk("https://evil.example/PraxelSetup.exe")).unwrap().setup, None);
    }
}
