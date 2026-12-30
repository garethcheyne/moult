//! Makes a real user on this PC and removes them again, so it only runs where that is wanted:
//! as administrator, with MOULT_USER_TEST=1. The release workflow does, on a throwaway PC.
#![cfg(windows)]

use std::{fs, path::PathBuf, process::Command};

use moult_clean::{users::remove, Status};
use moult_scan::users::{elevated, listed, users, Account, User};
use windows_sys::Win32::UI::Shell::CreateProfile;

fn net(args: &[&str]) -> bool {
    Command::new("net").args(args).output().unwrap().status.success()
}

/// Makes an account, and signs it in as far as having a profile.
fn person(name: &str) -> User {
    assert!(net(&["user", name, "Moult-t3st!pw", "/add"]), "couldn't make {name}");
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", &format!("(Get-LocalUser {name}).SID.Value")])
        .output()
        .unwrap();
    let sid = String::from_utf8(out.stdout).unwrap().trim().to_string();
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let (id, user, mut path) = (wide(&sid), wide(name), [0u16; 260]);
    // SAFETY: the strings end in a null, and the buffer's size is given.
    let code = unsafe { CreateProfile(id.as_ptr(), user.as_ptr(), path.as_mut_ptr(), 260) };
    assert_eq!(code, 0, "couldn't make a profile for {name}");
    find(&sid).expect("Windows lists the new user")
}

fn find(sid: &str) -> Option<User> {
    users().unwrap().into_iter().find(|u| u.sid == sid)
}

#[test]
fn a_user_who_left_goes_completely() {
    if std::env::var_os("MOULT_USER_TEST").is_none() {
        return;
    }
    assert!(elevated(), "run this as administrator");

    // Someone whose file is open stays whole.
    let u = person("moult-one");
    assert_eq!((u.account, &u.locked, &u.keep_account), (Account::Local, &None, &None));
    let file = u.folder.join("Documents").join("a.txt");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "work").unwrap();
    let open = fs::File::open(&file).unwrap();
    let o = remove(&u.sid, true, 4);
    assert_eq!((o.status, o.freed), (Status::Skipped, 0), "{:?}", o.reason);
    let why = o.reason.unwrap();
    println!("{why}");
    assert!(
        why.contains(r"Documents\a.txt") && !why.starts_with("Something"),
        "{why}"
    );
    assert!(file.exists() && listed(&u.sid) && net(&["user", "moult-one"]));
    drop(open);

    // Links inside point at things that must stay.
    let precious = PathBuf::from(format!(r"{}\moult-precious", std::env::var("SystemDrive").unwrap()));
    fs::create_dir_all(&precious).unwrap();
    fs::write(precious.join("a"), "").unwrap();
    let made = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(u.folder.join("link"))
        .arg(&precious)
        .output()
        .unwrap();
    assert!(made.status.success());

    // Then the folder, the record and the account all go.
    let o = remove(&u.sid, true, 4);
    assert_eq!((o.status, o.freed), (Status::Cleaned, 4), "{:?}", o.reason);
    assert!(!u.folder.exists() && !listed(&u.sid) && !net(&["user", "moult-one"]));
    assert!(precious.join("a").exists(), "a link was followed");
    fs::remove_dir_all(precious).unwrap();

    // Files only: the account stays, and can start afresh.
    let u = person("moult-two");
    assert_eq!(remove(&u.sid, false, 0).status, Status::Cleaned);
    assert!(!u.folder.exists() && !listed(&u.sid) && net(&["user", "moult-two"]));
    assert!(net(&["user", "moult-two", "/delete"]));

    // Their account was deleted without them, which is how these get left behind.
    let u = person("moult-three");
    assert!(net(&["user", "moult-three", "/delete"]));
    let left = find(&u.sid).unwrap();
    assert_eq!(
        (left.account, left.name.as_str(), &left.locked),
        (Account::Missing, "moult-three", &None)
    );
    assert_eq!(remove(&u.sid, true, 0).status, Status::Cleaned);
    assert!(!u.folder.exists() && !listed(&u.sid));

    // You, and anyone signed in, stay.
    for u in users().unwrap().iter().filter(|u| u.locked.is_some()) {
        assert_eq!(remove(&u.sid, false, 0).status, Status::Skipped);
        assert!(u.folder.exists() && listed(&u.sid));
    }
    assert_eq!(remove("S-1-5-18", false, 0).status, Status::Skipped);
}
