//! People who have signed in to this PC, from Windows' own list of user profiles.
//! Reading it needs no administrator. Reading what's in their folders does.

use std::path::PathBuf;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Account {
    /// Made on this PC.
    Local,
    /// From a company's directory, or a work or school account.
    Work,
    /// Deleted, or this PC can't reach the directory it came from.
    Missing,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    /// Windows' ID for the account.
    pub sid: String,
    pub name: String,
    pub folder: PathBuf,
    pub account: Account,
    /// An administrator of this PC. Only known for local accounts.
    pub admin: bool,
    /// When they last signed in or out, in Unix milliseconds.
    pub last_used: Option<u64>,
    /// Why nothing of theirs can be removed.
    pub locked: Option<String>,
    /// Why their local account must stay, even if their files go.
    pub keep_account: Option<String>,
}

#[cfg(windows)]
pub use real::*;

#[cfg(windows)]
mod real {
    use std::{
        collections::HashSet,
        ffi::c_void,
        fs,
        path::{Path, PathBuf},
        ptr::{null, null_mut},
    };

    use windows_sys::Win32::{
        Foundation::{CloseHandle, LocalFree, HANDLE},
        NetworkManagement::NetManagement::{
            NetApiBufferFree, NetUserEnum, FILTER_NORMAL_ACCOUNT, MAX_PREFERRED_LENGTH, UF_ACCOUNTDISABLE, USER_INFO_3,
            USER_PRIV_ADMIN,
        },
        Security::{
            Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW},
            GetTokenInformation, LookupAccountNameW, LookupAccountSidW, TokenElevation, TokenUser, PSID,
            TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    use winreg::{
        enums::{HKEY_LOCAL_MACHINE, HKEY_USERS},
        RegKey,
    };

    use super::{Account, User};

    const PROFILES: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }
    /// SAFETY: `p` must be null or end in a null.
    unsafe fn text(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let n = (0..).take_while(|&i| *p.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }

    /// Something Windows says about the account running Moult.
    /// Windows wants `room` to be exact for some of these, and refuses a bigger one.
    fn token<T>(class: i32, room: usize, read: impl FnOnce(*const c_void) -> T) -> Option<T> {
        // Aligned for the pointers inside, and big enough for any account's ID.
        let mut buffer = [0u64; 64];
        let (mut handle, mut size): (HANDLE, u32) = (null_mut(), 0);
        // SAFETY: the buffer outlives the call and its size is given. The handle is closed once.
        unsafe {
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut handle) == 0 {
                return None;
            }
            let room = room.min(size_of_val(&buffer)) as u32;
            let ok = GetTokenInformation(handle, class, buffer.as_mut_ptr().cast(), room, &mut size);
            CloseHandle(handle);
            (ok != 0).then(|| read(buffer.as_ptr().cast()))
        }
    }

    fn rights() -> Option<bool> {
        // SAFETY: this class fills in a TOKEN_ELEVATION.
        token(TokenElevation, size_of::<TOKEN_ELEVATION>(), |p| unsafe {
            (*p.cast::<TOKEN_ELEVATION>()).TokenIsElevated != 0
        })
    }

    /// Whether Moult is running as an administrator.
    pub fn elevated() -> bool {
        rights().unwrap_or(false)
    }

    fn me() -> Option<String> {
        // SAFETY: this class fills in a TOKEN_USER, whose ID is in the same buffer.
        token(TokenUser, 512, |p| unsafe {
            sid_text((*p.cast::<TOKEN_USER>()).User.Sid)
        })?
    }

    /// SAFETY: `sid` must be a valid ID.
    unsafe fn sid_text(sid: PSID) -> Option<String> {
        let mut out = null_mut();
        if ConvertSidToStringSidW(sid, &mut out) == 0 {
            return None;
        }
        let s = text(out);
        LocalFree(out.cast());
        Some(s)
    }

    /// The name of this PC.
    pub fn computer() -> String {
        std::env::var("COMPUTERNAME").unwrap_or_default()
    }

    /// The first part of the ID of every account made on this PC.
    fn machine() -> Option<String> {
        let name = wide(&computer());
        let mut sid = [0u64; 16];
        let mut domain = [0u16; 256];
        let (mut sid_size, mut domain_size, mut kind) = (size_of_val(&sid) as u32, 256, 0);
        // SAFETY: the buffers outlive the call and their sizes are given.
        unsafe {
            let id = sid.as_mut_ptr().cast();
            let ok = LookupAccountNameW(
                null(),
                name.as_ptr(),
                id,
                &mut sid_size,
                domain.as_mut_ptr(),
                &mut domain_size,
                &mut kind,
            );
            (ok != 0).then(|| sid_text(id)).flatten()
        }
    }

    /// An account's domain and name.
    fn lookup(sid: &str) -> Option<(String, String)> {
        let sid = wide(sid);
        let (mut name, mut domain) = ([0u16; 512], [0u16; 512]);
        let (mut n, mut d, mut kind, mut id) = (512, 512, 0, null_mut());
        // SAFETY: the buffers outlive the call and end in a null when it works. The ID is freed once.
        unsafe {
            if ConvertStringSidToSidW(sid.as_ptr(), &mut id) == 0 {
                return None;
            }
            let ok = LookupAccountSidW(
                null(),
                id,
                name.as_mut_ptr(),
                &mut n,
                domain.as_mut_ptr(),
                &mut d,
                &mut kind,
            );
            LocalFree(id);
            (ok != 0).then(|| (text(domain.as_ptr()), text(name.as_ptr())))
        }
    }

    #[derive(Debug, Clone)]
    struct Local {
        rid: u32,
        name: String,
        admin: bool,
        enabled: bool,
    }

    /// Every account made on this PC, or `None` if Windows wouldn't say.
    fn locals() -> Option<Vec<Local>> {
        let (mut buffer, mut read, mut total) = (null_mut(), 0, 0);
        // SAFETY: Windows allocates `read` entries, which are copied before it is freed.
        unsafe {
            let code = NetUserEnum(
                null(),
                3,
                FILTER_NORMAL_ACCOUNT,
                &mut buffer,
                MAX_PREFERRED_LENGTH,
                &mut read,
                &mut total,
                null_mut(),
            );
            let list = (code == 0 && !buffer.is_null()).then(|| {
                std::slice::from_raw_parts(buffer.cast::<USER_INFO_3>(), read as usize)
                    .iter()
                    .map(|u| Local {
                        rid: u.usri3_user_id,
                        name: text(u.usri3_name),
                        admin: u.usri3_priv == USER_PRIV_ADMIN,
                        enabled: u.usri3_flags & UF_ACCOUNTDISABLE == 0,
                    })
                    .collect()
            });
            if !buffer.is_null() {
                NetApiBufferFree(buffer.cast());
            }
            list
        }
    }

    /// Accounts that Windows services sign in with, in lower case.
    fn service_accounts() -> std::io::Result<HashSet<String>> {
        let all = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SYSTEM\CurrentControlSet\Services")?;
        let names = all.enum_keys().collect::<Result<Vec<_>, _>>()?;
        // Windows closes a few of its own to everyone, and most have no account.
        Ok(names
            .iter()
            .filter_map(|k| all.open_subkey(k).ok()?.get_value::<String, _>("ObjectName").ok())
            .map(|n| n.to_lowercase())
            .collect())
    }

    /// One line of Windows' list.
    #[derive(Debug, Clone)]
    struct Entry {
        sid: String,
        folder: PathBuf,
        last_used: Option<u64>,
        damaged: bool,
    }

    /// What decides who must stay.
    struct Facts {
        me: String,
        /// Where Windows keeps users, such as `C:\Users`.
        home: PathBuf,
        signed_in: HashSet<String>,
        services: HashSet<String>,
        machine: String,
        locals: Vec<Local>,
        computer: String,
    }

    fn expand(path: &str) -> PathBuf {
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        match path.get(..13) {
            Some(start) if start.eq_ignore_ascii_case("%SystemDrive%") => format!("{drive}{}", &path[13..]).into(),
            _ => path.into(),
        }
    }

    /// People have IDs that start like this. Windows' own accounts, services and app pools don't.
    fn is_person(sid: &str) -> bool {
        (sid.starts_with("S-1-5-21-") || sid.starts_with("S-1-12-1-"))
            && sid[2..].bytes().all(|b| b.is_ascii_digit() || b == b'-')
    }

    fn entries(list: &RegKey) -> Vec<Entry> {
        let keys: Vec<String> = list.enum_keys().flatten().collect();
        keys.iter()
            .filter(|k| is_person(k))
            .filter_map(|sid| {
                let key = list.open_subkey(sid).ok()?;
                let time = |name: &str| {
                    let part = |end: &str| key.get_value::<u32, _>(format!("{name}{end}")).map(u64::from);
                    filetime(part("High").ok()?, part("Low").ok()?)
                };
                Some(Entry {
                    folder: expand(&key.get_value::<String, _>("ProfileImagePath").ok()?),
                    last_used: time("LocalProfileLoadTime").max(time("LocalProfileUnloadTime")),
                    // Windows sets the good record aside like this when it can't load a user.
                    damaged: keys.iter().any(|k| k.eq_ignore_ascii_case(&format!("{sid}.bak"))),
                    sid: sid.clone(),
                })
            })
            .collect()
    }

    /// Windows counts in tenths of a microsecond since 1601.
    fn filetime(high: u64, low: u64) -> Option<u64> {
        ((high << 32 | low) / 10_000)
            .checked_sub(11_644_473_600_000)
            .filter(|&t| t > 0)
    }

    fn same(a: &Path, b: &Path) -> bool {
        a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
    }

    fn judge(e: &Entry, all: &[Entry], f: &Facts, found: Option<(String, String)>) -> User {
        let rid = e
            .sid
            .strip_prefix(&format!("{}-", f.machine))
            .and_then(|r| r.parse::<u32>().ok());
        let local = rid.and_then(|r| f.locals.iter().find(|l| l.rid == r));
        let account = match (local, rid, &found) {
            (Some(_), ..) => Account::Local,
            (None, None, Some(_)) => Account::Work,
            _ => Account::Missing,
        };
        let folder_name = e.folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let name = local
            .map(|l| l.name.clone())
            .or(found.as_ref().map(|(_, n)| n.clone()))
            .unwrap_or(folder_name.clone());
        let serves = || {
            let n = name.to_lowercase();
            let mut forms = vec![
                format!(r".\{n}"),
                format!(r"{}\{n}", f.computer.to_lowercase()),
                n.clone(),
            ];
            if let Some((domain, n)) = &found {
                forms.push(format!(r"{domain}\{n}").to_lowercase());
            }
            // Also `name@company.com` and `company.com\name`, whose short form isn't known here.
            let long = |s: &String| {
                s.starts_with(&format!("{n}@"))
                    || s.split_once('\\')
                        .is_some_and(|(d, u)| d.contains('.') && d != "." && u == n)
            };
            forms.iter().any(|x| f.services.contains(x)) || f.services.iter().any(long)
        };
        let shared = |a: &&Entry| a.sid != e.sid && (a.folder.starts_with(&e.folder) || same(&a.folder, &e.folder));
        let reserved =
            ["default", "default user", "public", "all users"].contains(&folder_name.to_lowercase().as_str());
        let locked = if e.sid == f.me {
            Some("This is the account you’re using")
        } else if f.signed_in.contains(&e.sid.to_lowercase()) {
            Some("Signed in now, or something is running as them. Sign them out or restart the PC first")
        } else if e.damaged {
            Some("Windows couldn’t load this user properly and kept a second record. Repair that first")
        } else if serves() {
            Some("A Windows service runs as this user, and would stop working")
        } else if reserved || !e.folder.parent().is_some_and(|p| same(p, &f.home)) {
            Some("Their folder isn’t where Windows keeps users")
        } else if all.iter().any(|a| shared(&a)) {
            Some("Another user has the same folder")
        } else if fs::symlink_metadata(&e.folder).is_ok_and(|m| m.is_symlink()) {
            Some("Their folder is a link to another place")
        } else {
            None
        };
        let keep_account = local.and_then(|l| {
            let other = |o: &Local| o.rid != l.rid && o.admin && o.enabled;
            if l.rid < 1000 {
                Some("This account is part of Windows")
            } else if l.admin && l.enabled && !f.locals.iter().any(other) {
                Some("It’s the only local administrator, and without one you could lose control of this PC")
            } else {
                None
            }
        });
        User {
            sid: e.sid.clone(),
            name,
            folder: e.folder.clone(),
            account,
            admin: local.is_some_and(|l| l.admin),
            last_used: e.last_used,
            locked: locked.map(Into::into),
            keep_account: keep_account.map(Into::into),
        }
    }

    /// Everyone with a profile on this PC. An error means Moult can't tell who is safe to remove.
    pub fn users() -> Result<Vec<User>, String> {
        let hidden = || "Windows didn’t show its list of users.".to_string();
        let oops = |_: std::io::Error| hidden();
        let machine_key = RegKey::predef(HKEY_LOCAL_MACHINE);
        let kind: String = machine_key
            .open_subkey(r"SYSTEM\CurrentControlSet\Control\ProductOptions")
            .and_then(|k| k.get_value("ProductType"))
            .map_err(oops)?;
        if kind.eq_ignore_ascii_case("LanmanNT") {
            return Err(
                "This is a domain controller. Its accounts are the whole company’s, so Moult leaves them alone.".into(),
            );
        }
        let list = machine_key.open_subkey(PROFILES).map_err(oops)?;
        let home: String = list.get_value("ProfilesDirectory").map_err(oops)?;
        let entries = entries(&list);
        let facts = Facts {
            me: me().ok_or_else(hidden)?,
            home: expand(&home),
            signed_in: RegKey::predef(HKEY_USERS)
                .enum_keys()
                .map(|k| k.map(|k| k.to_lowercase()))
                .collect::<Result<_, _>>()
                .map_err(oops)?,
            services: service_accounts().map_err(oops)?,
            machine: machine().ok_or_else(hidden)?,
            locals: locals().ok_or_else(hidden)?,
            computer: computer(),
        };
        Ok(entries
            .iter()
            .map(|e| judge(e, &entries, &facts, lookup(&e.sid)))
            .collect())
    }

    /// Whether Windows still lists this user.
    pub fn listed(sid: &str) -> bool {
        is_person(sid)
            && RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey(format!(r"{PROFILES}\{sid}"))
                .is_ok()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const PC: &str = "S-1-5-21-1-2-3";

        fn entry(sid: &str, folder: &str) -> Entry {
            Entry {
                sid: sid.into(),
                folder: folder.into(),
                last_used: None,
                damaged: false,
            }
        }
        fn local(rid: u32, name: &str, admin: bool) -> Local {
            Local {
                rid,
                name: name.into(),
                admin,
                enabled: rid >= 1000,
            }
        }
        fn facts() -> Facts {
            Facts {
                me: format!("{PC}-1001"),
                home: r"C:\Users".into(),
                signed_in: [format!("{PC}-1003").to_lowercase()].into(),
                services: [
                    r".\runner".to_string(),
                    r"corp\robot".into(),
                    "mail@corp.example".into(),
                    r"corp.example\backup".into(),
                ]
                .into(),
                machine: PC.into(),
                locals: vec![
                    local(500, "Administrator", true),
                    local(1001, "me", true),
                    local(1002, "left", false),
                    local(1003, "busy", false),
                    local(1004, "runner", false),
                ],
                computer: "PC".into(),
            }
        }
        fn one(e: &Entry) -> User {
            judge(e, std::slice::from_ref(e), &facts(), None)
        }

        #[test]
        fn only_people_who_left_can_go() {
            let left = one(&entry(&format!("{PC}-1002"), r"C:\Users\left"));
            assert_eq!(
                (left.locked, left.keep_account, left.account),
                (None, None, Account::Local)
            );
            for (rid, folder) in [
                (1001, r"C:\Users\me"),
                (1003, r"C:\Users\busy"),
                (1004, r"C:\Users\runner"),
                (1002, r"C:\Users"),
                (1002, r"C:\Users\left\deeper"),
                (1002, r"C:\Windows"),
                (1002, r"C:\Users\Public"),
                (1002, r"D:\left"),
            ] {
                assert!(
                    one(&entry(&format!("{PC}-{rid}"), folder)).locked.is_some(),
                    "{rid} {folder}"
                );
            }
            let bad = Entry {
                damaged: true,
                ..entry(&format!("{PC}-1002"), r"C:\Users\left")
            };
            assert!(one(&bad).locked.is_some());
        }

        #[test]
        fn a_folder_two_users_share_stays() {
            let all = [
                entry(&format!("{PC}-1002"), r"C:\Users\left"),
                entry(&format!("{PC}-1009"), r"c:\users\LEFT"),
            ];
            assert!(judge(&all[0], &all, &facts(), None).locked.is_some());
        }

        #[test]
        fn work_accounts_and_missing_ones_are_told_apart() {
            let e = entry("S-1-5-21-9-9-9-5000", r"C:\Users\ann");
            let ann = judge(
                &e,
                std::slice::from_ref(&e),
                &facts(),
                Some(("CORP".into(), "ann".into())),
            );
            assert_eq!((ann.account, ann.locked), (Account::Work, None));
            assert_eq!(one(&e).account, Account::Missing);
            assert_eq!(
                one(&entry(&format!("{PC}-1050"), r"C:\Users\old")).account,
                Account::Missing
            );
            for name in ["robot", "mail", "backup"] {
                let u = judge(
                    &e,
                    std::slice::from_ref(&e),
                    &facts(),
                    Some(("CORP".into(), name.into())),
                );
                assert!(u.locked.is_some(), "{name} runs a service");
            }
        }

        #[test]
        fn the_last_administrator_keeps_their_account() {
            let mut f = facts();
            let e = entry(&format!("{PC}-1001"), r"C:\Users\me");
            f.me = "someone from the domain".into();
            let keeps = |f: &Facts| judge(&e, std::slice::from_ref(&e), f, None).keep_account.is_some();
            assert!(keeps(&f), "the built-in Administrator is turned off");
            f.locals.push(local(1005, "it", true));
            assert!(!keeps(&f));
            let built_in = entry(&format!("{PC}-500"), r"C:\Users\Administrator");
            assert!(judge(&built_in, std::slice::from_ref(&built_in), &f, None)
                .keep_account
                .is_some());
        }

        #[test]
        fn windows_own_accounts_are_not_people() {
            for sid in [
                "S-1-5-18",
                "S-1-5-80-1-2",
                "S-1-5-82-1-2",
                "S-1-5-21-1-2-3-1001.bak",
                r"S-1-5-21-1\..\x",
            ] {
                assert!(!is_person(sid), "{sid}");
            }
            assert!(is_person("S-1-12-1-1-2-3-4") && is_person("S-1-5-21-1-2-3-1001"));
        }

        #[test]
        fn windows_says_whether_this_is_an_administrator() {
            assert!(rights().is_some());
        }

        #[test]
        fn dates_are_read() {
            assert_eq!(
                filetime(0x01DA_3C4B, 0x9A10_8000).map(|t| t / 86_400_000 / 365),
                Some(54)
            );
            assert_eq!(filetime(0, 0), None);
        }

        #[test]
        fn this_pc_can_be_read_and_you_are_locked() {
            let all = users().unwrap();
            let mine = me().unwrap();
            // A build server may run as an account with no profile of its own.
            if let Some(u) = all.iter().find(|u| u.sid == mine) {
                assert!(u.locked.is_some() && listed(&mine));
            }
            assert!(!listed(r"S-1-5-21-1-2-3-4"));
        }
    }
}
