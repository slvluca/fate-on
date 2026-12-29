//! Niveau sonore de Soloist, lu sur le vumètre de Windows (aucun son n'est capté).
//! Le niveau à chaque instant du morceau forme son dessin, gardé en 180 octets par titre.
use crate::auth::dossier;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{Interface, PWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;

pub const N: usize = 180;
const ID: usize = 22;

pub struct Onde {
    id: String,
    pub v: [u8; N], // 0 = pas encore entendu
    connus: usize,  // cases déjà sur le disque
    pos: f64,
    quand: Instant,
    duree: f64,
}
static ONDE: Mutex<Option<Onde>> = Mutex::new(None);
static NIVEAU: AtomicU32 = AtomicU32::new(0);
static CHOC: AtomicU32 = AtomicU32::new(0);
static JOUE: AtomicBool = AtomicBool::new(false);
pub static VISIBLE: AtomicBool = AtomicBool::new(true);

/// Niveau actuel, de 0 à 1, déjà ramené au volume du moment.
pub fn niveau() -> f32 { f32::from_bits(NIVEAU.load(Relaxed)) }
/// Force des attaques entendues depuis le dernier appel.
pub fn choc() -> f32 { f32::from_bits(CHOC.swap(0, Relaxed)) }
/// Pour la vidéo : un son imaginaire.
#[cfg(feature = "film")]
pub fn simuler(niveau: f32, choc: f32) { NIVEAU.store(niveau.to_bits(), Relaxed); if choc > 0. { CHOC.store(choc.to_bits(), Relaxed); } }

fn fichier() -> std::path::PathBuf { dossier().join("ondes.bin") }

fn garder(o: &Onde) {
    let n = o.v.iter().filter(|&&x| x > 0).count();
    if n < o.connus + 10 || o.id.len() != ID { return; }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(fichier()) {
        let mut b = o.id.as_bytes().to_vec();
        b.extend(o.v);
        let _ = f.write_all(&b);
    }
}
/// Le dernier enregistrement d'un titre est le plus complet.
fn retrouver(id: &str) -> Option<[u8; N]> {
    let mut f = std::io::BufReader::new(std::fs::File::open(fichier()).ok()?);
    let (mut b, mut r) = ([0u8; ID + N], None);
    while f.read_exact(&mut b).is_ok() {
        if &b[..ID] == id.as_bytes() { let mut v = [0u8; N]; v.copy_from_slice(&b[ID..]); r = Some(v); }
    }
    r
}

pub fn suivre(uri: &str, pos: f64, duree: u64, joue: bool) {
    let id = uri.rsplit(':').next().unwrap_or("").to_string();
    let mut g = ONDE.lock().unwrap();
    if g.as_ref().map(|o| o.id != id).unwrap_or(true) {
        if let Some(o) = g.as_ref() { garder(o); }
        let v = retrouver(&id).unwrap_or([0; N]);
        *g = Some(Onde { id, v, connus: v.iter().filter(|&&x| x > 0).count(), pos, quand: Instant::now(), duree: duree as f64 });
    }
    if let Some(o) = g.as_mut() { o.pos = pos; o.quand = Instant::now(); o.duree = duree as f64; }
    JOUE.store(joue, Relaxed);
    if !joue { NIVEAU.store(0, Relaxed); }
}
pub fn fermer() { if let Some(o) = ONDE.lock().unwrap().as_ref() { garder(o); } }
pub fn dessin() -> [u8; N] { ONDE.lock().unwrap().as_ref().map(|o| o.v).unwrap_or([0; N]) }

fn vumetre() -> windows::core::Result<Option<IAudioMeterInformation>> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let m: IAudioSessionManager2 = e.GetDefaultAudioEndpoint(eRender, eMultimedia)?.Activate(CLSCTX_ALL, None)?;
        let l = m.GetSessionEnumerator()?;
        for i in 0..l.GetCount()? {
            let c: IAudioSessionControl2 = l.GetSession(i)?.cast()?;
            let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, c.GetProcessId().unwrap_or(0)) else { continue };
            let (mut b, mut n) = ([0u16; 400], 400u32);
            let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
            let _ = CloseHandle(p);
            if ok && String::from_utf16_lossy(&b[..n as usize]).to_lowercase().ends_with("soloist.exe") { return Ok(Some(c.cast()?)); }
        }
        Ok(None)
    }
}

pub fn demarrer() {
    std::thread::Builder::new().stack_size(256 * 1024).spawn(|| {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let (mut m, mut essai, mut crete, mut lisse, mut suivi, mut pic) = (None, Instant::now() - Duration::from_secs(9), 0.05f32, 0f32, 0f32, 0.04f32);
        loop {
            if !JOUE.load(Relaxed) { lisse = 0.; std::thread::sleep(Duration::from_millis(250)); continue; }
            std::thread::sleep(Duration::from_millis(if VISIBLE.load(Relaxed) { 10 } else { 120 }));
            if essai.elapsed().as_secs() > 5 { essai = Instant::now(); m = vumetre().ok().flatten(); }
            let Some(p) = m.as_ref().and_then(|m: &IAudioMeterInformation| unsafe { m.GetPeakValue().ok() }) else { continue };
            // La crête récente sert d'échelle : le dessin ne dépend pas du volume choisi.
            crete = (crete * 0.9998).max(p).max(0.004);
            let v = (p / crete).clamp(0., 1.);
            lisse += (v - lisse) * if v > lisse { 0.45 } else { 0.09 };
            NIVEAU.store(lisse.to_bits(), Relaxed);
            // Attaque : le son dépasse d'un coup ce qu'il était juste avant.
            let saut = v - suivi - 0.02;
            // Chaque attaque est mesurée aux plus fortes du passage : la corde bouge autant sur un piano que sur un morceau très compressé.
            pic = (pic * 0.9995).max(saut).max(0.04);
            if saut > pic * 0.25 { CHOC.store((f32::from_bits(CHOC.load(Relaxed)) + saut / pic).min(1.).to_bits(), Relaxed); }
            suivi += (v - suivi) * if v > suivi { 0.75 } else { 0.10 };
            if let Some(o) = ONDE.lock().unwrap().as_mut() {
                let i = ((o.pos + o.quand.elapsed().as_millis() as f64) / o.duree.max(1.) * N as f64) as usize;
                if i < N && p > 0. { let n = 1 + (v * 254.) as u8; if n > o.v[i] { o.v[i] = n; } }
            }
        }
    }).unwrap();
}
