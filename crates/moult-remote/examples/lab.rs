//! Tries everything against a throwaway server: `lab <host> <port> <user> <password>`.
//! For a key file, give `@<file>:<passphrase>` as the password.
//! It adds a key and takes it off again, so never point it at a real one.

use moult_remote::*;
use moult_scan::Progress;

#[tokio::main]
async fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [host, port, user, password] = &a[..] else {
        return Err("lab <host> <port> <user> <password>".into());
    };
    let server = Server {
        host: host.clone(),
        port: port.parse().map_err(|_| "bad port")?,
        user: user.clone(),
    }
    .checked()?;
    let key = host_key(&server.host, server.port).await?;
    println!("key {} {} known {:?}", key.kind, key.fingerprint, key.known);
    let login = |p: &str| match p.strip_prefix('@').and_then(|k| k.rsplit_once(':')) {
        Some((path, pass)) => Login::KeyFile {
            path: path.into(),
            passphrase: pass.into(),
        },
        None => Login::Password { password: p.into() },
    };

    let wrong = add("lab".into(), "", &server, &key.key, &login("wrong")).await;
    println!("wrong password: {}", wrong.err().unwrap_or("ACCEPTED".into()));
    let other = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILM+rvN+ot98qgEN796jTiQfZfG1KaT0PtFDJ/XFSqti";
    let fake = add("lab".into(), "", &server, other, &login(password)).await;
    println!("wrong host key: {}", fake.err().unwrap_or("ACCEPTED".into()));

    let device = add("lab".into(), "", &server, &key.key, &login(password)).await?;
    println!("added {}", device.name);
    let link = Link::open(&device).await?;
    let found = look(&link).await?;
    println!("{found:?}");
    let disk = found.disks.iter().find(|d| d.path == "/").ok_or("no root disk")?;
    let start = std::time::Instant::now();
    for full in [found.full, false] {
        let tree = walk(&link, &disk.path, full, &Progress::default(), |_, _| {})
            .await?
            .ok_or("cancelled")?;
        let top = tree.list(std::path::Path::new("/srv/data"), 9).ok_or("no /srv/data")?;
        println!(
            "full {full}: {} MB in {:?}, unreadable {}",
            tree.bytes() >> 20,
            start.elapsed(),
            tree.map("/".as_ref()).unwrap().unreadable
        );
        for c in top.children {
            println!("  {:?} {} MB, {} files", c.path, c.bytes >> 20, c.files);
        }
        for i in known(&tree) {
            println!("  known {} {} MB, {}", i.id, i.bytes >> 20, i.note);
        }
    }
    let stop = Progress::default();
    stop.cancel();
    println!(
        "cancelled: {}",
        walk(&link, "/", found.full, &stop, |_, _| {}).await?.is_none()
    );
    println!("docker items {}", docker(&link).await.len());
    link.close().await;
    remove(&device).await?;
    println!(
        "after removal: {}",
        Link::open(&device).await.err().unwrap_or("STILL ACCEPTED".into())
    );
    Ok(())
}
