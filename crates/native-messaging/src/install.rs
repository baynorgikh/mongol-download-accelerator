//! Native Messaging host-ийг Chrome/Edge-д бүртгэх (manifest + Windows registry).

use mda_common::NATIVE_HOST_NAME;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const HOST_CONFIG: &str = "host_config.json";

/// Host-ийн тохиргоо (`<data_dir>/host_config.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostConfig {
    pub allowed_origins: Vec<String>,
    /// Desktop app-ийн exe (engine ажиллахгүй үед эхлүүлнэ).
    pub app_path: Option<String>,
}

impl HostConfig {
    pub fn load(data_dir: &Path) -> Option<Self> {
        let s = std::fs::read_to_string(data_dir.join(HOST_CONFIG)).ok()?;
        serde_json::from_str(&s).ok()
    }
    pub fn save(&self, data_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(data_dir)?;
        std::fs::write(data_dir.join(HOST_CONFIG), serde_json::to_vec_pretty(self)?)
    }
}

/// Extension ID-г шалгана: Chrome ID нь a–p үсгээс тогтсон 32 тэмдэгт.
pub fn valid_extension_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

pub fn origin_for(id: &str) -> String {
    format!("chrome-extension://{id}/")
}

pub fn manifest_json(host_exe: &Path, origins: &[String]) -> serde_json::Value {
    serde_json::json!({
        "name": NATIVE_HOST_NAME,
        "description": "Монгол Download Accelerator — Native Messaging Host",
        "path": host_exe.to_string_lossy(),
        "type": "stdio",
        "allowed_origins": origins,
    })
}

/// Manifest бичиж, browser-уудад бүртгэнэ. Бүртгэсэн газруудыг буцаана.
pub fn install(
    data_dir: &Path,
    host_exe: &Path,
    extension_ids: &[String],
    app_path: Option<&Path>,
) -> std::io::Result<Vec<String>> {
    for id in extension_ids {
        if !valid_extension_id(id) {
            return Err(std::io::Error::other(format!("Extension ID буруу: {id}")));
        }
    }
    let origins: Vec<String> = extension_ids.iter().map(|i| origin_for(i)).collect();
    let manifest = manifest_json(host_exe, &origins);
    let mdir = data_dir.join("native-host");
    std::fs::create_dir_all(&mdir)?;
    let mpath = mdir.join(format!("{NATIVE_HOST_NAME}.json"));
    std::fs::write(&mpath, serde_json::to_vec_pretty(&manifest)?)?;
    HostConfig {
        allowed_origins: origins,
        app_path: app_path.map(|p| p.to_string_lossy().into_owned()),
    }
    .save(data_dir)?;
    register(&mpath, &manifest)
}

#[cfg(windows)]
const REG_KEYS: &[&str] = &[
    r"HKCU\Software\Google\Chrome\NativeMessagingHosts",
    r"HKCU\Software\Microsoft\Edge\NativeMessagingHosts",
    r"HKCU\Software\Chromium\NativeMessagingHosts",
];

#[cfg(windows)]
fn register(mpath: &Path, _m: &serde_json::Value) -> std::io::Result<Vec<String>> {
    let mut done = Vec::new();
    for k in REG_KEYS {
        let key = format!(r"{k}\{NATIVE_HOST_NAME}");
        let st = std::process::Command::new("reg")
            .args(["add", &key, "/ve", "/t", "REG_SZ", "/d"])
            .arg(mpath)
            .arg("/f")
            .status()?;
        if st.success() {
            done.push(key);
        }
    }
    Ok(done)
}

#[cfg(not(windows))]
fn browser_dirs() -> Vec<PathBuf> {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    if cfg!(target_os = "macos") {
        let base = home.join("Library/Application Support");
        vec![
            base.join("Google/Chrome/NativeMessagingHosts"),
            base.join("Chromium/NativeMessagingHosts"),
            base.join("Microsoft Edge/NativeMessagingHosts"),
        ]
    } else {
        let base = home.join(".config");
        vec![
            base.join("google-chrome/NativeMessagingHosts"),
            base.join("chromium/NativeMessagingHosts"),
            base.join("microsoft-edge/NativeMessagingHosts"),
        ]
    }
}

#[cfg(not(windows))]
fn register(_mpath: &Path, m: &serde_json::Value) -> std::io::Result<Vec<String>> {
    let mut done = Vec::new();
    for d in browser_dirs() {
        if std::fs::create_dir_all(&d).is_ok() {
            let p = d.join(format!("{NATIVE_HOST_NAME}.json"));
            std::fs::write(&p, serde_json::to_vec_pretty(m)?)?;
            done.push(p.to_string_lossy().into_owned());
        }
    }
    Ok(done)
}

pub fn uninstall(data_dir: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    for k in REG_KEYS {
        let _ = std::process::Command::new("reg")
            .args(["delete", &format!(r"{k}\{NATIVE_HOST_NAME}"), "/f"])
            .status();
    }
    #[cfg(not(windows))]
    for d in browser_dirs() {
        let _ = std::fs::remove_file(d.join(format!("{NATIVE_HOST_NAME}.json")));
    }
    let _ = std::fs::remove_dir_all(data_dir.join("native-host"));
    let _ = std::fs::remove_file(data_dir.join(HOST_CONFIG));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ext_id() {
        assert!(valid_extension_id("abcdefghijklmnopabcdefghijklmnop"));
        assert!(!valid_extension_id("abcdefghijklmnopabcdefghijklmnoz"));
        assert!(!valid_extension_id("short"));
    }
    #[test]
    fn manifest() {
        let m = manifest_json(Path::new("C:/x/host.exe"), &[origin_for("abcdefghijklmnopabcdefghijklmnop")]);
        assert_eq!(m["name"], NATIVE_HOST_NAME);
        assert_eq!(m["type"], "stdio");
        assert_eq!(m["allowed_origins"][0], "chrome-extension://abcdefghijklmnopabcdefghijklmnop/");
    }
}
