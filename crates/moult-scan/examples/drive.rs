//! Prints the largest folders on a drive: `cargo run --example drive -- C:`
use moult_scan::*;

fn main() {
    let drive = std::env::args().nth(1).unwrap_or("C:".into());
    let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
    let (start, scan) = (std::time::Instant::now(), DriveScan::new(&drive));
    let tree = scan.run().expect("could not read the drive");
    println!("{:.1}s, {:?} files", start.elapsed().as_secs_f32(), scan.progress.files);
    let d = drives().into_iter().find(|d| d.name == drive).expect("no such drive");
    println!(
        "found {:.1} GB, in use {:.1} GB",
        gb(tree.bytes()),
        gb(d.total - d.free)
    );
    let map = tree.map(format!("{drive}\\").as_ref()).unwrap();
    println!("{} folders couldn't be read", map.unreadable);
    for c in map.children.iter().take(14) {
        println!("{:8.1} {} ({} files)", gb(c.bytes), c.name, c.files);
        for c in c.children.iter().take(4) {
            println!("    {:8.1} {}", gb(c.bytes), c.name);
        }
    }
    println!("\nbiggest files");
    for f in tree.biggest().iter().take(12) {
        println!("{:8.1} {}", gb(f.bytes), f.path.display());
    }
}
