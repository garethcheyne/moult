//! One SSH connection. It is refused unless the server shows the expected key.

use std::{
    borrow::Cow,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use russh::{
    client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse as Asked},
    keys::{self, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate},
    ChannelMsg, Disconnect, MethodKind, Preferred,
};
use serde::Serialize;
use tokio::time::timeout;

use crate::{seal, Device, Login, Server};

const CONNECT: Duration = Duration::from_secs(12);
const SIGN_IN: Duration = Duration::from_secs(40);
const COMMAND: Duration = Duration::from_secs(60);
/// The most a short answer may hold. Real ones are a few KB.
const ANSWER: usize = 8 << 20;
pub(crate) const TOO_MUCH: &str = "The server sent far more than expected, so Moult stopped reading.";

/// What a server says it is, for the user to confirm.
#[derive(Debug, Clone, Serialize)]
pub struct HostKey {
    pub key: String,
    pub fingerprint: String,
    /// Such as `ssh-ed25519`.
    pub kind: String,
    /// Whether this PC's own SSH already trusts this key for this server.
    /// `Some(false)`: it trusts a different one, which can mean trouble.
    pub known: Option<bool>,
}

struct Guard {
    expected: Option<PublicKey>,
    shown: Arc<Mutex<Option<PublicKey>>>,
}

impl client::Handler for Guard {
    type Error = russh::Error;
    async fn check_server_key(&mut self, key: &PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        // Certificates are never asked for, so a plain key is all that can come.
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            return Ok(false);
        };
        *self.shown.lock().unwrap() = Some(key.clone());
        Ok(self.expected.as_ref().is_some_and(|e| e.key_data() == key.key_data()))
    }
}

/// Connects as far as the server's key. The key it showed comes back either way.
async fn reach(
    host: &str,
    port: u16,
    expected: Option<PublicKey>,
) -> (Result<Handle<Guard>, String>, Option<PublicKey>) {
    let mut preferred = Preferred::default();
    if let Some(e) = &expected {
        // Ask for the kind of key that was confirmed, or a server with several
        // could show another one.
        let same = |a: &keys::Algorithm| match (a, e.algorithm()) {
            (keys::Algorithm::Rsa { .. }, keys::Algorithm::Rsa { .. }) => true,
            (a, b) => *a == b,
        };
        preferred.key = Cow::Owned(preferred.key.iter().filter(|a| same(a)).cloned().collect());
    }
    let mut config = client::Config::default();
    config.preferred = preferred;
    config.keepalive_interval = Some(Duration::from_secs(20));
    config.nodelay = true;
    let shown = Arc::new(Mutex::new(None));
    let guard = Guard {
        expected,
        shown: shown.clone(),
    };
    let done = match timeout(CONNECT, client::connect(Arc::new(config), (host, port), guard)).await {
        Err(_) => Err(format!(
            "{host} didn’t answer on port {port}. Check the address, and that the server is on."
        )),
        Ok(Err(e)) => Err(explain(&e, host, port)),
        Ok(Ok(h)) => Ok(h),
    };
    let key = shown.lock().unwrap().take();
    (done, key)
}

fn explain(e: &russh::Error, host: &str, port: u16) -> String {
    use std::io::ErrorKind as K;
    match e {
        russh::Error::IO(io) => match io.kind() {
            K::ConnectionRefused => {
                format!("{host} is there, but nothing answers on port {port}. Check that SSH is turned on.")
            }
            K::TimedOut | K::HostUnreachable | K::NetworkUnreachable => {
                format!("{host} didn’t answer. Check the address, and that the server is on.")
            }
            K::ConnectionReset | K::ConnectionAborted | K::UnexpectedEof => {
                format!("{host} closed the connection. It may be blocking this PC after too many tries.")
            }
            // Windows' own code for a name that doesn't exist.
            _ if matches!(io.raw_os_error(), Some(11001..=11004)) => {
                format!("Couldn’t find {host}. Check the name, or use its IP address.")
            }
            _ => format!("Couldn’t connect to {host}: {io}"),
        },
        russh::Error::NoCommonAlgo { .. } => format!("{host} only offers old encryption that Moult doesn’t use."),
        russh::Error::Disconnect | russh::Error::HUP => format!("{host} closed the connection."),
        _ => format!("Couldn’t open a secure connection to {host} on port {port}: {e}"),
    }
}

/// Asks a server for its key, without signing in.
pub async fn host_key(host: &str, port: u16) -> Result<HostKey, String> {
    let (done, key) = reach(host, port, None).await;
    let Some(key) = key else {
        return Err(done.err().unwrap_or_else(|| format!("{host} didn’t show its key.")));
    };
    Ok(HostKey {
        fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
        kind: key.algorithm().to_string(),
        known: match keys::check_known_hosts(host, port, &key) {
            Ok(true) => Some(true),
            Err(keys::Error::KeyChanged { .. }) => Some(false),
            _ => None,
        },
        key: key.to_openssh().map_err(|e| e.to_string())?,
    })
}

pub struct Link {
    handle: Handle<Guard>,
}

pub struct Output {
    pub code: Option<u32>,
    pub out: String,
}

/// What arrives while a command runs.
pub enum Part<'a> {
    Out(&'a [u8]),
    Err(&'a [u8]),
    /// Nothing for a moment.
    Quiet,
}

impl Link {
    async fn connect(server: &Server, host_key: &str) -> Result<Handle<Guard>, String> {
        let expected = PublicKey::from_openssh(host_key)
            .map_err(|_| "The saved key of this server can’t be read. Remove the device and add it again.")?;
        let (done, shown) = reach(&server.host, server.port, Some(expected.clone())).await;
        done.map_err(|e| match shown {
            Some(k) if k.key_data() != expected.key_data() => format!(
                "{} isn’t showing the key you confirmed, so Moult didn’t sign in. That’s normal after the server is reinstalled. If it wasn’t, something may be pretending to be it. To go on, remove the device and add it again.",
                server.host
            ),
            _ => e,
        })
    }

    /// Signs in with Moult's own key.
    pub async fn open(device: &Device) -> Result<Link, String> {
        let key = seal::open(&device.sealed_key)
            .and_then(|k| PrivateKey::from_openssh(k).ok())
            .ok_or("Moult’s key for this server can’t be opened by this Windows account. Remove the device and add it again.")?;
        Link::with_key(&device.server, &device.host_key, key)
            .await?
            .ok_or_else(|| {
                format!(
                    "{} no longer accepts Moult’s key. Remove the device and add it again.",
                    device.server.host
                )
            })
    }

    /// `None` if the server doesn't accept the key.
    pub(crate) async fn with_key(server: &Server, host_key: &str, key: PrivateKey) -> Result<Option<Link>, String> {
        let mut handle = Link::connect(server, host_key).await?;
        let ok = limit(try_key(&mut handle, &server.user, key)).await?;
        Ok(ok.success().then_some(Link { handle }))
    }

    /// Signs in the way the user does, before Moult has a key there.
    pub async fn first(server: &Server, host_key: &str, login: &Login) -> Result<Link, String> {
        // Read the key first: a wrong passphrase needn't reach the server.
        let key = match login {
            Login::KeyFile { path, passphrase } => Some(read_key(path, passphrase)?),
            Login::Password { .. } => None,
        };
        let mut handle = Link::connect(server, host_key).await?;
        let user = &server.user;
        let result = match login {
            Login::KeyFile { .. } => limit(try_key(&mut handle, user, key.expect("read above"))).await?,
            Login::Password { password } => limit(try_password(&mut handle, user, password)).await?,
        };
        match (result, login) {
            (AuthResult::Success, _) => Ok(Link { handle }),
            (
                AuthResult::Failure {
                    partial_success: true, ..
                },
                _,
            ) => Err("This server also wants a second step, such as a code. Moult can’t do that yet.".into()),
            (
                AuthResult::Failure {
                    remaining_methods: m, ..
                },
                Login::Password { .. },
            ) if !m.is_empty()
                && !m.contains(&MethodKind::Password)
                && !m.contains(&MethodKind::KeyboardInteractive) =>
            {
                Err("This server doesn’t take passwords. Sign in with a key file instead.".into())
            }
            (_, Login::Password { .. }) => Err(format!(
                "The server didn’t accept that user name and password.{}",
                root_hint(user)
            )),
            (_, Login::KeyFile { .. }) => Err(format!("The server didn’t accept that key for {user}.")),
        }
    }

    /// Runs a script and returns what it printed.
    pub async fn run(&self, script: &str) -> Result<Output, String> {
        let mut out = Vec::new();
        let code = timeout(
            COMMAND,
            self.stream(script, |p| {
                if let Part::Out(b) = p {
                    out.extend_from_slice(b);
                }
                out.len() <= ANSWER
            }),
        )
        .await
        .map_err(|_| "The server took too long to answer.")??;
        if out.len() > ANSWER {
            return Err(TOO_MUCH.into());
        }
        Ok(Output {
            code,
            out: String::from_utf8_lossy(&out).into_owned(),
        })
    }

    /// Runs a script, handing over its output as it comes. Stops when `each`
    /// returns false. The exit code is `None` if it was stopped.
    pub async fn stream(&self, script: &str, mut each: impl FnMut(Part) -> bool) -> Result<Option<u32>, String> {
        let lost = |e: russh::Error| format!("The connection was lost: {e}");
        let mut channel = self.handle.channel_open_session().await.map_err(lost)?;
        // The account's own shell may not be a POSIX one.
        let command = format!("sh -c {}", crate::quote(&format!("export LC_ALL=C; {script}")));
        channel.exec(true, command).await.map_err(lost)?;
        let mut code = None;
        loop {
            let go = match timeout(Duration::from_millis(400), channel.wait()).await {
                Err(_) => each(Part::Quiet),
                Ok(None) => break,
                Ok(Some(ChannelMsg::Data { data })) => each(Part::Out(&data)),
                Ok(Some(ChannelMsg::ExtendedData { data, .. })) => each(Part::Err(&data)),
                Ok(Some(ChannelMsg::ExitStatus { exit_status })) => {
                    code = Some(exit_status);
                    true
                }
                Ok(Some(ChannelMsg::ExitSignal { .. })) => {
                    return Err("The server stopped the command before it finished.".into())
                }
                Ok(Some(ChannelMsg::Failure)) => {
                    return Err("This account isn’t allowed to run commands on the server.".into())
                }
                Ok(Some(_)) => true,
            };
            if !go {
                let _ = channel.close().await;
                return Ok(None);
            }
        }
        // A finished command always says so; anything else is a dropped line.
        code.map(Some)
            .ok_or_else(|| "The connection was lost before the server finished.".into())
    }

    pub async fn close(self) {
        let _ = self.handle.disconnect(Disconnect::ByApplication, "", "en").await;
    }
}

async fn limit(
    work: impl std::future::Future<Output = Result<AuthResult, russh::Error>>,
) -> Result<AuthResult, String> {
    match timeout(SIGN_IN, work).await {
        Err(_) => Err("The server took too long to answer the sign-in.".into()),
        Ok(Err(e)) => Err(format!("The server ended the sign-in: {e}")),
        Ok(Ok(r)) => Ok(r),
    }
}

async fn try_key(handle: &mut Handle<Guard>, user: &str, key: PrivateKey) -> Result<AuthResult, russh::Error> {
    let hash = if key.algorithm().is_rsa() {
        handle.best_supported_rsa_hash().await?.flatten()
    } else {
        None
    };
    handle
        .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
        .await
}

/// Some servers take a password only as the answer to a question.
async fn try_password(handle: &mut Handle<Guard>, user: &str, password: &str) -> Result<AuthResult, russh::Error> {
    let first = handle.authenticate_password(user, password).await?;
    let AuthResult::Failure {
        remaining_methods,
        partial_success: false,
    } = &first
    else {
        return Ok(first);
    };
    // If passwords are taken directly, that one was wrong: don't try it twice.
    if remaining_methods.contains(&MethodKind::Password)
        || !remaining_methods.contains(&MethodKind::KeyboardInteractive)
    {
        return Ok(first);
    }
    let mut reply = handle.authenticate_keyboard_interactive_start(user, None).await?;
    let mut used = false;
    loop {
        reply = match reply {
            Asked::Success => return Ok(AuthResult::Success),
            Asked::Failure {
                remaining_methods,
                partial_success,
            } => {
                return Ok(AuthResult::Failure {
                    remaining_methods,
                    partial_success,
                })
            }
            Asked::InfoRequest { prompts, .. } if prompts.is_empty() => {
                handle.authenticate_keyboard_interactive_respond(Vec::new()).await?
            }
            // Only one hidden question can be the password. Anything more is a second step.
            Asked::InfoRequest { prompts, .. } if used || prompts.len() > 1 || prompts[0].echo => {
                return Ok(AuthResult::Failure {
                    remaining_methods: remaining_methods.clone(),
                    partial_success: true,
                })
            }
            Asked::InfoRequest { .. } => {
                used = true;
                handle
                    .authenticate_keyboard_interactive_respond(vec![password.into()])
                    .await?
            }
        };
    }
}

fn root_hint(user: &str) -> &'static str {
    if user == "root" {
        " Many servers refuse passwords for root: try a key file or another account."
    } else {
        ""
    }
}

fn read_key(path: &Path, passphrase: &str) -> Result<PrivateKey, String> {
    let pass = (!passphrase.is_empty()).then_some(passphrase);
    keys::load_secret_key(path, pass).map_err(|e| match (e, pass) {
        (keys::Error::IO(e), _) => format!("Couldn’t open that key file: {e}"),
        (keys::Error::KeyIsEncrypted, None) => "That key has a passphrase. Enter it too.".into(),
        (_, Some(_)) => "That passphrase doesn’t open the key.".into(),
        _ => "That file isn’t a private key Moult can read. Pick the one without .pub at the end.".into(),
    })
}
