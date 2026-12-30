//! Prints which folders belong to which app: `cargo run --example apps`
fn main() {
    let apps = moult_scan::apps::installed();
    println!("{} apps", apps.len());
    for o in moult_scan::apps::owned(&apps) {
        let state = if o.missing {
            "MISSING"
        } else if o.id.is_none() {
            "tool"
        } else if o.program {
            "program"
        } else {
            "data"
        };
        println!("{state:8} {:38} {}", o.app, o.path.display());
    }
}
