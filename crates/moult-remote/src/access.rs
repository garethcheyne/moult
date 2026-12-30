//! Adds and removes Moult's own key. Deleting is in `moult-clean`.

use russh::keys::{key::safe_rng, ssh_key::LineEnding, Algorithm, PrivateKey};

use crate::{look, quote, seal, Device, Link, Login, Server};

/// The key can run commands, which measuring needs, but can't open tunnels or
/// a terminal. Old servers know these names too, unlike `restrict`.
const LIMITS: &str = "no-port-forwarding,no-agent-forwarding,no-X11-forwarding,no-pty";

/// Signs in once, adds a new key for Moult, and checks that it works. If it
/// doesn't, the key is taken off again and nothing is saved.
pub async fn add(id: String, name: &str, server: &Server, host_key: &str, login: &Login) -> Result<Device, String> {
    let link = Link::first(server, host_key, login).await?;
    // Checks that it's a system Moult can measure before changing anything.
    let found = look(&link).await?;

    let mut key = PrivateKey::random(&mut safe_rng(), Algorithm::Ed25519).map_err(|e| e.to_string())?;
    key.set_comment(format!("moult-{id}"));
    let public = key.public_key().to_openssh().map_err(|e| e.to_string())?;
    let secret = key.to_openssh(LineEnding::LF).map_err(|e| e.to_string())?;
    let device = Device {
        id,
        name: match name.trim() {
            "" if found.name.is_empty() => server.host.clone(),
            "" => found.name,
            n => n.into(),
        },
        server: server.clone(),
        host_key: host_key.into(),
        public_key: public.clone(),
        sealed_key: seal::seal(&secret).ok_or("Windows couldn’t encrypt the new key, so nothing was added.")?,
        cleaning: false,
    };

    let added = link.run(&add_script(&public)).await?;
    let works = match added.code {
        Some(0) => match Link::with_key(server, host_key, key).await {
            Ok(Some(l)) => {
                let ok = l.run("echo ready").await.is_ok_and(|o| o.out.trim() == "ready");
                l.close().await;
                ok
            }
            _ => false,
        },
        _ => false,
    };
    if !works {
        let undone = link.run(&remove_script(&public)).await.is_ok_and(|o| o.code == Some(0));
        link.close().await;
        let why = if added.code == Some(0) {
            "You signed in, but the server doesn’t accept keys from ~/.ssh/authorized_keys for this account."
        } else {
            "You signed in, but Moult couldn’t save its key in ~/.ssh/authorized_keys. The account may have no home folder, or its disk may be full."
        };
        let left = if undone {
            " Nothing was kept.".into()
        } else {
            format!(" Remove the line ending in moult-{} from that file.", device.id)
        };
        return Err(format!("{why}{left}"));
    }
    link.close().await;
    Ok(device)
}

/// Takes Moult's key off the server.
pub async fn remove(device: &Device) -> Result<(), String> {
    let link = Link::open(device).await?;
    let done = link.run(&remove_script(&device.public_key)).await?;
    link.close().await;
    match done.code {
        Some(0) => Ok(()),
        _ => Err("The server didn’t let Moult change ~/.ssh/authorized_keys.".into()),
    }
}

/// The part of the key that identifies it: base64, so safe to search for.
fn blob(public: &str) -> &str {
    public.split(' ').nth(1).unwrap_or(public)
}

fn add_script(public: &str) -> String {
    format!(
        r#"umask 077; f="$HOME/.ssh/authorized_keys"
mkdir -p "$HOME/.ssh" && touch "$f" || exit 1
[ -z "$(tail -c 1 "$f")" ] || echo >> "$f" || exit 1
echo {line} >> "$f" || exit 1
grep -qF {blob} "$f" || exit 1
if command -v restorecon >/dev/null 2>&1; then restorecon "$HOME/.ssh" "$f" >/dev/null 2>&1; fi
exit 0"#,
        line = quote(&format!("{LIMITS} {public}")),
        blob = quote(blob(public)),
    )
}

/// Writes through the existing file, which may be a link or have its own
/// permissions. The copy stays if that fails, so no one is locked out.
fn remove_script(public: &str) -> String {
    format!(
        r#"umask 077; f="$HOME/.ssh/authorized_keys"
[ -f "$f" ] || exit 0
grep -qF {blob} "$f" || exit 0
t="$HOME/.ssh/authorized_keys.moult"
grep -vF {blob} "$f" > "$t"; [ $? -le 1 ] || exit 1
cat "$t" > "$f" && cmp -s "$t" "$f" || exit 1
rm -f "$t""#,
        blob = quote(blob(public)),
    )
}
