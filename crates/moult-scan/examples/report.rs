//! Prints a scan as text: `cargo run --example report -- [project folder]...`
use std::{collections::BTreeMap, path::PathBuf, sync::Mutex, time::Instant};

use moult_scan::*;

fn main() {
    let mut roots: Vec<PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    if roots.is_empty() {
        roots = suggested_roots();
    }
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    println!("folders: {roots:?}");
    let (start, items) = (Instant::now(), Mutex::new(Vec::new()));
    let progress = Progress::default();
    scan(&roots, &Rules::default(), &progress, &|e| match e {
        Event::Item(i) => items.lock().unwrap().push(i),
        Event::Docker(d) => println!("[{:.1}s] {d:?}", start.elapsed().as_secs_f32()),
        Event::BadRoot(p) => println!("could not read {}", p.display()),
    });
    println!("{:.1}s, {:?} files", start.elapsed().as_secs_f32(), progress.files);
    for d in drives() {
        println!("{} {:.1} GB free of {:.1}", d.name, gb(d.free), gb(d.total));
    }
    let mut groups: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    for i in items.into_inner().unwrap() {
        groups.entry(format!("{:?}/{}", i.area, i.group)).or_default().push(i);
    }
    for (g, mut v) in groups {
        v.sort_by_key(|i| std::cmp::Reverse(i.bytes));
        let shared: u64 = v.iter().filter(|i| i.shared).map(|i| i.bytes).sum();
        println!(
            "\n{g}: {} items, {:.1} GB ({:.1} shared)",
            v.len(),
            gb(v.iter().map(|i| i.bytes).sum()),
            gb(shared)
        );
        for i in v.iter().take(6) {
            println!(
                "  {:7.2} {:?}{} {} - {}{}",
                gb(i.bytes),
                i.safety,
                if i.shared { "*" } else { "" },
                i.name,
                i.note,
                if i.unreadable > 0 {
                    format!(" [{} unreadable]", i.unreadable)
                } else {
                    String::new()
                }
            );
        }
    }
}
