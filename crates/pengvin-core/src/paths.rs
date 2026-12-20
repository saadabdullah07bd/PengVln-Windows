use std::fmt;
use std::ops::Deref;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer, Serialize};

const NAME: &str = "PengVIn";

pub fn home() -> PathBuf {
    #[cfg(unix)]
    {
        std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map_or_else(|| PathBuf::from("/"), PathBuf::from)
    }
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .filter(|v| !v.is_empty())
            .or_else(|| std::env::var_os("HOME").filter(|v| !v.is_empty()))
            .map(PathBuf::from)
            .or_else(|| {
                let drive = std::env::var_os("HOMEDRIVE")?;
                let path = std::env::var_os("HOMEPATH")?;
                let mut combined = PathBuf::from(drive);
                combined.push(path);
                (!combined.as_os_str().is_empty()).then_some(combined)
            })
            .unwrap_or_else(|| PathBuf::from("C:\\"))
    }
}

fn xdg(variable: &str, fallback: &str) -> PathBuf {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|base| base.is_absolute())
        .unwrap_or_else(|| home().join(fallback))
        .join(NAME)
}

#[cfg(windows)]
fn win_dir(xdg_var: &str, win_var: &str, fallback: &str, sub: Option<&str>) -> PathBuf {
    if let Some(custom) = std::env::var_os(xdg_var).map(PathBuf::from).filter(|b| b.is_absolute()) {
        return custom.join(NAME);
    }
    let mut base = std::env::var_os(win_var)
        .map(PathBuf::from)
        .filter(|b| b.is_absolute())
        .unwrap_or_else(|| home().join(fallback))
        .join(NAME);
    if let Some(sub) = sub {
        base = base.join(sub);
    }
    base
}

pub fn config_home() -> PathBuf {
    #[cfg(unix)]
    {
        xdg("XDG_CONFIG_HOME", ".config")
    }
    #[cfg(windows)]
    {
        win_dir("XDG_CONFIG_HOME", "APPDATA", "AppData\\Roaming", None)
    }
}

pub fn data_home() -> PathBuf {
    #[cfg(unix)]
    {
        xdg("XDG_DATA_HOME", ".local/share")
    }
    #[cfg(windows)]
    {
        win_dir("XDG_DATA_HOME", "LOCALAPPDATA", "AppData\\Local", None)
    }
}

pub fn mods() -> PathBuf {
    data_home().join("mods")
}

pub fn cache_home() -> PathBuf {
    #[cfg(unix)]
    {
        xdg("XDG_CACHE_HOME", ".cache")
    }
    #[cfg(windows)]
    {
        win_dir("XDG_CACHE_HOME", "LOCALAPPDATA", "AppData\\Local", Some("cache"))
    }
}

pub fn state_home() -> PathBuf {
    #[cfg(unix)]
    {
        xdg("XDG_STATE_HOME", ".local/state")
    }
    #[cfg(windows)]
    {
        win_dir("XDG_STATE_HOME", "LOCALAPPDATA", "AppData\\Local", Some("state"))
    }
}

pub fn config_file() -> PathBuf {
    config_home().join("config.toml")
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Place(PathBuf);

impl Place {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let expanded = match path.strip_prefix("~") {
            Ok(rest) => home().join(rest),
            Err(_) => path,
        };
        Self(std::path::absolute(&expanded).unwrap_or(expanded))
    }
}

impl Deref for Place {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for Place {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl From<Place> for PathBuf {
    fn from(place: Place) -> Self {
        place.0
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.display().fmt(f)
    }
}

impl<'de> Deserialize<'de> for Place {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        PathBuf::deserialize(deserializer).map(Self::new)
    }
}

pub fn configured(key: &str) -> Option<PathBuf> {
    let text = std::fs::read_to_string(config_file()).ok()?;
    let mut at = &toml::Value::Table(text.parse().ok()?);
    for part in key.split('.') {
        at = at.get(part)?;
    }
    Some(Place::new(at.as_str()?).into())
}
