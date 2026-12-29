//! Requêtes HTTPS par WinHTTP : le TLS est celui de Windows, rien à embarquer.
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

pub struct Reponse {
    pub code: u32,
    pub corps: Vec<u8>,
    pub attendre: u64, // Retry-After, en secondes
}

struct Poignee(*mut c_void);
impl Drop for Poignee {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { let _ = WinHttpCloseHandle(self.0); }
        }
    }
}

fn session() -> *mut c_void {
    static S: OnceLock<usize> = OnceLock::new();
    *S.get_or_init(|| unsafe {
        let s = WinHttpOpen(w!("lecteur/0.1"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        let _ = WinHttpSetTimeouts(s, 8000, 8000, 15000, 15000);
        s as usize
    }) as *mut c_void
}

pub fn requete(methode: &str, url: &str, entetes: &str, corps: &[u8]) -> Result<Reponse, String> {
    let reste = url.strip_prefix("https://").ok_or("adresse non https")?;
    let (hote, chemin) = match reste.find('/') {
        Some(i) => (&reste[..i], &reste[i..]),
        None => (reste, "/"),
    };
    let err = |e: windows::core::Error| format!("Network error ({:#x})", e.code().0);
    unsafe {
        let c = Poignee(WinHttpConnect(session(), &HSTRING::from(hote), 443, 0));
        if c.0.is_null() { return Err("Network error".into()); }
        let r = Poignee(WinHttpOpenRequest(c.0, &HSTRING::from(methode), &HSTRING::from(chemin), PCWSTR::null(),
            PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if r.0.is_null() { return Err("Network error".into()); }
        let h: Vec<u16> = entetes.encode_utf16().collect();
        WinHttpSendRequest(r.0, if h.is_empty() { None } else { Some(&h) },
            if corps.is_empty() { None } else { Some(corps.as_ptr() as *const c_void) },
            corps.len() as u32, corps.len() as u32, 0).map_err(err)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(err)?;
        let nombre = |quoi: u32| {
            let (mut v, mut n) = (0u32, 4u32);
            WinHttpQueryHeaders(r.0, quoi | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(),
                Some(&mut v as *mut u32 as *mut c_void), &mut n, std::ptr::null_mut()).ok().map(|_| v)
        };
        let code = nombre(WINHTTP_QUERY_STATUS_CODE).unwrap_or(0);
        let attendre = nombre(WINHTTP_QUERY_RETRY_AFTER).unwrap_or(0) as u64;
        let mut sortie = Vec::new();
        let mut bloc = [0u8; 16384];
        loop {
            let mut lu = 0u32;
            WinHttpReadData(r.0, bloc.as_mut_ptr() as *mut c_void, bloc.len() as u32, &mut lu).map_err(err)?;
            if lu == 0 { break; }
            sortie.extend_from_slice(&bloc[..lu as usize]);
        }
        Ok(Reponse { code, corps: sortie, attendre })
    }
}

/// Encodage pour une adresse.
pub fn enc(s: &str) -> String {
    s.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        _ => format!("%{b:02X}"),
    }).collect()
}
