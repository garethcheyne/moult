//! Deletes things on a throwaway server: `server_lab <port> <user> <password> <pick>...`,
//! where a pick is `path:/srv/x`, `cache:/root/.npm` or `docker:Build cache`.
//! It only talks to this PC, so it can't be pointed at a real server.

use moult_clean::server::{self, Pick};
use moult_remote::{add, host_key, look, remove, Link, Login, Server};

#[tokio::main]
async fn main() -> Result<(), String> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [port, user, password, picks @ ..] = &a[..] else {
        return Err("server_lab <port> <user> <password> <pick>...".into());
    };
    let server = Server {
        host: "127.0.0.1".into(),
        port: port.parse().map_err(|_| "bad port")?,
        user: user.clone(),
    };
    let key = host_key(&server.host, server.port).await?;
    let login = Login::Password {
        password: password.clone(),
    };
    let device = add("lab".into(), "", &server, &key.key, &login).await?;
    let link = Link::open(&device).await?;
    println!("view only: {:?}", look(&link).await?.view_only);
    let facts = server::facts(&link).await?;
    let picks: Vec<Pick> = picks
        .iter()
        .filter_map(|p| {
            let (kind, v) = p.split_once(':')?;
            let v = v.to_string();
            Some(match kind {
                "path" => Pick::Path { path: v },
                "cache" => Pick::Cache { path: v },
                _ => Pick::Docker { name: v },
            })
        })
        .collect();
    for (step, pick) in facts.plan(&picks).iter().zip(&picks) {
        let Some(command) = &step.command else {
            println!("REFUSED {}: {}", step.id, step.refused.as_deref().unwrap_or("?"));
            continue;
        };
        let wrong = server::run(&link, &facts, pick, "something else").await;
        assert_eq!(wrong.status, moult_clean::Status::Skipped);
        let o = server::run(&link, &facts, pick, command).await;
        println!(
            "{:?} {} KB {}: {}",
            o.status,
            o.freed / 1024,
            o.id,
            o.reason.unwrap_or_default()
        );
    }
    link.close().await;
    remove(&device).await
}
