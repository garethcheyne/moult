//! Compacts one virtual disk: `cargo run -p moult-clean --example compact -- <file.vhdx>`

fn main() {
    let disk = std::env::args_os().nth(1).expect("give the path of a .vhdx file");
    let done = moult_clean::compact::compact(disk.as_ref(), &|p| eprintln!("{:.0}%", p * 100.0));
    println!("{done:?}");
}
