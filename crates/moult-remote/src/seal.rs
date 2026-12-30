//! Encrypts a secret so only this Windows account on this PC can read it.

use std::ptr;

use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB},
};

/// Mixed in, so a secret sealed by another app isn't mistaken for one of ours.
const PURPOSE: &[u8] = b"moult ssh key";

fn blob(b: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: b.len() as u32,
        pbData: b.as_ptr().cast_mut(),
    }
}

fn run(data: &[u8], seal: bool) -> Option<Vec<u8>> {
    let (input, purpose) = (blob(data), blob(PURPOSE));
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: ptr::null_mut(),
    };
    // SAFETY: the inputs outlive the call and are only read. On success Windows
    // fills `out` with `cbData` bytes, which are copied, wiped and freed once.
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                ptr::null(),
                &purpose,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                &purpose,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = bytes.to_vec();
        bytes.fill(0);
        LocalFree(out.pbData.cast());
        Some(copy)
    }
}

pub fn seal(secret: &str) -> Option<String> {
    Some(
        run(secret.as_bytes(), true)?
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    )
}

pub fn open(sealed: &str) -> Option<String> {
    let bytes = sealed.as_bytes().chunks(2).map(|p| {
        let pair = std::str::from_utf8(p).ok()?;
        u8::from_str_radix(pair, 16).ok()
    });
    String::from_utf8(run(&bytes.collect::<Option<Vec<_>>>()?, false)?).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn seals_and_opens() {
        let s = super::seal("secret text").unwrap();
        assert!(!s.contains("secret") && !s.contains("736563726574"));
        assert_eq!(super::open(&s).as_deref(), Some("secret text"));
        assert_eq!(super::open(&s[2..]), None);
        assert_eq!(super::open("zz"), None);
    }
}
