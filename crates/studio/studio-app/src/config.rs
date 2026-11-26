//! Persistent desktop user configuration for RustedPS2 Studio (`%APPDATA%/RustedPS2/studio.cfg`).

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StudioConfig {
    pub pcsx2_path: Option<String>,
    pub last_project_dir: Option<String>,
    pub recent_projects: Vec<String>,
}

impl StudioConfig {
    pub fn push_recent_project(&mut self, dir: &Path) {
        let s = dir.display().to_string();
        self.recent_projects.retain(|existing| existing != &s);
        self.recent_projects.insert(0, s.clone());
        self.recent_projects.truncate(8);
        self.last_project_dir = Some(s);
    }
    /// Returns the OS-standard per-user Studio config path.
    pub fn default_config_path() -> PathBuf {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("RustedPS2").join("studio.cfg");
        }
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg).join("RustedPS2").join("studio.cfg");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join(".config")
                .join("RustedPS2")
                .join("studio.cfg");
        }
        PathBuf::from("studio.cfg")
    }

    pub fn load() -> Self {
        Self::load_from_path(&Self::default_config_path())
    }

    pub fn save(&self) -> Result<(), String> {
        self.save_to_path(&Self::default_config_path())
    }

    pub fn load_from_path(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg = Self::default();
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            let val = val.trim();
            if val.is_empty() {
                continue;
            }
            match key.trim() {
                "pcsx2_path" => cfg.pcsx2_path = Some(val.to_string()),
                "last_project_dir" => cfg.last_project_dir = Some(val.to_string()),
                "recent_project" if !cfg.recent_projects.iter().any(|p| p == val) => {
                    cfg.recent_projects.push(val.to_string());
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        let mut out = String::from("# RustedPS2 Studio user settings\n");
        if let Some(pcsx2) = &self.pcsx2_path {
            let clean = pcsx2.trim();
            if !clean.is_empty() {
                out.push_str(&format!("pcsx2_path={clean}\n"));
            }
        }
        if let Some(proj) = &self.last_project_dir {
            let clean = proj.trim();
            if !clean.is_empty() {
                out.push_str(&format!("last_project_dir={clean}\n"));
            }
        }
        for recent in &self.recent_projects {
            let clean = recent.trim();
            if !clean.is_empty() {
                out.push_str(&format!("recent_project={clean}\n"));
            }
        }
        fs::write(path, out).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::StudioConfig;

    #[test]
    fn studio_config_round_trips_pcsx2_and_project_dir() {
        let tmp = std::env::temp_dir()
            .join("rustedps2_studio_cfg_test")
            .join("studio.cfg");
        let _ = std::fs::remove_dir_all(tmp.parent().unwrap());

        let original = StudioConfig {
            pcsx2_path: Some(r"C:\Emulators\PCSX2\pcsx2-qt.exe".into()),
            last_project_dir: Some(r"F:\Games\MyPs2Title".into()),
            recent_projects: vec![r"F:\Games\MyPs2Title".into()],
        };
        original.save_to_path(&tmp).expect("save studio cfg");
        let loaded = StudioConfig::load_from_path(&tmp);
        assert_eq!(loaded, original);

        let missing = std::env::temp_dir().join("nonexistent_studio_cfg_xyz.cfg");
        assert_eq!(StudioConfig::load_from_path(&missing), StudioConfig::default());

        let _ = std::fs::remove_dir_all(tmp.parent().unwrap());
    }
}
