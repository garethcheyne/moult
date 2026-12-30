//! Prints how each repository compares with its remote: `cargo run --example repos -- <folder>...`
use std::{path::PathBuf, sync::Mutex};

fn main() {
    let roots: Vec<PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    let all = Mutex::new(Vec::new());
    moult_scan::repos::scan(&roots, &Default::default(), &|r| all.lock().unwrap().push(r));
    let mut all = all.into_inner().unwrap();
    all.sort_by_key(|r| (format!("{:?}", r.state), r.name.clone()));
    for r in all {
        println!("{:12} {:80} {}", format!("{:?}", r.state), r.name, r.reasons.join("; "));
    }
}
