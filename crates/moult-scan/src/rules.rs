//! What the user changed about which folders count as build output or caches.
//! The built-in rules are in `projects` and `caches`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{caches, projects, Safety};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    /// IDs of built-in rules that are turned off.
    pub off: Vec<String>,
    /// Folder names to find inside the project folders.
    pub names: Vec<Name>,
    /// Single folders, anywhere on the PC.
    pub folders: Vec<Folder>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Name {
    pub dir: String,
    /// A file that must be next to it, such as `package.json` or `*.csproj`.
    pub beside: Option<String>,
    pub safety: Safety,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Folder {
    pub path: PathBuf,
    pub safety: Safety,
}

/// A rule Moult comes with.
#[derive(Debug, Clone, Serialize)]
pub struct Builtin {
    pub id: String,
    pub cache: bool,
    /// The language or tool it belongs to. Caches carry it in their name.
    pub tool: &'static str,
    pub name: String,
    /// What must be next to a build folder, or where a cache is.
    pub place: String,
    pub safety: Safety,
}

pub fn builtin() -> Vec<Builtin> {
    projects::builtin().chain(caches::builtin()).collect()
}

fn lower(p: &Path) -> PathBuf {
    PathBuf::from(p.to_string_lossy().to_lowercase())
}

impl Rules {
    pub fn is_off(&self, id: &str) -> bool {
        self.off.iter().any(|o| o == id)
    }
    /// The folder the user added at exactly this path.
    pub fn folder(&self, path: &Path) -> Option<&Folder> {
        if self.folders.is_empty() {
            return None;
        }
        let path = lower(path);
        self.folders.iter().find(|f| lower(&f.path) == path)
    }
}

impl Name {
    /// Tidied up, or why it can't be used.
    pub fn checked(&self) -> Result<Name, String> {
        let plain = |s: &str| !s.contains(['\\', '/', ':', '?', '"', '<', '>', '|']) && !s.ends_with('.');
        let dir = self.dir.trim().to_string();
        if dir.is_empty() || !plain(&dir) || dir.contains('*') {
            return Err("Enter only a folder’s name, such as storybook-static.".into());
        }
        if projects::SKIP.contains(&dir.to_lowercase().as_str()) || dir.eq_ignore_ascii_case(".ssh") {
            return Err(format!("{dir} is never build output, so Moult won’t treat it as that."));
        }
        let beside = self.beside.as_deref().map(str::trim).filter(|b| !b.is_empty());
        if beside
            .is_some_and(|b| !plain(b) || b.trim_start_matches('*').is_empty() || b.chars().skip(1).any(|c| c == '*'))
        {
            return Err("Enter a file’s name, such as Makefile or *.csproj.".into());
        }
        Ok(Name {
            dir,
            beside: beside.map(Into::into),
            safety: only_easy(self.safety)?,
        })
    }
}

/// The user can say how something comes back, and nothing else.
pub fn only_easy(s: Safety) -> Result<Safety, String> {
    match s {
        Safety::Rebuild | Safety::Download => Ok(s),
        _ => Err("Choose how it comes back.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_only_names() {
        let name = |dir: &str, beside: Option<&str>| {
            Name {
                dir: dir.into(),
                beside: beside.map(Into::into),
                safety: Safety::Rebuild,
            }
            .checked()
        };
        assert_eq!(name(" out-tsc ", Some(" ")).unwrap().beside, None);
        assert_eq!(name("out", Some("*.sln")).unwrap().beside.as_deref(), Some("*.sln"));
        for bad in ["", "..", ".", "a\\b", "C:", "a/b", "*", ".git", ".SSH"] {
            assert!(name(bad, None).is_err(), "{bad}");
        }
        assert!(name("out", Some("*")).is_err() && name("out", Some("é*")).is_err());
        let data = Name {
            dir: "a".into(),
            beside: None,
            safety: Safety::Data,
        };
        assert!(data.checked().is_err());
    }

    #[test]
    fn built_in_ids_are_unique() {
        let mut ids: Vec<_> = builtin().into_iter().map(|b| b.id).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
        assert!(n > 100, "{n}");
    }
}
