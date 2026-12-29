//! Connexion au compte (OAuth avec PKCE, donc sans secret) et garde du jeton, chiffré par Windows.
use crate::net::{enc, requete};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{LocalFree, HLOCAL, HWND};
use windows::Win32::Security::Cryptography::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const RETOUR: &str = "http://127.0.0.1:8989/login";
const DROITS: &str = "playlist-read-private playlist-read-collaborative user-library-read \
user-read-playback-state user-modify-playback-state user-read-recently-played user-top-read user-follow-read \
playlist-modify-private playlist-modify-public user-library-modify";

struct Jeton { acces: String, renouv: String, droits: String, expire: Instant }
static JETON: Mutex<Option<Jeton>> = Mutex::new(None);

/// Identifiant de l'appli Spotify de chacun (developer.spotify.com). Ce n'est pas un secret, mais il est personnel.
pub fn client() -> Option<String> { std::fs::read_to_string(dossier().join("client.txt")).ok().map(|c| c.trim().to_string()).filter(|c| valide(c)) }
fn valide(c: &str) -> bool { c.len() == 32 && c.bytes().all(|b| b.is_ascii_hexdigit()) }
/// Garde l'identifiant copié par l'utilisateur, s'il en a bien la forme.
pub fn poser_client(c: &str) -> bool { valide(c.trim()) && std::fs::write(dossier().join("client.txt"), c.trim()).is_ok() }

pub fn dossier() -> PathBuf {
    let d = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(if cfg!(feature = "film") { "Temp/fate-on-film" } else { "lecteur-spotify" });
    let _ = std::fs::create_dir_all(&d);
    d
}
fn fichier() -> PathBuf { dossier().join("jeton.bin") }

fn dpapi(donnees: &[u8], chiffrer: bool) -> Option<Vec<u8>> {
    unsafe {
        let e = CRYPT_INTEGER_BLOB { cbData: donnees.len() as u32, pbData: donnees.as_ptr() as *mut u8 };
        let mut s = CRYPT_INTEGER_BLOB::default();
        if chiffrer { CryptProtectData(&e, PCWSTR::null(), None, None, None, 0, &mut s).ok()?; }
        else { CryptUnprotectData(&e, None, None, None, None, 0, &mut s).ok()?; }
        let v = std::slice::from_raw_parts(s.pbData, s.cbData as usize).to_vec();
        LocalFree(HLOCAL(s.pbData as *mut _));
        Some(v)
    }
}

pub fn connecte() -> bool { JETON.lock().unwrap().is_some() || fichier().exists() }

pub fn oublier() {
    *JETON.lock().unwrap() = None;
    let _ = std::fs::remove_file(fichier());
}

fn echanger(corps: String, ancien: &str) -> Result<Jeton, String> {
    let r = requete("POST", "https://accounts.spotify.com/api/token",
        "Content-Type: application/x-www-form-urlencoded\r\n", corps.as_bytes())?;
    let v: Value = serde_json::from_slice(&r.corps).unwrap_or_default();
    let Some(acces) = v["access_token"].as_str() else {
        let e = v["error"].as_str().unwrap_or("unknown");
        return Err(format!("Sign-in refused ({e})"));
    };
    let renouv = v["refresh_token"].as_str().unwrap_or(ancien).to_string();
    if let Some(c) = dpapi(renouv.as_bytes(), true) { let _ = std::fs::write(fichier(), c); }
    Ok(Jeton { acces: acces.into(), renouv, droits: v["scope"].as_str().unwrap_or("").into(),
        expire: Instant::now() + Duration::from_secs(v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(60)) })
}

/// Jeton d'accès valide, renouvelé si besoin.
pub fn acces(forcer: bool) -> Result<String, String> {
    let mut g = JETON.lock().unwrap();
    if let Some(j) = g.as_ref() {
        if !forcer && Instant::now() < j.expire { return Ok(j.acces.clone()); }
    }
    let renouv = match g.as_ref() {
        Some(j) => j.renouv.clone(),
        None => std::fs::read(fichier()).ok().and_then(|b| dpapi(&b, false))
            .and_then(|b| String::from_utf8(b).ok()).ok_or("Not signed in")?,
    };
    let j = echanger(format!("grant_type=refresh_token&refresh_token={}&client_id={}", enc(&renouv), client().ok_or("No Spotify Client ID")?), &renouv)?;
    let a = j.acces.clone();
    *g = Some(j);
    Ok(a)
}

/// Les connexions d'avant l'ajout aux playlists n'ont pas ce droit.
pub fn peut_modifier() -> Result<bool, String> {
    acces(false)?;
    Ok(JETON.lock().unwrap().as_ref().is_some_and(|j| ["playlist-modify-private", "playlist-modify-public", "user-library-modify"].iter().all(|d| j.droits.contains(d))))
}

fn b64url(d: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut s = String::new();
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() { s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char); }
    }
    s
}
fn hasard() -> String {
    let mut b = [0u8; 48];
    unsafe { let _ = BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG); }
    b64url(&b)
}

/// Ouvre le navigateur et attend le retour (5 minutes au plus).
pub fn connexion() -> Result<(), String> {
    let client = client().ok_or("No Spotify Client ID")?;
    let ecoute = TcpListener::bind("127.0.0.1:8989").map_err(|_| "Port 8989 is busy")?;
    ecoute.set_nonblocking(true).map_err(|e| e.to_string())?;
    let (verif, etat) = (hasard(), hasard());
    let url = format!("https://accounts.spotify.com/authorize?response_type=code&client_id={}&scope={}&redirect_uri={}&state={etat}&code_challenge_method=S256&code_challenge={}",
        client, enc(DROITS), enc(RETOUR), b64url(&Sha256::digest(verif.as_bytes())));
    unsafe { ShellExecuteW(HWND::default(), w!("open"), &HSTRING::from(url), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL); }
    let fin = Instant::now() + Duration::from_secs(300);
    while Instant::now() < fin {
        let Ok((mut f, _)) = ecoute.accept() else { std::thread::sleep(Duration::from_millis(200)); continue };
        let _ = f.set_nonblocking(false);
        let _ = f.set_read_timeout(Some(Duration::from_secs(3)));
        let mut b = [0u8; 4096];
        let n = f.read(&mut b).unwrap_or(0);
        let t = String::from_utf8_lossy(&b[..n]).to_string();
        let chemin = t.split(' ').nth(1).unwrap_or("");
        let Some(q) = chemin.strip_prefix("/login?") else {
            let _ = f.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        };
        let p = |nom: &str| q.split('&').find_map(|x| x.strip_prefix(&format!("{nom}="))).unwrap_or("").to_string();
        if p("state") != etat { continue; }
        let bon = !p("code").is_empty();
        let m = if bon { "Signed in. You can close this tab." } else { "Sign-in cancelled. You can close this tab." };
        let _ = f.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{m}", m.len()).as_bytes());
        if !bon { return Err("Sign-in cancelled".into()); }
        let j = echanger(format!("grant_type=authorization_code&code={}&redirect_uri={}&client_id={client}&code_verifier={verif}",
            p("code"), enc(RETOUR)), "")?;
        *JETON.lock().unwrap() = Some(j);
        return Ok(());
    }
    Err("Sign-in timed out".into())
}
