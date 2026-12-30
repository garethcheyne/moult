//! Servers over SSH: signs in, lists their disks and measures what is on them.
//!
//! Works with any system that has a POSIX shell, such as Linux, macOS, the BSDs
//! and most storage boxes. Nothing is installed there, and the commands here
//! only read: deleting is in `moult-clean`. The one thing this changes is the line with Moult's own key in
//! `~/.ssh/authorized_keys`: see `access.rs`.

mod access;
mod known;
mod link;
mod look;
mod seal;
mod walk;

use serde::{Deserialize, Serialize};

pub use access::{add, remove};
pub use known::{docker, known, which};
pub use link::{host_key, HostKey, Link, Part};
pub use look::{look, unescape, Disk, Look};
pub use walk::walk;

/// Where to sign in, and as whom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub user: String,
}

impl Server {
    /// The same details without stray spaces, or what is wrong with them.
    pub fn checked(&self) -> Result<Server, String> {
        let host = self.host.trim().trim_matches(['[', ']']).to_string();
        let user = self.user.trim().to_string();
        let odd = |s: &str| s.is_empty() || s.chars().any(|c| c.is_whitespace() || c.is_control());
        if odd(&host) || host.contains(['/', '@']) {
            return Err("Enter the server’s name or IP address, such as 192.168.1.20.".into());
        }
        if odd(&user) {
            return Err("Enter the user name you sign in with.".into());
        }
        if self.port == 0 {
            return Err("The port must be between 1 and 65535. SSH normally uses 22.".into());
        }
        Ok(Server {
            host,
            user,
            port: self.port,
        })
    }
}

/// How to sign in the first time. Never saved.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Login {
    Password {
        password: String,
    },
    KeyFile {
        path: std::path::PathBuf,
        passphrase: String,
    },
}

/// A server Moult has its own key for.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub server: Server,
    /// The server's public key, which it must show every time.
    pub host_key: String,
    /// Moult's public key there.
    pub public_key: String,
    /// Moult's private key, readable only by this Windows account on this PC.
    sealed_key: String,
    /// Whether the user lets Moult delete there. Off until they say so.
    #[serde(default)]
    pub cleaning: bool,
}

/// Quotes a value for a POSIX shell.
pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_can_never_end_its_quotes() {
        assert_eq!(quote("/a b"), "'/a b'");
        assert_eq!(quote("x'; rm -rf /; '"), r"'x'\''; rm -rf /; '\'''");
    }

    #[test]
    fn details_are_checked() {
        let s = |host: &str, user: &str, port| {
            Server {
                host: host.into(),
                user: user.into(),
                port,
            }
            .checked()
        };
        assert_eq!(s(" nas.local ", "me", 22).unwrap().host, "nas.local");
        assert_eq!(s("[fe80::1]", "me", 22).unwrap().host, "fe80::1");
        for bad in [
            s("", "me", 22),
            s("a b", "me", 22),
            s("me@nas", "me", 22),
            s("nas", "", 22),
            s("nas", "me", 0),
        ] {
            assert!(bad.is_err());
        }
    }
}
