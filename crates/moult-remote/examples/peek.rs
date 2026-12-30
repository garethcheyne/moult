//! Measures a server without adding a key or changing anything:
//! `peek <host> <port> <user> <key file> [disk]`. Only for servers this PC already trusts.

use moult_remote::*;
use moult_scan::Progress;

#[tokio::main]
async fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [host, port, user, path, rest @ ..] = &a[..] else {
        return Err("peek <host> <port> <user> <key file> [disk]".into());
    };
    let server = Server {
        host: host.clone(),
        port: port.parse().map_err(|_| "bad port")?,
        user: user.clone(),
    }
    .checked()?;
    let key = host_key(&server.host, server.port).await?;
    if key.known != Some(true) {
        return Err("This PC doesn't already trust that server.".into());
    }
    let login = Login::KeyFile {
        path: path.into(),
        passphrase: String::new(),
    };
    let link = Link::first(&server, &key.key, &login).await?;
    let found = look(&link).await?;
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    println!(
        "{} | {} | admin {} | find {} | network {:?}",
        found.name, found.system, found.admin, found.full, found.network
    );
    for d in &found.disks {
        println!("disk {} used {:.1} of {:.1} GB", d.path, gb(d.used), gb(d.total));
    }
    for i in docker(&link).await {
        println!("docker {} {:.1} GB", i.name, gb(i.bytes));
    }
    for d in found.disks.iter().filter(|d| rest.is_empty() || rest.contains(&d.path)) {
        let start = std::time::Instant::now();
        let mut said = 0;
        let show = |t: moult_scan::Tree, files: u64| {
            if start.elapsed().as_secs() / 15 > said {
                said = start.elapsed().as_secs() / 15;
                println!("  {:?}: {files} files, {:.1} GB", start.elapsed(), gb(t.bytes()));
            }
        };
        let tree = walk(&link, &d.path, found.full, &Progress::default(), show)
            .await?
            .ok_or("cancelled")?;
        let top = tree.list(d.path.as_ref(), 8).ok_or("nothing there")?;
        println!(
            "== {} measured {:.1} GB, {} files, {} closed, {:?}",
            d.path,
            gb(tree.bytes()),
            top.files,
            top.unreadable,
            start.elapsed()
        );
        for c in top.children {
            println!("  {} {:.1} GB", c.path.display(), gb(c.bytes));
        }
        for i in known(&tree) {
            println!("  known {:?} {} {:.2} GB", i.safety, i.id, gb(i.bytes));
        }
    }
    link.close().await;
    Ok(())
}
