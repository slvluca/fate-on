//! L'interface : état, dessin et gestes. Les cotes sont en unités logiques, multipliées par le zoom.
use crate::api::{Carte, Dem, Genre, Piste, PAGE};
use crate::corde::{self, Corde};
use crate::dessin::*;
use crate::{api, auth, envoyer, image, onde, soloist, Evt, M_MENU, M_MINI};
use crate::dossiers::Rangement;
use crate::grains::{Grains, FIN, FORME};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use crate::temps::Instant;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::*;

mod ouverture;
mod rangement;
mod tri;
#[cfg(feature = "film")]
pub mod film;
use rangement::{Flot, Tenu};

const M: f32 = 22.; // marge entre les panneaux
const T: f32 = 88.; // bandeau du haut
const HB: f32 = 108.; // barre de lecture
/// Le disque et ce qui s'en détache.
const DISQUE: R = R { x: 0., y: 0., l: M + 122., h: T };
const ETROIT: f32 = 88.; // colonne réduite aux pochettes

#[derive(Clone)]
enum Vue { Accueil, Recherche, Dossier(String), Page(Carte), Grille(u8), File, Lecture }

#[derive(Clone, Copy, PartialEq)]
enum Champ { Aucun, Recherche, Filtre, Nom }

#[derive(Clone, Copy, PartialEq)]
enum Prise { Rien, Avance, Volume, Colonne, Ascenseur(usize) }

#[derive(Clone)]
enum Act {
    Accueil, Recherche, Champ(Champ), Effacer(Champ), Hist(i32), Filtre(u8), Tri, TriPage(u8), Grille(u8), File, Menu, Recharger, Connexion,
    Carte(Carte), JouerCarte(Carte), Piste(usize), PisteFile(usize), Ajouter(Piste), Choisir(Option<Carte>), FermerChoix,
    NouveauDossier, Sortir(String), SupprimerDossier, JouerDossier,
    Lecture, Suivant, Precedent, Aleatoire, Repeter, Muet, VueLecture, Style, Mini, Fenetre(u32), Prise(Prise),
}

enum Etat { Attente(R), Echec, Pret(ID2D1Bitmap, u64, Instant) }

#[derive(Default)]
struct Lecteur {
    connecte: Option<bool>,
    actif: bool,
    joue: bool,
    piste: Option<Piste>,
    contexte: String,
    pos: f64,
    quand: Option<Instant>,
    vitesse: f64,
    volume: u32,
    avant_muet: u32,
    aleatoire: bool,
    repete: String,
}

/// Une page déjà ouverte, rendue sans nouveau chargement pendant dix minutes.
struct Memo { uri: String, quand: Instant, pistes: Vec<Piste>, cartes: Vec<Carte>, total: usize }

/// Le panneau « Add to playlist », ouvert au-dessus de tout.
struct Choix { piste: Piste, zone: R, quand: Instant }

struct Anim { v: f32, cible: f32, zone: R }

pub struct App {
    h: HWND,
    d: Dessin,
    dc: HDC,
    dib: HBITMAP,
    bits: *mut u8,
    px: (i32, i32),
    pos: (i32, i32),
    ecran: RECT,
    dpi: f32,
    pub z: f32,
    pub visible: bool,
    pub dessus: bool,
    pub couleurs: bool,
    sale: bool,
    hits: Vec<(R, Act)>,
    souris: (f32, f32),
    presse: bool,
    glisse: Option<(Prise, f32, R)>,
    lat: f32,
    normale: Option<(i32, i32, i32, i32)>,
    // fond
    decor: Option<ID2D1Bitmap>,
    verre: Option<ID2D1Bitmap>,
    fond: Vec<u8>, fond_de: Vec<u8>, fond_a: Vec<u8>, fondu: Option<Instant>,
    fond_url: String,
    accent: C, accent_de: C, accent_a: C,
    // mouvement
    anims: HashMap<(u8, usize), Anim>,
    vies: Vec<(R, Instant)>,
    reveil: bool,
    dernier: Instant,
    entree: Instant, entree_l: Instant, entree_g: Instant, // page, liste de la page, colonne de gauche
    change: Instant,
    sens: f32,
    avant: Option<Piste>,
    phase: f32,
    corde: Corde,
    battement: Instant,
    egaliseurs: Vec<R>,
    onde_zone: R,
    corde_zone: R,
    halo_zone: R,
    style: u8,
    images: HashMap<(String, u32), Etat>,
    horloge: u64,
    tx_img: Sender<(String, u32)>,
    tx_api: Sender<Dem>,
    tx_jeu: Sender<Dem>,
    tx_sol: Sender<Value>,
    l: Lecteur,
    file: Vec<Piste>,
    signe: bool,
    attente_nav: bool,
    chargement: bool,
    playlists: Vec<Carte>, suivis: Vec<Carte>, albums: Vec<Carte>, tops: Vec<Carte>, recents: Vec<Carte>,
    bib: Vec<Carte>, // la colonne de gauche, déjà triée et filtrée
    vue: Vue,
    ouverte: Option<(String, Instant)>, // page chargée dans `pistes` et `cartes` (« ? » : une recherche)
    memo: Vec<Memo>,
    remplacer: bool, // les anciens résultats restent affichés jusqu'aux nouveaux
    cherche: String,
    dessous: Option<ID2D1Bitmap>,
    caret: bool, tout_pris: bool,
    hist: Vec<Vue>,
    ici: usize,
    pistes: Vec<Piste>, cartes: Vec<Carte>, total: usize, fini: bool,
    champ: Champ,
    q: String, filtre: String,
    genre: u8,
    rang: Rangement, tenu: Option<Tenu>, flots: Vec<Flot>, dernier_flot: Instant, pose: Instant, regard: (f32, f32), souffle: f32, vise_flot: Option<usize>, temps: f32,
    joue_trie: Option<(String, Vec<String>)>, // page lancée dans son ordre trié, et les titres envoyés
    logo: Option<(u32, ID2D1Bitmap)>, grains: Grains, revenu: Instant, // disque du bandeau, formé depuis `revenu`
    nom: String, suppr: Option<Instant>, ouvre: f32, // nom en cours de frappe, suppression demandée, ouverture de l'éventail
    def: [f32; 3], cible: [f32; 3], max: [f32; 3], // colonne, page, choix de playlist
    choix: Option<Choix>, dans_choix: bool, miennes: Vec<String>,
    avis: String, avis_vu: bool,
    mesures: bool,
    rapide: bool, // seule une petite zone animée est redessinée
    tour: u8,
}

fn config() -> std::path::PathBuf { auth::dossier().join("fenetre.json") }
fn lire_config() -> Value { std::fs::read(config()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }

pub fn place() -> (i32, i32, i32, i32) {
    let z = unsafe { GetDpiForSystem() } as f32 / 96.;
    let (el, eh) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let v = lire_config();
    let n = |i: usize| v["place"][i].as_i64().unwrap_or(-9999) as i32;
    if n(0) > -300 && n(1) >= 0 && n(0) < el - 100 && n(1) < eh - 80 && n(2) > 200 && n(3) > 80 { return (n(0), n(1), n(2), n(3)); }
    let (l, h) = (((1400. * z) as i32).min(el - 60), ((920. * z) as i32).min(eh - 90));
    ((el - l) / 2, (eh - 48 - h) / 2, l, h)
}

/// Minuscules sans accents, pour comparer.
fn plier(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).map(|c| match c {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a', 'é' | 'è' | 'ê' | 'ë' => 'e', 'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o', 'ú' | 'ù' | 'û' | 'ü' => 'u', 'ç' => 'c', 'ñ' => 'n', '’' => '\'', c => c,
    }).collect()
}
fn duree(ms: u64) -> String { format!("{}:{:02}", ms / 60000, ms / 1000 % 60) }
fn doux(t: f32) -> f32 { 1. - (1. - t.clamp(0., 1.)).powi(3) }
fn mel(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }
fn melc(a: C, b: C, t: f32) -> C { (mel(a.0, b.0, t), mel(a.1, b.1, t), mel(a.2, b.2, t), mel(a.3, b.3, t)) }
fn alpha(c: C, a: f32) -> C { (c.0, c.1, c.2, c.3 * a) }
fn grossir(b: R, k: f32) -> R { r(b.x - b.l * (k - 1.) / 2., b.y - b.h * (k - 1.) / 2., b.l * k, b.h * k) }

/// Couleur la plus vive d'un fond, éclaircie pour ressortir dessus. Une pochette grise donne du blanc.
fn couleur_vive(d: &[u8]) -> C {
    let (mut s, mut p) = ([0f32; 3], 0f32);
    for c in d.chunks(4) {
        let (b, g, r) = (c[0] as f32, c[1] as f32, c[2] as f32);
        let k = ((r.max(g).max(b) - r.min(g).min(b)) / 255.).powi(3) + 1e-6;
        s[0] += r * k; s[1] += g * k; s[2] += b * k; p += k;
    }
    let [r, g, b] = s.map(|v| v / p / 255.);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    if mx < 0.02 || (mx - mn) / mx < 0.14 { return (0.95, 0.95, 0.95, 1.); }
    let f = |v: f32| mel((v / mx).powf(0.85), 1., 0.22);
    (f(r), f(g), f(b), 1.)
}

fn piste_sol(v: &Value) -> Option<Piste> {
    let d = &v["decorations"];
    let nom = d["identity"]["name"].as_str()?;
    let cv = d["visual_identity"]["cover"].as_array();
    let img = cv.and_then(|c| c.iter().find(|i| i["size"] == "small").or(c.first())).and_then(|i| i["url"].as_str()).unwrap_or("");
    let grd = cv.and_then(|c| c.iter().find(|i| i["size"] == "large").or(c.last())).and_then(|i| i["url"].as_str()).unwrap_or("");
    Some(Piste {
        uri: v["uri"].as_str()?.into(), nom: nom.into(),
        artistes: d["creators"].as_array().map(|a| a.iter().filter_map(|c| c["entity"]["decorations"]["identity"]["name"].as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
        qui: d["creators"].as_array().map(|a| a.iter().filter_map(|c| Some((c["entity"]["uri"].as_str()?.to_string(), c["entity"]["decorations"]["identity"]["name"].as_str()?.to_string()))).collect()).unwrap_or_default(),
        album: d["parent"]["entity"]["decorations"]["identity"]["name"].as_str().unwrap_or("").into(),
        lien_album: d["parent"]["entity"]["uri"].as_str().unwrap_or("").into(),
        duree: d["playback"]["duration_ms"].as_u64().unwrap_or(0), petite: img.into(), grande: grd.into(), ..Default::default()
    })
}

impl App {
    pub fn nouveau(h: HWND, x: i32, y: i32, l: i32, ha: i32) -> Result<Self> {
        let cf = lire_config();
        let dpi = unsafe { GetDpiForSystem() } as f32 / 96.;
        let zoom = cf["zoom"].as_f64().unwrap_or(0.92).clamp(0.6, 1.6) as f32;
        let nu = Instant::now();
        let mut a = App {
            h, d: Dessin::nouveau()?, dc: unsafe { CreateCompatibleDC(None) }, dib: HBITMAP::default(), bits: std::ptr::null_mut(),
            px: (0, 0), pos: (x, y), ecran: RECT::default(), dpi, z: dpi * zoom, visible: false, dessus: false, couleurs: cf["couleurs"].as_bool().unwrap_or(true), sale: true,
            hits: vec![], souris: (-1., -1.), presse: false, glisse: None, lat: cf["colonne"].as_f64().unwrap_or(370.) as f32, normale: None,
            decor: None, verre: None, fond: vec![], fond_de: vec![], fond_a: vec![], fondu: None, fond_url: String::new(),
            accent: BLANC, accent_de: BLANC, accent_a: BLANC,
            anims: HashMap::new(), vies: vec![], reveil: false, dernier: nu, entree: nu, entree_l: nu, entree_g: nu, change: nu - Duration::from_secs(5), sens: 1., avant: None, phase: 0., corde: Corde::nouvelle(), battement: nu,
            egaliseurs: vec![], onde_zone: R::default(), corde_zone: R::default(), halo_zone: R::default(), style: cf["style"].as_u64().unwrap_or(0) as u8 % 3,
            images: HashMap::new(), horloge: 0,
            tx_img: image::demarrer(), tx_api: api::demarrer(), tx_jeu: api::demarrer(), tx_sol: soloist::commandes(),
            l: Lecteur { volume: 40, repete: "off".into(), ..Default::default() }, file: vec![], signe: auth::connecte(), attente_nav: false, chargement: false,
            playlists: vec![], suivis: vec![], albums: vec![], tops: vec![], recents: vec![], bib: vec![],
            ouverte: None, memo: vec![], remplacer: false, cherche: String::new(), dessous: None, caret: true, tout_pris: false,
            vue: Vue::Accueil, hist: vec![Vue::Accueil], ici: 0, pistes: vec![], cartes: vec![], total: 0, fini: true,
            champ: Champ::Aucun, q: String::new(), filtre: String::new(), genre: 0,
            rang: Rangement::lire(), tenu: None, flots: vec![], dernier_flot: nu, pose: nu, regard: (0., 0.), souffle: 0., vise_flot: None, temps: 0., 
            joue_trie: None, logo: None, grains: Grains::nouveau(26), revenu: nu, nom: String::new(), suppr: None, ouvre: 0.,
            def: [0.; 3], cible: [0.; 3], max: [0.; 3], choix: None, dans_choix: false, miennes: vec![], avis: String::new(), avis_vu: false,
            mesures: std::env::var_os("LECTEUR_CAPTURE").is_some(), rapide: false, tour: 0,
        };
        a.moniteur();
        a.taille(l, ha);
        Ok(a)
    }

    pub fn demarrer(&mut self) {
        crate::verre(self.h, !self.couleurs);
        soloist::ecouter();
        onde::demarrer();
        if self.signe { self.recharger(); }
        if self.mesures { unsafe { SetTimer(self.h, 9, 7000, None); } }
    }
    pub fn recharger(&mut self) { self.memo.clear(); self.chargement = true; let _ = self.tx_api.send(Dem::Bibliotheque); }

    pub fn changer_fond(&mut self) {
        self.couleurs = !self.couleurs;
        crate::verre(self.h, !self.couleurs);
        self.poser_fond();
        self.decor = None;
        self.peindre(None);
        self.sauver();
    }
    /// Les couleurs de la pochette : tout le fond, ou seulement les accents quand la fenêtre est en verre.
    fn demander_ambiance(&mut self) {
        let Some(p) = &self.l.piste else { return };
        if p.petite.is_empty() || p.petite == self.fond_url { return; }
        self.fond_url = p.petite.clone();
        let _ = self.tx_img.send((p.petite.clone(), 0));
    }
    fn vers_fond(&mut self, d: Vec<u8>) {
        self.accent_a = couleur_vive(&d);
        self.accent_de = self.accent;
        if self.fond.is_empty() || !self.visible {
            self.accent = self.accent_a;
            self.fond = d;
            self.fondu = None;
            self.poser_fond();
        } else {
            self.fond_de = self.fond.clone();
            self.fond_a = d;
            self.fondu = Some(Instant::now());
            self.reveiller();
        }
    }
    fn poser_fond(&mut self) {
        if !self.couleurs { self.verre = None; return; }
        if self.fond.is_empty() { return; }
        self.verre = self.d.bitmap_brut(image::FL as u32, image::FH as u32, &self.fond);
        self.decor = None;
    }

    pub fn titre(&self) -> String {
        match &self.l.piste { Some(p) if self.l.joue => format!("{} - {}", p.nom, p.artistes), _ => "Fate On".into() }
    }
    pub fn sauver(&self) {
        onde::fermer();
        let agrandie = unsafe { IsZoomed(self.h).as_bool() || IsIconic(self.h).as_bool() };
        let place = if agrandie { lire_config()["place"].clone() } else { json!([self.pos.0, self.pos.1, self.px.0, self.px.1]) };
        let v = json!({"place": place, "zoom": self.z / self.dpi, "colonne": self.lat, "couleurs": self.couleurs, "style": self.style});
        let _ = std::fs::write(config(), v.to_string());
    }

    // ---------- fenêtre ----------
    fn moniteur(&mut self) {
        unsafe {
            let mut i = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(MonitorFromWindow(self.h, MONITOR_DEFAULTTONEAREST), &mut i).as_bool() { self.ecran = i.rcMonitor; }
        }
    }
    fn tampon(&mut self) {
        unsafe {
            let i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: self.px.0, biHeight: -self.px.1, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let mut b = std::ptr::null_mut();
            if let Ok(n) = CreateDIBSection(self.dc, &i, DIB_RGB_COLORS, &mut b, None, 0) {
                SelectObject(self.dc, n);
                if !self.dib.is_invalid() { let _ = DeleteObject(self.dib); }
                self.dib = n;
                self.bits = b as *mut u8;
            }
        }
    }
    pub fn taille(&mut self, l: i32, h: i32) {
        if l < 50 || h < 50 || (self.px == (l, h) && !self.bits.is_null()) { return; }
        self.px = (l, h);
        self.choix = None;
        self.decor = None;
        if !self.visible { return; }
        self.tampon();
        self.peindre(None);
    }
    pub fn deplace(&mut self, x: i32, y: i32) {
        if self.pos == (x, y) { return; }
        self.pos = (x, y);
        unsafe { SetTimer(self.h, 5, 200, None); }
    }
    /// Fenêtre cachée : on rend les images et le tampon de dessin.
    pub fn alleger(&mut self) {
        self.images.clear();
        self.anims.clear();
        self.vies.clear();
        self.decor = None;
        unsafe {
            let _ = KillTimer(self.h, 2);
            let _ = DeleteDC(self.dc);
            self.dc = CreateCompatibleDC(None);
            if !self.dib.is_invalid() { let _ = DeleteObject(self.dib); }
        }
        self.reveil = false;
        self.dib = HBITMAP::default();
        self.bits = std::ptr::null_mut();
    }
    pub fn revenir(&mut self) {
        self.revenu = Instant::now();
        self.animer(DISQUE, FIN as u64);
        self.animer_page();
        self.peindre(None);
    }
    pub fn copier(&self, dc: HDC, b: RECT) {
        if !self.bits.is_null() { unsafe { let _ = BitBlt(dc, b.left, b.top, b.right - b.left, b.bottom - b.top, self.dc, b.left, b.top, SRCCOPY); } }
    }
    fn active(&self) -> bool { self.visible && !unsafe { IsIconic(self.h) }.as_bool() }
    /// La barre et l'égaliseur ne bougent que si la fenêtre se voit ; au second plan, plus lentement.
    pub fn minuterie(&self) {
        onde::VISIBLE.store(self.active(), Ordering::Relaxed);
        unsafe {
            if self.active() && (self.l.joue || self.corde.bouge()) {
                SetTimer(self.h, 1, if GetForegroundWindow() == self.h { 15 } else { 33 }, None);
            } else { let _ = KillTimer(self.h, 1); }
            if self.flotte() { SetTimer(self.h, 7, 10, None); } else { let _ = KillTimer(self.h, 7); }
        }
    }
    pub fn mini(&self) -> bool { self.w() < 600. || self.ht() < 420. }
    pub fn basculer_mini(&mut self) -> (i32, i32, i32, i32) {
        if self.mini() {
            let (x, y, l, h) = self.normale.take().unwrap_or((self.pos.0, self.pos.1, (1400. * self.dpi) as i32, (920. * self.dpi) as i32));
            // La grande fenêtre revient là où est le mini-lecteur, sans sortir de l'écran.
            let _ = (x, y);
            (self.pos.0.min(self.ecran.right - l).max(self.ecran.left), self.pos.1.min(self.ecran.bottom - 48 - h).max(self.ecran.top), l, h)
        } else {
            self.normale = Some((self.pos.0, self.pos.1, self.px.0, self.px.1));
            let (l, h) = ((430. * self.z) as i32, (128. * self.z) as i32);
            (self.pos.0 + self.px.0 - l, self.pos.1 + self.px.1 - h, l, h)
        }
    }
    pub fn rafraichir(&mut self) { if self.sale { self.peindre(None); } }

    // ---------- mouvement ----------
    fn reveiller(&mut self) {
        if !self.reveil && self.visible { self.reveil = true; self.dernier = Instant::now(); unsafe { SetTimer(self.h, 2, 10, None); } }
    }
    /// Valeur animée : elle glisse toute seule vers `cible`, et seule `zone` est redessinée.
    fn a(&mut self, genre: u8, i: usize, cible: f32, zone: R) -> f32 {
        let e = self.anims.entry((genre, i)).or_insert(Anim { v: cible, cible, zone });
        e.cible = cible;
        e.zone = zone;
        let (v, bouge) = (e.v, (e.v - cible).abs() > 0.004);
        if bouge { self.reveiller(); }
        v
    }
    /// « Loading » n'apparaît que si l'attente dure : un chargement rapide ne clignote pas.
    fn patience(&self) -> f32 { if self.fini { 1. } else { ((self.entree.elapsed().as_millis() as f32 - 450.) / 250.).clamp(0., 1.) } }
    fn animer(&mut self, zone: R, ms: u64) { self.vies.retain(|v| v.0 != zone); self.vies.push((zone, Instant::now() + Duration::from_millis(ms))); self.reveiller(); }
    fn animer_liste(&mut self) { self.entree_l = Instant::now(); let d = self.droite(); self.animer(d, 780); }
    fn animer_page(&mut self) { self.entree = Instant::now(); self.entree_l = self.entree; let d = self.droite(); self.animer(d, 780); }
    /// Entrée en cascade : l'élément `i` monte de quelques pixels en apparaissant.
    fn entre(&mut self, i: usize) -> f32 { self.entre_de(self.entree, i) }
    fn entre_de(&mut self, debut: Instant, i: usize) -> f32 {
        let t = doux((debut.elapsed().as_millis() as f32 - i.min(14) as f32 * 30.) / 340.);
        self.d.op = t;
        (1. - t) * 22.
    }

    /// Fait vivre la corde : les attaques du son la pincent là où en est la lecture.
    fn vibrer(&mut self, dt: f32) {
        let f = self.avancee();
        let c = onde::choc();
        if c > 0. && self.l.joue { self.corde.frapper(f, c * 2.6); }
        let tenue = match self.glisse {
            Some((Prise::Avance, v, b)) => Some((v, (self.souris.1 - b.y - b.h / 2.).clamp(-11., 11.))),
            _ => None,
        };
        self.corde.avancer(dt, tenue);
    }
    fn avancee(&self) -> f32 {
        match &self.l.piste { Some(p) if p.duree > 0 => self.position() as f32 / p.duree as f32, _ => 0. }
    }

    fn mouvement(&mut self) {
        let dt = self.dernier.elapsed().as_secs_f32().min(0.05);
        self.dernier = Instant::now();
        self.suivre_geste(dt);
        let mut zones: Vec<R> = Vec::new();
        for i in 0..3 {
            let e = self.cible[i] - self.def[i];
            if e == 0. { continue; }
            if e.abs() < 0.5 { self.def[i] = self.cible[i]; } else { self.def[i] += e * (1. - (-dt / 0.075).exp()); }
            zones.push(match i { 0 => self.gauche(), 1 => self.droite(), _ => self.choix.as_ref().map(|c| c.zone).unwrap_or_default() });
        }
        for a in self.anims.values_mut() {
            let e = a.cible - a.v;
            if e == 0. { continue; }
            if e.abs() < 0.004 { a.v = a.cible; } else { a.v += e * (1. - (-dt / 0.065).exp()); }
            zones.push(a.zone);
        }
        let nu = Instant::now();
        zones.extend(self.vies.iter().map(|v| v.0));
        self.vies.retain(|v| v.1 > nu);
        let mut plein = false;
        if let Some(t) = self.fondu {
            let k = (t.elapsed().as_millis() as f32 / 900.).min(1.);
            let k2 = k * k * (3. - 2. * k);
            let q = (k2 * 256.) as i32;
            self.fond = self.fond_de.iter().zip(&self.fond_a).map(|(&a, &b)| (a as i32 + ((b as i32 - a as i32) * q >> 8)) as u8).collect();
            self.accent = melc(self.accent_de, self.accent_a, k2);
            if k >= 1. { self.fondu = None; self.fond = std::mem::take(&mut self.fond_a); self.fond_de = vec![]; }
            self.poser_fond();
            plein = true;
        }
        if zones.is_empty() && !plein {
            self.reveil = false;
            unsafe { let _ = KillTimer(self.h, 2); }
            return;
        }
        if plein { return self.peindre(None); }
        // Les zones contenues dans une autre sont inutiles ; au-delà de quatre, on réunit tout.
        let v: Vec<R> = zones.iter().enumerate().filter(|(i, b)| !zones.iter().enumerate().any(|(j, o)| j != *i && o.contient(b) && (o != *b || j < *i))).map(|(_, b)| *b).collect();
        if v.len() > 4 { let u = v.iter().skip(1).fold(v[0], |a, b| a.union(b)); self.peindre(Some(u)); }
        else { for b in v { self.peindre(Some(b)); } }
    }

    pub fn tic(&mut self, id: usize) {
        match id {
            1 => {
                let dt = self.battement.elapsed().as_secs_f32().min(0.06);
                self.battement = Instant::now();
                self.phase += dt;
                self.vibrer(dt);
                if !self.l.joue && !self.corde.bouge() { unsafe { let _ = KillTimer(self.h, 1); } }
                // Rien n'a changé de place : on garde les zones cliquables et on ne parcourt que le panneau touché.
                if self.decor.is_none() || self.sale { return self.peindre(None); }
                let (hits, eq) = (std::mem::take(&mut self.hits), std::mem::take(&mut self.egaliseurs));
                self.rapide = true;
                let sous = self.choix.as_ref().map(|c| c.zone).unwrap_or(r(-9., -9., 0., 0.));
                self.tour = self.tour.wrapping_add(1);
                if self.tour % 4 == 0 { for b in eq.iter().filter(|b| !b.touche(&sous)) { self.peindre(Some(*b)); } }
                if self.tour % 3 == 1 && !DISQUE.touche(&sous) && !self.mini() { self.peindre(Some(DISQUE)); }
                if self.tour % 2 == 0 && !self.halo_zone.touche(&sous) { let o = self.halo_zone; self.peindre(Some(o)); }
                if (self.style == 0 || self.glisse.is_some() || self.tour % 3 == 0) && !self.onde_zone.touche(&sous) { let o = self.onde_zone; self.peindre(Some(o)); }
                self.rapide = false;
                self.hits = hits;
                self.egaliseurs = eq;
            }
            2 => self.mouvement(),
            3 => { unsafe { let _ = KillTimer(self.h, 3); } self.lancer_recherche(); }
            4 => { unsafe { let _ = KillTimer(self.h, 4); } self.avis_vu = false; self.peindre(None); }
            5 => { unsafe { let _ = KillTimer(self.h, 5); } self.moniteur(); }
            7 => if self.flotte() { self.flotter(); } else { unsafe { let _ = KillTimer(self.h, 7); } },
            6 => {
                if self.champ == Champ::Aucun { unsafe { let _ = KillTimer(self.h, 6); } return; }
                self.caret = !self.caret;
                let b = match self.champ { Champ::Filtre => self.filtre_zone(), Champ::Nom => self.nom_zone().coupe(&self.course(1)), _ => self.recherche() };
                self.peindre(Some(b));
            }
            9 => { self.capture(); self.mesurer(); }
            _ => {}
        }
    }
    fn mesurer(&mut self) {
        if !self.mesures || !self.visible { return; }
        self.mesures = false;
        let (g, d, c, o) = (self.gauche(), self.droite(), self.barre_zone(), self.onde_zone);
        let mut s = String::new();
        for (n, b) in [("tout", None), ("gauche", Some(g)), ("droite", Some(d)), ("barre", Some(c)), ("onde", Some(o)), ("disque", Some(DISQUE)), ("halo", Some(self.halo_zone)), ("egaliseur", self.egaliseurs.first().copied())] {
            self.rapide = matches!(n, "onde" | "disque" | "halo" | "egaliseur");
            let t = Instant::now();
            for _ in 0..20 { self.peindre(b); }
            s += &format!("{n} : {:.2} ms\n", t.elapsed().as_secs_f64() * 50.);
        }
        self.rapide = false;
        let t = Instant::now();
        for _ in 0..10 { self.poser_fond(); self.peindre(None); }
        s += &format!("fondu : {:.2} ms\nniveau {:.2}\n", t.elapsed().as_secs_f64() * 100., onde::niveau());
        if let Some(f) = std::env::var_os("LECTEUR_CAPTURE") { let _ = std::fs::write(std::path::Path::new(&f).with_extension("txt"), s); }
    }
    /// Pour vérifier le rendu : écrit l'image de la fenêtre dans un fichier.
    pub fn capture(&self) {
        let Some(f) = std::env::var_os("LECTEUR_CAPTURE") else { return };
        if self.bits.is_null() { return; }
        let n = (self.px.0 * self.px.1 * 4) as usize;
        let mut o = b"BM".to_vec();
        for v in [54 + n as i32, 0, 54, 40, self.px.0, -self.px.1, 1 | 32 << 16, 0, n as i32, 0, 0, 0, 0] { o.extend(v.to_le_bytes()); }
        unsafe { o.extend_from_slice(std::slice::from_raw_parts(self.bits, n)); }
        let _ = std::fs::write(f, o);
    }


    // ---------- événements des fils ----------
    pub fn evenement(&mut self, e: Evt) {
        match e {
            Evt::Image(u, t, p) => {
                // Une pochette arrive : elle apparaît en fondu, sans redessiner toute la fenêtre d'un coup.
                let e = match p.and_then(|p| self.d.bitmap(&p)) { Some(b) => Etat::Pret(b, self.horloge, Instant::now()), None => Etat::Echec };
                if let Some(Etat::Attente(b)) = self.images.insert((u, t), e) { self.animer(grandir(b), 260); }
                return;
            }
            Evt::Ambiance(u, p) => { if u == self.fond_url { self.vers_fond(p.d); } return; }
            Evt::Soloist(v) => self.soloist(v),
            Evt::SoloistPerdu => { self.l.connecte = None; self.l.joue = false; self.suivre(); self.minuterie(); }
            Evt::Avis(s) => self.avis(s),
            Evt::Connecte => { self.signe = true; self.attente_nav = false; self.recharger(); }
            Evt::Deconnecte => {
                self.signe = false; self.attente_nav = false; self.chargement = false;
                self.playlists.clear(); self.tops.clear(); self.recents.clear(); self.suivis.clear(); self.albums.clear();
                self.memo.clear(); self.ouverte = None;
                self.vue = Vue::Accueil; self.hist = vec![Vue::Accueil]; self.ici = 0;
                self.trier();
            }
            Evt::Ajoute { uri, mut piste } => {
                // Le compte et la page se mettent à jour sans recharger.
                self.memo.retain(|m| m.uri != uri);
                if let Some(c) = self.playlists.iter_mut().find(|c| c.uri == uri) {
                    if let Some(n) = c.sous.strip_prefix("Playlist . ").and_then(|t| t.strip_suffix(" songs")).and_then(|n| n.parse::<u32>().ok()) { c.sous = format!("Playlist . {} songs", n + 1); }
                }
                self.trier();
                if matches!(&self.vue, Vue::Page(c) if c.uri == uri) && self.fini {
                    self.total += 1;
                    piste.ajoute = tri::maintenant();
                    // Un titre liké passe devant tous les autres.
                    if uri.ends_with(":collection") { self.pistes.iter_mut().for_each(|p| p.rang += 1); piste.rang = 0; } else { piste.rang = self.pistes.len() as u32; }
                    self.pistes.push(piste);
                    self.ranger_titres();
                }
            }
            Evt::Bibliotheque { playlists, suivis, albums, tops, recents, miennes } => {
                self.miennes = miennes;
                self.playlists = playlists; self.suivis = suivis; self.albums = albums; self.tops = tops; self.recents = recents;
                self.chargement = false;
                self.trier();
                self.memo.clear();
                self.entree_g = Instant::now();
                let g = self.gauche();
                self.animer(g, 780);
                if matches!(self.vue, Vue::Accueil | Vue::Grille(_)) { self.animer_page(); }
                if matches!(self.vue, Vue::Dossier(_)) { self.afficher(); }
            }
            Evt::Pistes { page, pistes, total, fini } => if page == PAGE.load(Ordering::Relaxed) {
                if let Vue::Dossier(id) = &self.vue { let n = self.dedans(id).len().max(1); self.poser_flots(&pistes, 16usize.div_ceil(n).max(3)); }
                // L'en-tête est déjà là : seule la liste entre.
                if self.remplacer { self.pistes.clear(); self.cartes.clear(); self.remplacer = false; } else if self.pistes.is_empty() && !matches!(self.vue, Vue::Dossier(_)) { self.animer_liste(); }
                let n = self.pistes.len() as u32;
                self.pistes.extend(pistes.into_iter().zip(n..).map(|(p, rang)| Piste { rang, ..p })); self.total = total; self.fini = fini;
                if fini && self.mode() != 0 { self.ranger_titres(); self.animer_liste(); }
            },
            Evt::Entete { page, carte } => if page == PAGE.load(Ordering::Relaxed) {
                if let Vue::Page(c) = &mut self.vue { *c = carte; self.hist[self.ici] = self.vue.clone(); }
            },
            Evt::Cartes { page, cartes } => if page == PAGE.load(Ordering::Relaxed) {
                if self.pistes.is_empty() { self.animer_liste(); }
                self.cartes = cartes; self.fini = true;
            },
        }
        self.sale = true;
    }
    fn trier(&mut self) {
        let f = plier(&self.filtre);
        let filtre = !f.trim().is_empty();
        let mut v = match self.genre { 0 => &self.playlists, 1 => &self.suivis, _ => &self.albums }.clone();
        if self.genre == 0 {
            // Ce qui est dans un dossier ne se voit que là ; la recherche, elle, trouve tout.
            if !filtre { v.retain(|c| !self.rang.range(&c.uri)); }
            v.extend(self.cartes_dossiers());
        }
        if filtre {
            v.retain(|c| {
                let t = plier(&if c.genre == Genre::Album { format!("{} {}", c.nom, c.sous.trim_start_matches("Album . ")) } else { c.nom.clone() });
                f.split_whitespace().all(|m| t.contains(m))
            });
        }
        let vieux = |u: &str| self.recents.iter().position(|q| q.uri == u).unwrap_or(999);
        match self.rang.tri {
            1 => v.sort_by_key(|c| (c.genre != Genre::Aimes, c.nom.to_lowercase())),
            2 if self.genre == 0 => v.sort_by_key(|c| (c.genre != Genre::Aimes, self.rang.ordre.iter().position(|u| *u == c.uri).map_or(0, |i| i + 1))),
            // Un dossier compte comme sa playlist écoutée le plus récemment ; vide, il reste en vue.
            _ => v.sort_by_key(|c| (c.genre != Genre::Aimes, match self.rang.trouver(&c.uri) { Some(d) => d.dedans.iter().map(|u| vieux(u)).min().unwrap_or(0), None => vieux(&c.uri) })),
        }
        self.bib = v;
    }
    fn avis(&mut self, s: String) {
        self.avis = s;
        self.avis_vu = true;
        unsafe { SetTimer(self.h, 4, 4500, None); }
    }
    fn suivre(&self) {
        if let Some(p) = &self.l.piste { onde::suivre(&p.uri, self.position() as f64, p.duree, self.l.joue && self.l.actif); }
    }
    fn soloist(&mut self, v: Value) {
        let l = &mut self.l;
        if let Some(t) = v["volume"].as_u64() { if self.glisse.map(|g| g.0) != Some(Prise::Volume) { l.volume = t as u32; } }
        if let Some(s) = v["status"].as_str() { l.joue = s == "playing" || s == "buffering"; }
        if let Some(a) = v["is_active"].as_bool() { l.actif = a; }
        if let Some(a) = v["logged_in"].as_bool() { l.connecte = Some(a); }
        if let Some(c) = v["context"]["uri"].as_str() { l.contexte = c.into(); }
        if let Some(o) = v["options"].as_object() {
            if let Some(b) = o.get("shuffle").and_then(|x| x.as_bool()) { l.aleatoire = b; }
            if let Some(b) = o.get("repeat").and_then(|x| x.as_str()) { l.repete = b.into(); }
        }
        if v["item"].is_object() {
            let n = piste_sol(&v["item"]);
            if n.as_ref().map(|p| &p.uri) != self.l.piste.as_ref().map(|p| &p.uri) {
                self.avant = self.l.piste.take();
                self.l.piste = n;
                self.l.pos = 0.;
                self.l.quand = Some(Instant::now());
                self.change = Instant::now();
                self.demander_ambiance();
                let b = self.barre_zone();
                self.animer(b, 520);
                if matches!(self.vue, Vue::Lecture) { let d = self.droite(); self.animer(d, 520); }
            } else if n.is_some() { self.l.piste = n; }
        }
        if let Some(p) = v["position"]["position_ms"].as_f64() {
            let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.);
            self.l.vitesse = v["position"]["speed"].as_f64().unwrap_or(1.);
            self.l.pos = p + (t - v["position"]["timestamp_ms"].as_f64().unwrap_or(t)).max(0.) * self.l.vitesse;
            self.l.quand = Some(Instant::now());
        }
        if v["type"] == "queue_changed" {
            self.file = v["upcoming"].as_array().map(|a| a.iter().filter_map(|e| piste_sol(&e["item"])).collect()).unwrap_or_default();
        }
        self.suivre();
        self.minuterie();
    }
    fn position(&self) -> u64 {
        let d = self.l.piste.as_ref().map(|p| p.duree).unwrap_or(0);
        if let Some((Prise::Avance, v, _)) = self.glisse { return (v * d as f32) as u64; }
        let plus = if self.l.joue { self.l.quand.map(|q| q.elapsed().as_millis() as f64 * self.l.vitesse).unwrap_or(0.) } else { 0. };
        ((self.l.pos + plus) as u64).min(d)
    }

    // ---------- gestes ----------
    fn log(&self, x: i32, y: i32) -> (f32, f32) { (x as f32 / self.z, y as f32 / self.z) }
    fn vise(&self) -> Option<&(R, Act)> { self.hits.iter().rev().find(|(b, _)| b.a(self.souris.0, self.souris.1)) }

    pub fn zone_souris(&self, x: i32, y: i32) -> u32 {
        let (lx, ly) = self.log(x, y);
        if !unsafe { IsZoomed(self.h) }.as_bool() {
            let (b, coin) = ((7. * self.dpi) as i32, (18. * self.dpi) as i32);
            let (l, h) = self.px;
            let (g, d, ht, bs) = (x < b, x >= l - b, y < b, y >= h - b);
            if g || d || ht || bs {
                let (pg, pd, ph, pb) = (x < coin, x >= l - coin, y < coin, y >= h - coin);
                return match (pg, pd, ph, pb) {
                    (true, _, true, _) => HTTOPLEFT, (_, true, true, _) => HTTOPRIGHT, (true, _, _, true) => HTBOTTOMLEFT, (_, true, _, true) => HTBOTTOMRIGHT,
                    _ if g => HTLEFT, _ if d => HTRIGHT, _ if ht => HTTOP, _ => HTBOTTOM,
                };
            }
        }
        match self.hits.iter().rev().find(|(b, _)| b.a(lx, ly)) {
            Some((_, Act::Fenetre(SC_MAXIMIZE))) => return HTMAXBUTTON, // Windows propose ses ancrages au survol
            Some(_) => return HTCLIENT,
            None => {}
        }
        if self.mini() || ly < T || self.barre_zone().a(lx, ly) { HTCAPTION } else { HTCLIENT }
    }
    /// 1 : largeur, 2 : texte, 3 : main.
    pub fn forme_curseur(&self) -> u8 {
        if let Some((Prise::Colonne, ..)) = self.glisse { return 1; }
        match self.vise() {
            Some((_, Act::Prise(Prise::Colonne))) => 1,
            Some((_, Act::Recherche)) if self.souris.1 < T => 2,
            Some((_, Act::Champ(_))) => 2,
            Some((_, Act::Prise(Prise::Ascenseur(_) | Prise::Rien) | Act::FermerChoix | Act::Fenetre(_))) | None => 0,
            Some(_) => 3,
        }
    }
    pub fn souris(&mut self, x: i32, y: i32) {
        let avant = self.vise().map(|v| v.0);
        let (px, py) = self.log(x, y);
        if (px, py) == self.souris { return; }
        // La souris qui traverse la corde la pince.
        let o = self.corde_zone;
        if self.style == 0 && self.glisse.is_none() && o.a(px, py) {
            let dy = py - self.souris.1;
            if dy.abs() < 40. && dy != 0. { self.corde.pincer((px - o.x) / o.l, (dy * 0.5).clamp(-4., 4.)); self.minuterie(); }
        }
        let dx = px - self.souris.0;
        self.souris = (px, py);
        if self.tenu.is_some() { self.porter(dx); if self.tient() { return; } }
        if let Some((q, _, b)) = self.glisse {
            let v = ((px - b.x) / b.l).clamp(0., 1.);
            match q {
                Prise::Rien => {}
                Prise::Avance => { self.glisse = Some((q, v, b)); self.minuterie(); let z = self.barre_zone(); self.peindre(Some(z)); }
                Prise::Volume => {
                    let n = (v * 100.).round() as u32;
                    if n != self.l.volume { self.l.volume = n; self.volume(); let z = self.barre_zone(); self.peindre(Some(z)); }
                }
                Prise::Colonne => {
                    let l = px - M - M / 2.;
                    let l = if l < 190. { ETROIT } else { l.min((self.w() * 0.5).min(560.)).max(280.) };
                    if l != self.lat { self.lat = l; self.decor = None; self.peindre(None); }
                }
                Prise::Ascenseur(i) => {
                    let v = ((py - b.y - b.l) / b.h).clamp(0., 1.);
                    self.def[i] = v * self.max[i];
                    self.cible[i] = self.def[i];
                    let z = if i == 0 { self.gauche() } else { self.droite() };
                    self.peindre(Some(z));
                }
            }
            return;
        }
        let apres = self.vise().map(|v| v.0);
        if avant != apres { for b in [avant, apres].into_iter().flatten() { self.peindre(Some(grandir(b))); } }
    }
    pub fn appui(&mut self, x: i32, y: i32) {
        self.souris = self.log(x, y);
        self.presse = true;
        let a = self.vise().cloned();
        if self.champ != Champ::Aucun { self.champ = Champ::Aucun; }
        if let Some((b, a)) = a {
            match a {
                Act::Prise(Prise::Rien) => {}
                Act::Prise(q) => {
                    let zone = match q {
                        Prise::Ascenseur(i) => {
                            // R sert ici de repère : y et h = course, l = où la poignée est tenue.
                            let c = self.course(i);
                            let t = self.poignee(i);
                            r(0., c.y, self.souris.1 - (c.y + (c.h - t) * self.def[i] / self.max[i].max(1.)), c.h - t)
                        }
                        _ => b,
                    };
                    let v = if q == Prise::Volume { self.l.volume as f32 / 100. } else { self.position() as f32 / self.l.piste.as_ref().map(|p| p.duree).unwrap_or(1).max(1) as f32 };
                    self.glisse = Some((q, v, zone));
                    if matches!(q, Prise::Avance | Prise::Volume) { let p = self.souris; self.souris = (-1., -1.); self.souris((p.0 * self.z) as i32, (p.1 * self.z) as i32); }
                }
                // Dans la colonne, on attend de voir si c'est un clic ou un geste.
                Act::Carte(c) if self.prendre(&c) => {}
                _ => self.agir(a),
            }
        }
        self.peindre(None);
    }
    /// Clic droit sur un titre : le même panneau que le bouton +.
    pub fn clic_droit(&mut self, x: i32, y: i32) {
        self.souris = self.log(x, y);
        if self.choix.take().is_none() {
            let i = self.hits.iter().rev().filter(|(b, _)| b.a(self.souris.0, self.souris.1)).find_map(|(_, a)| match a { Act::Piste(i) => Some((*i, false)), Act::PisteFile(i) => Some((*i, true)), _ => None });
            let p = match i { Some((i, false)) => self.pistes.get(i), Some((i, true)) => self.file.get(i), _ => None }.cloned();
            if let Some(p) = p { self.ouvrir_choix(p); }
        }
        self.peindre(None);
    }
    fn ouvrir_choix(&mut self, piste: Piste) {
        let n = 2 + self.playlists.iter().filter(|c| self.miennes.contains(&c.uri)).count();
        let (l, h) = (320., (74. + n as f32 * 52.).min(self.ht() - 40.).min(480.));
        let (x, y) = self.souris;
        let y = if y + h + 20. > self.ht() { y - h - 10. } else { y + 12. };
        self.def[2] = 0.; self.cible[2] = 0.;
        let zone = r((x - l + 30.).clamp(14., (self.w() - l - 14.).max(14.)), y.clamp(14., (self.ht() - h - 14.).max(14.)), l, h);
        self.choix = Some(Choix { piste, zone, quand: Instant::now() });
        self.animer(grandir(zone), 240);
    }
    /// Panneau de choix : la file, les titres likés, puis les playlists où l'on a le droit d'écrire.
    fn panneau_choix(&mut self, tout: R) {
        let Some((g, quand, nom)) = self.choix.as_ref().map(|c| (c.zone, c.quand, c.piste.nom.clone())) else { return };
        self.dans_choix = true;
        self.hit(tout, tout, Act::FermerChoix);
        let k = doux(quand.elapsed().as_millis() as f32 / 200.);
        self.d.op = k;
        let g = r(g.x, g.y + (1. - k) * 10., g.l, g.h);
        self.d.boite(g, 8., (0.075, 0.09, 0.105, 0.985));
        self.hits.push((g, Act::Prise(Prise::Rien)));
        self.d.texte("Add to playlist", r(g.x + 18., g.y + 11., g.l - 36., 26.), 18., 2, Al::G, BLANC);
        self.d.texte(&nom, r(g.x + 18., g.y + 34., g.l - 36., 22.), 14.5, 0, Al::G, blanc(0.6));
        let z = r(g.x + 6., g.y + 62., g.l - 12., g.h - 70.);
        let rec = &self.recents;
        let mut v: Vec<Carte> = self.playlists.iter().filter(|c| c.genre == Genre::Aimes || self.miennes.contains(&c.uri)).cloned().collect();
        v.sort_by_key(|c| (c.genre != Genre::Aimes, rec.iter().position(|q| q.uri == c.uri).unwrap_or(999)));
        self.max[2] = ((v.len() + 1) as f32 * 52. - z.h).max(0.);
        self.cible[2] = self.cible[2].min(self.max[2]);
        self.def[2] = self.def[2].min(self.max[2]);
        let (vh, vb) = self.bords(2);
        self.d.voile(z, vh, vb);
        for i in 0..=v.len() {
            let y = z.y + i as f32 * 52. - self.def[2];
            let b = r(z.x, y, z.l, 50.);
            if !b.touche(&z) { continue; }
            let s = self.survol(8, i, b.coupe(&z));
            self.d.op = k;
            self.d.boite(b, 6., blanc(0.11 * s));
            let c = if i == 0 { None } else { Some(v[i - 1].clone()) };
            let ip = r(z.x + 12., y + 6., 38., 38.);
            match &c {
                None => { self.d.boite(ip, 4., blanc(0.10)); self.d.icone(0xE8FD, ip.x + 19., ip.y + 19., 16., BLANC); }
                Some(c) => self.vignette(c, 38., ip, false),
            }
            self.d.texte(c.as_ref().map(|c| c.nom.as_str()).unwrap_or("Queue"), r(z.x + 62., y, z.l - 74., 50.), 16.5, 1, Al::G, BLANC);
            self.hit(b, z, Act::Choisir(c));
        }
        self.d.devoile();
        self.d.op = 1.;
        self.dans_choix = false;
    }
    pub fn relache(&mut self) {
        self.presse = false;
        if self.tient() { self.deposer(); } else if let Some(t) = self.tenu.take() { self.agir(Act::Carte(t.carte)); }
        match self.glisse.take() {
            Some((Prise::Avance, v, _)) => self.aller_a((v * self.l.piste.as_ref().map(|p| p.duree).unwrap_or(0) as f32) as u64),
            Some((Prise::Colonne, ..)) => self.sauver(),
            _ => {}
        }
        self.peindre(None);
    }
    fn aller_a(&mut self, ms: u64) {
        self.l.pos = ms as f64;
        self.l.quand = Some(Instant::now());
        self.suivre();
        let _ = self.tx_sol.send(json!({"type":"command","command":"seek","position_ms":ms}));
    }
    fn volume(&self) { let _ = self.tx_sol.send(json!({"type":"command","command":"set_volume","volume":self.l.volume})); }
    fn changer_volume(&mut self, d: f32) {
        self.l.volume = (self.l.volume as f32 + d).clamp(0., 100.) as u32;
        self.volume();
        let c = self.barre_zone();
        self.peindre(Some(c));
    }
    fn zoomer(&mut self, crans: f32) {
        let k = ((self.z / self.dpi + crans * 0.05) * 20.).round() / 20.;
        self.z = self.dpi * k.clamp(0.6, 1.6);
        self.decor = None;
        self.images.clear();
        self.anims.clear();
        self.avis(format!("{:.0} %", self.z / self.dpi * 100.));
        self.peindre(None);
    }
    pub fn molette(&mut self, x: i32, y: i32, crans: f32, ctrl: bool) {
        if ctrl { return self.zoomer(crans); }
        let (x, y) = self.log(x, y);
        if self.choix.is_some() {
            self.cible[2] = (self.cible[2] - crans * 96.).clamp(0., self.max[2]);
            return self.reveiller();
        }
        if self.mini() || self.barre_zone().a(x, y) { return self.changer_volume(crans * 4.); }
        let i = if x < self.droite().x { 0 } else { 1 };
        self.cible[i] = (self.cible[i] - crans * 120.).clamp(0., self.max[i]);
        self.reveiller();
    }
    pub fn touche_media(&mut self, i: i32) { self.agir(match i { 1 => Act::Lecture, 2 => Act::Suivant, _ => Act::Precedent }); }
    pub fn curseur(&self) -> (i32, i32) {
        let (x, y) = if self.champ == Champ::Filtre { (self.filtre_zone().x + 40., self.filtre_zone().y + 6.) } else if self.champ == Champ::Nom { (self.nom_zone().x + 8., self.nom_zone().y + 8.) } else { (self.recherche().x + 58., self.recherche().y + 14.) };
        ((x * self.z) as i32, (y * self.z) as i32)
    }
    fn saisie(&mut self) -> &mut String { match self.champ { Champ::Filtre => &mut self.filtre, Champ::Nom => &mut self.nom, _ => &mut self.q } }
    /// Le curseur du champ clignote tant qu'on y écrit.
    fn foyer(&mut self) { self.caret = true; self.tout_pris = false; unsafe { SetTimer(self.h, 6, 530, None); } }
    fn saisi(&mut self) {
        self.foyer();
        if self.champ == Champ::Nom {
            if let Vue::Dossier(id) = self.vue.clone() { let n = self.nom.clone(); if let Some(d) = self.rang.trouver_mut(&id) { d.nom = n; } }
            self.rang.sauver();
            self.trier();
            return self.peindre(None);
        }
        if self.champ == Champ::Recherche { unsafe { SetTimer(self.h, 3, 350, None); } } else { self.def[0] = 0.; self.cible[0] = 0.; self.trier(); }
        self.peindre(None);
    }
    pub fn caractere(&mut self, c: u16) {
        if self.champ == Champ::Aucun { if c == 32 { self.agir(Act::Lecture); } return; }
        if self.tout_pris && (c == 8 || c >= 32 && c != 127) { self.saisie().clear(); self.tout_pris = false; if c == 8 { return self.saisi(); } }
        match c {
            8 => { self.saisie().pop(); }
            c if c < 32 || c == 127 => return,
            c => { let Some(c) = char::from_u32(c as u32) else { return }; if self.saisie().chars().count() < 80 { self.saisie().push(c); } }
        }
        self.saisi();
    }
    pub fn touche(&mut self, k: u16, ctrl: bool) {
        if k == 0x1B && self.tenu.take().is_some() { return self.peindre(None); }
        if k == 0x1B && self.choix.take().is_some() { return self.peindre(None); }
        let libre = self.champ == Champ::Aucun;
        match (k, ctrl) {
            (0x46 | 0x4B, true) => { self.agir(Act::Recherche); self.peindre(None); }
            (0x4D, true) => self.agir(Act::Mini),
            (0x56, true) if !libre => {
                let t: String = presse_papiers(self.h).chars().filter(|c| !c.is_control()).take(80).collect();
                if self.tout_pris { self.saisie().clear(); }
                self.saisie().push_str(&t);
                self.saisi();
            }
            (0x41, true) if !libre => { self.foyer(); self.tout_pris = !self.saisie().is_empty(); self.peindre(None); }
            (0x08, true) if !libre => { self.saisie().clear(); self.saisi(); }
            (0x0D | 0x1B, _) if self.champ == Champ::Nom => { self.champ = Champ::Aucun; self.peindre(None); }
            (0x0D, _) if self.champ == Champ::Filtre => if let Some(c) = self.bib.first().cloned() { self.agir(Act::Carte(c)); },
            (0x0D, _) if self.champ == Champ::Recherche => self.lancer_recherche(),
            (0x1B, _) => { if libre { self.historique(-1); } else if self.saisie().is_empty() { self.champ = Champ::Aucun; self.peindre(None); } else { self.saisie().clear(); self.saisi(); } }
            (0x27, true) => self.agir(Act::Suivant),
            (0x25, true) => self.agir(Act::Precedent),
            (0x26, true) => self.changer_volume(5.),
            (0x28, true) => self.changer_volume(-5.),
            (0xBB | 0x6B, true) => self.zoomer(1.),
            (0xBD | 0x6D, true) => self.zoomer(-1.),
            (0x27, false) if libre => { let p = self.position() + 5000; self.aller_a(p.min(self.l.piste.as_ref().map(|p| p.duree).unwrap_or(0))); }
            (0x25, false) if libre => { let p = self.position().saturating_sub(5000); self.aller_a(p); }
            _ => {}
        }
    }
    pub fn historique(&mut self, sens: i32) {
        let n = self.ici as i32 + sens;
        if n < 0 || n as usize >= self.hist.len() { return; }
        self.ici = n as usize;
        self.vue = self.hist[self.ici].clone();
        self.afficher();
    }
    fn aller(&mut self, v: Vue) {
        // Déjà sur cette page (double-clic) : on remonte seulement en haut.
        let meme = match (&self.vue, &v) { (Vue::Page(a), Vue::Page(b)) => a.uri == b.uri, (Vue::Dossier(a), Vue::Dossier(b)) => a == b, (Vue::Accueil, Vue::Accueil) => true, (Vue::Grille(a), Vue::Grille(b)) => a == b, _ => false };
        if meme { self.cible[1] = 0.; return self.reveiller(); }
        self.hist.truncate(self.ici + 1);
        if self.hist.len() > 30 { self.hist.remove(0); }
        self.hist.push(v.clone());
        self.ici = self.hist.len() - 1;
        self.vue = v;
        self.afficher();
    }
    fn afficher(&mut self) {
        self.choix = None;
        let p = PAGE.fetch_add(1, Ordering::Relaxed) + 1;
        let texte = self.q.trim().to_string();
        let recherche = matches!(self.vue, Vue::Recherche) && !texte.is_empty();
        self.def[1] = 0.; self.cible[1] = 0.;
        self.anims.retain(|k, _| k.0 < 20);
        self.remplacer = recherche && self.ouverte.as_ref().is_some_and(|o| o.0 == "?") && !(self.pistes.is_empty() && self.cartes.is_empty());
        if self.remplacer {
            self.fini = false;
            self.cherche = texte.clone();
            let _ = self.tx_api.send(Dem::Chercher(texte, p));
            return self.peindre(None);
        }
        // La page quittée est gardée si elle était complète.
        let (pistes, cartes) = (std::mem::take(&mut self.pistes), std::mem::take(&mut self.cartes));
        if let Some((uri, quand)) = self.ouverte.take() {
            if uri != "?" && self.fini && pistes.len() <= 2500 && !(pistes.is_empty() && cartes.is_empty()) {
                self.memo.retain(|m| m.uri != uri);
                self.memo.push(Memo { uri, quand, pistes, cartes, total: self.total });
                if self.memo.len() > 6 { self.memo.remove(0); }
            }
        }
        self.total = 0; self.fini = true;
        self.flots.clear();
        self.vise_flot = None;
        self.suppr = None;
        if matches!(&self.vue, Vue::Dossier(id) if self.rang.trouver(id).is_none()) { self.vue = Vue::Accueil; self.hist[self.ici] = Vue::Accueil; }
        match self.vue.clone() {
            Vue::Dossier(id) => {
                let v = self.dedans(&id);
                self.cartes = v.clone();
                self.memo.retain(|m| m.quand.elapsed().as_secs() < 600);
                if let Some(i) = self.memo.iter().position(|m| m.uri == id) {
                    let m = self.memo.remove(i);
                    self.pistes = m.pistes;
                    self.ouverte = Some((id, m.quand));
                    let p = std::mem::take(&mut self.pistes);
                    self.poser_flots(&p, 16);
                    self.pistes = p;
                } else if !v.is_empty() {
                    self.fini = false;
                    self.ouverte = Some((id, Instant::now()));
                    let _ = self.tx_api.send(Dem::Dossier(v, p));
                }
            }
            Vue::Page(c) => {
                self.memo.retain(|m| m.quand.elapsed().as_secs() < 600);
                if let Some(i) = self.memo.iter().position(|m| m.uri == c.uri) {
                    let m = self.memo.remove(i);
                    self.pistes = m.pistes; self.cartes = m.cartes; self.total = m.total;
                    self.ouverte = Some((m.uri, m.quand));
                    self.ranger_titres();
                } else {
                    self.fini = false;
                    self.ouverte = Some((c.uri.clone(), Instant::now()));
                    let _ = self.tx_api.send(Dem::Ouvrir(c, p));
                }
            }
            Vue::Recherche if recherche => {
                self.fini = false;
                self.ouverte = Some(("?".into(), Instant::now()));
                self.cherche = texte.clone();
                let _ = self.tx_api.send(Dem::Chercher(texte, p));
            }
            Vue::File | Vue::Lecture => { let _ = self.tx_sol.send(json!({"type":"command","command":"get_queue","limit":50})); }
            _ => {}
        }
        self.minuterie();
        self.animer_page();
        self.peindre(None);
    }
    fn lancer_recherche(&mut self) {
        unsafe { let _ = KillTimer(self.h, 3); }
        if !matches!(self.vue, Vue::Recherche) { return self.aller(Vue::Recherche); }
        // Même texte qu'à l'instant : rien à refaire.
        if self.ouverte.is_some() && !self.q.trim().is_empty() && self.q.trim() == self.cherche { return; }
        self.afficher()
    }
    fn sol(&self, n: &str) { let _ = self.tx_sol.send(soloist::cmd(n)); }
    fn agir(&mut self, a: Act) {
        match a {
            Act::Accueil => self.aller(Vue::Accueil),
            Act::Recherche => { if !matches!(self.vue, Vue::Recherche) { self.aller(Vue::Recherche); } self.champ = Champ::Recherche; self.foyer(); }
            Act::Champ(c) => {
                if let (Champ::Nom, Vue::Dossier(id)) = (c, &self.vue) { self.nom = self.rang.trouver(id).map(|d| d.nom.clone()).unwrap_or_default(); }
                self.champ = c; self.foyer(); }
            Act::Effacer(c) => { self.champ = c; self.foyer(); self.saisie().clear(); self.saisi(); }
            Act::Hist(s) => self.historique(s),
            Act::Filtre(g) => if g != self.genre {
                self.genre = g; self.filtre.clear(); self.def[0] = 0.; self.cible[0] = 0.;
                self.trier();
                self.entree_g = Instant::now();
                let b = self.gauche();
                self.animer(b, 780);
            },
            Act::Tri => { self.rang.tri = (self.rang.tri + 1) % if self.genre == 0 && !self.rang.ordre.is_empty() { 3 } else { 2 }; self.rang.sauver(); self.trier(); }
            Act::NouveauDossier => { let id = self.rang.creer(vec![]); self.ouvrir_nouveau(id); }
            Act::SupprimerDossier => self.supprimer_dossier(),
            Act::JouerDossier => self.jouer_dossier(),
            Act::Sortir(u) => if let Vue::Dossier(id) = self.vue.clone() { self.rang.sortir(&u); self.dossier_change(&id); },
            Act::TriPage(i) => self.trier_page(i),
            Act::Grille(g) => self.aller(Vue::Grille(g)),
            Act::File => if matches!(self.vue, Vue::File) { self.historique(-1) } else { self.aller(Vue::File) },
            Act::Menu => unsafe { let _ = PostMessageW(self.h, M_MENU, WPARAM(0), LPARAM(0)); },
            Act::Recharger => self.recharger(),
            Act::Connexion if auth::client().is_none() && !auth::poser_client(&presse_papiers(self.h)) => {
                self.avis("Copy your Client ID from developer.spotify.com, then click again".into());
            }
            Act::Connexion => if !self.attente_nav {
                self.attente_nav = true;
                std::thread::spawn(|| match auth::connexion() {
                    Ok(()) => envoyer(Evt::Connecte),
                    Err(e) => { envoyer(Evt::Deconnecte); envoyer(Evt::Avis(e)); }
                });
            },
            Act::Carte(c) if c.genre == Genre::Dossier => self.aller(Vue::Dossier(c.uri)),
            Act::Carte(c) => self.aller(Vue::Page(c)),
            Act::JouerCarte(c) => {
                if self.page_joue(&c.uri) && self.l.actif { return self.agir(Act::Lecture); }
                self.lancer_page(c.uri, None);
            }
            Act::Piste(i) => {
                let Some(p) = self.pistes.get(i) else { return };
                if self.l.actif && self.l.piste.as_ref().is_some_and(|q| q.uri == p.uri) { return self.agir(Act::Lecture); }
                if let Vue::Page(c) = &self.vue { if c.genre != Genre::Artiste { return self.lancer_page(c.uri.clone(), Some(i)); } }
                let uris = self.pistes[i..].iter().take(100).map(|p| p.uri.clone()).collect();
                let _ = self.tx_jeu.send(Dem::Jouer { contexte: None, uri: Some(p.uri.clone()), uris });
                self.joue_trie = None;
            }
            Act::PisteFile(i) => for _ in 0..=i.min(20) { self.sol("skip_next"); },
            Act::Ajouter(p) => self.ouvrir_choix(p),
            Act::FermerChoix => self.choix = None,
            Act::Choisir(c) => {
                let Some(q) = self.choix.take() else { return };
                match c {
                    Some(c) => api::ajouter(c, q.piste),
                    None => {
                        let _ = self.tx_sol.send(json!({"type":"command","command":"add_to_queue","uri":q.piste.uri}));
                        self.avis("Added to queue".into());
                    }
                }
            }
            Act::Lecture => if self.l.joue && self.l.actif { self.sol("pause") } else {
                if !self.l.actif { self.sol("activate"); }
                self.sol("play");
            },
            Act::Suivant => { self.sens = 1.; self.sol("skip_next"); }
            Act::Precedent => { self.sens = -1.; self.sol("skip_prev"); }
            Act::VueLecture => if matches!(self.vue, Vue::Lecture) { self.historique(-1) } else { self.aller(Vue::Lecture) },
            Act::Style => {
                self.style = (self.style + 1) % 3;
                self.avis(["Bar: string", "Bar: waveform", "Bar: simple line"][self.style as usize].into());
                self.sauver();
            }
            Act::Mini => unsafe { let _ = PostMessageW(self.h, M_MINI, WPARAM(0), LPARAM(0)); },
            Act::Fenetre(c) => unsafe { let _ = if c == SC_CLOSE { PostMessageW(self.h, WM_CLOSE, WPARAM(0), LPARAM(0)) } else { PostMessageW(self.h, WM_SYSCOMMAND, WPARAM(c as usize), LPARAM(0)) }; },
            Act::Aleatoire => { let _ = self.tx_sol.send(json!({"type":"command","command":"set_shuffle","enabled":!self.l.aleatoire})); }
            Act::Repeter => {
                let (piste, ctx) = match self.l.repete.as_str() { "off" => (false, true), "context" => (true, false), _ => (false, false) };
                for (c, b) in [("set_repeat_track", piste), ("set_repeat_context", ctx)] { if !b { let _ = self.tx_sol.send(json!({"type":"command","command":c,"enabled":false})); } }
                for (c, b) in [("set_repeat_track", piste), ("set_repeat_context", ctx)] { if b { let _ = self.tx_sol.send(json!({"type":"command","command":c,"enabled":true})); } }
            }
            Act::Muet => {
                if self.l.volume > 0 { self.l.avant_muet = self.l.volume; self.l.volume = 0; } else { self.l.volume = self.l.avant_muet.max(10); }
                self.volume();
            }
            Act::Prise(_) => {}
        }
    }
}

impl App {
    // ---------- mise en page ----------
    fn w(&self) -> f32 { self.px.0 as f32 / self.z }
    fn ht(&self) -> f32 { self.px.1 as f32 / self.z }
    fn tout_r(&self) -> R { r(0., 0., self.w(), self.ht()) }
    fn barre_zone(&self) -> R { if self.mini() { self.tout_r() } else { r(M, self.ht() - M - HB, self.w() - 2. * M, HB) } }
    fn lg(&self) -> f32 { if self.w() < 1000. { ETROIT } else { self.lat.min(self.w() * 0.5) } }
    fn etroit(&self) -> bool { self.lg() <= ETROIT }
    fn logo_zone(&self) -> R { r(M + 12., T / 2. - 29., 58., 58.) }
    fn gauche(&self) -> R { r(M, T, self.lg(), self.barre_zone().y - M - T) }
    fn droite(&self) -> R { let x = M + self.lg() + M; r(x, T, self.w() - M - x, self.barre_zone().y - M - T) }
    /// Partie qui défile, à gauche puis à droite.
    fn course(&self, i: usize) -> R {
        if i == 0 { let g = self.gauche(); let y = if self.etroit() { g.y + 12. } else { g.y + 172. }; r(g.x, y, g.l, g.y + g.h - y - 12.) }
        else { let d = self.droite(); r(d.x, d.y + 8., d.l, d.h - 16.) }
    }
    /// Grande recherche, au milieu du bandeau.
    fn filtre_zone(&self) -> R { let g = self.gauche(); r(g.x + 14., g.y + 122., g.l - 140., 38.) }
    fn recherche(&self) -> R {
        let l = (self.w() - 520.).clamp(170., 700.);
        r(((self.w() - l) / 2.).min(self.w() - 252. - l), (T - 52.) / 2., l, 52.)
    }
    fn bords(&self, i: usize) -> (f32, f32) { ((self.def[i] / 40.).clamp(0., 1.), ((self.max[i] - self.def[i]) / 40.).clamp(0., 1.)) }
    fn poignee(&self, i: usize) -> f32 { let h = self.course(i).h; (h * h / (h + self.max[i])).max(44.) }

    fn sur(&self, b: &R) -> bool { (self.choix.is_none() || self.dans_choix) && !self.tient() && self.glisse.is_none() && b.a(self.souris.0, self.souris.1) }
    fn hit(&mut self, b: R, clip: R, a: Act) { let c = b.coupe(&clip); if c.l > 0. && c.h > 0. { self.hits.push((c, a)); } }
    /// Survol en fondu, de 0 à 1.
    fn survol(&mut self, genre: u8, i: usize, b: R) -> f32 { let c = self.sur(&b) as u8 as f32; self.a(genre, i, c, grandir(b)) }

    /// `base` est la taille au repos : elle fixe la taille téléchargée, même quand la pochette grossit.
    fn pochette(&mut self, url: &str, base: f32, b: R, ray: f32) {
        if !b.touche(&self.d.zone) { return; }
        let t = (base * self.z).round() as u32;
        self.horloge += 1;
        let mut op = 0.;
        match self.images.get_mut(&(url.to_string(), t)) {
            Some(Etat::Pret(bm, vu, ne)) => {
                *vu = self.horloge;
                op = doux(ne.elapsed().as_millis() as f32 / 240.);
                let bm = bm.clone();
                if op < 1. { match self.dessous.take() { Some(d) => self.d.image(&d, b, b, ray, 1.), None => self.d.boite(b, ray, blanc(0.10 * (1. - op))) } }
                let c = if (b.l - base).abs() < 0.01 { self.d.cale(b) } else { b };
                self.d.image(&bm, c, c, ray, op);
            }
            Some(Etat::Attente(ou)) => *ou = ou.union(&b),
            Some(_) => {}
            None if !url.is_empty() => {
                // Les pochettes gardées ne dépassent pas 9 Mo : les plus anciennes partent, jamais celles qui se voient.
                let poids = |k: &(String, u32)| k.1 as usize * k.1 as usize * 4;
                let mut total: usize = self.images.keys().map(poids).sum();
                if total > 9 << 20 {
                    let h = self.horloge;
                    let mut v: Vec<_> = self.images.iter().filter_map(|(k, e)| match e { Etat::Pret(_, n, _) if *n + 300 < h => Some((*n, k.clone())), _ => None }).collect();
                    v.sort();
                    for (_, k) in v { if total < 6 << 20 { break; } total -= poids(&k); self.images.remove(&k); }
                }
                self.images.insert((url.to_string(), t), Etat::Attente(b));
                let _ = self.tx_img.send((url.to_string(), t));
            }
            None => {}
        }
        let dessous = self.dessous.take();
        if op == 0. {
            if let Some(d) = dessous { return self.d.image(&d, b, b, ray, 1.); }
            self.d.boite(b, ray, blanc(0.10));
            self.d.icone(0xE8D6, b.x + b.l / 2., b.y + b.h / 2., base * 0.3, blanc(0.35));
        }
    }
    fn vignette(&mut self, c: &Carte, base: f32, b: R, grande: bool) {
        if c.genre == Genre::Aimes {
            self.d.degrade(b, 5., (0.05, 0.24, 0.30, 1.), (0.93, 0.62, 0.20, 1.));
            return self.d.icone(0xEB52, b.x + b.l / 2., b.y + b.h / 2., base * 0.32, BLANC);
        }
        if c.genre == Genre::Dossier { return self.eventail(c, base, b, grande); }
        let ray = if c.genre == Genre::Artiste { b.l / 2. } else { 5. };
        self.pochette(if grande { &c.grande } else { &c.petite }, base, b, ray);
    }

    pub fn peindre(&mut self, zone: Option<R>) {
        if !self.active() || crate::temps::gele() { return; }
        if self.bits.is_null() { self.tampon(); }
        if self.bits.is_null() { return; }
        let z = self.z;
        let plein = RECT { left: 0, top: 0, right: self.px.0, bottom: self.px.1 };
        let refaire = self.decor.is_none();
        let zone = if refaire { None } else { zone };
        let px = zone.map(|b| RECT { left: ((b.x * z).floor() as i32).max(0), top: ((b.y * z).floor() as i32).max(0),
            right: ((b.x + b.l) * z).ceil().min(self.px.0 as f32) as i32, bottom: ((b.y + b.h) * z).ceil().min(self.px.1 as f32) as i32 }).unwrap_or(plein);
        if px.right <= px.left || px.bottom <= px.top { return; }
        if zone.is_none() { self.sale = false; }
        if refaire { self.refaire_decor(plein); }
        if self.d.debut(self.dc, px, z).is_err() { return; }
        self.hits.clear();
        self.egaliseurs.clear();
        self.tout();
        if self.d.fin().is_err() { return; }
        unsafe { let dc = GetDC(self.h); self.copier(dc, px); ReleaseDC(self.h, dc); }
    }

    /// Tout ce qui ne change ni au survol ni au défilement, dessiné une fois puis gardé.
    fn refaire_decor(&mut self, plein: RECT) {
        if self.d.debut(self.dc, plein, self.z).is_err() { return; }
        let t = self.tout_r();
        if self.couleurs {
            match self.verre.clone() { Some(v) => self.d.image(&v, t, t, 0., 1.), None => self.d.boite(t, 0., (0.13, 0.17, 0.19, 1.)) }
        }
        // Un seul décor pour toute la fenêtre : rien n'est posé dessus, seul l'espace sépare. En verre, ce voile laisse voir derrière.
        let (h, b) = if self.couleurs { (0.16, 0.36) } else { (0.30, 0.48) };
        self.d.degrade(t, 0., noir(h), noir(b));
        if self.d.fin().is_err() { return; }
        unsafe { let _ = GdiFlush(); }
        let d = unsafe { std::slice::from_raw_parts(self.bits, (self.px.0 * self.px.1 * 4) as usize) };
        // En verre, le décor est un dégradé vertical : une seule colonne de pixels suffit, au lieu de toute la fenêtre.
        self.decor = if self.couleurs { self.d.bitmap_brut(self.px.0 as u32, self.px.1 as u32, d) } else {
            let v: Vec<u8> = d.chunks_exact(self.px.0 as usize * 4).flat_map(|l| l[..4].to_vec()).collect();
            self.d.bitmap_brut(1, self.px.1 as u32, &v)
        };
    }

    fn tout(&mut self) {
        let tout = self.tout_r();
        if let Some(b) = self.decor.clone() { self.d.calque(&b, self.z); }
        if self.mini() { self.petit(tout); } else {
            let b = self.barre_zone();
            if !self.rapide || self.gauche().touche(&self.d.zone) { self.panneau_gauche(tout); }
            if !self.rapide || self.droite().touche(&self.d.zone) { self.panneau_droit(tout); }
            if !self.rapide || b.touche(&self.d.zone) { self.barre(b, tout); }
            if !self.rapide { self.bandeau(tout); } else if DISQUE.touche(&self.d.zone) { self.disque(tout); }
            if self.rapide { return; }
            // Entre les deux colonnes : une ligne à saisir pour changer la largeur.
            if self.w() >= 1000. {
                let g = self.gauche();
                let b = r(M + self.lg() + 1., T, M - 2., g.y + g.h - T);
                let tire = matches!(self.glisse, Some((Prise::Colonne, ..)));
                let c = (tire || self.sur(&b)) as u8 as f32;
                let s = self.a(22, 9, c, b);
                self.d.boite(r(b.x + b.l / 2. - 1., b.y + 6., 2., b.h - 12.), 1., alpha(self.accent, 0.9 * s));
                self.hit(b, tout, Act::Prise(Prise::Colonne));
            }
        }
        self.boutons_fenetre(tout);
        self.panneau_choix(tout);
        self.fantome();
        // Petit message, qui monte puis s'efface.
        if !self.avis.is_empty() {
            let s = self.avis.clone();
            let l = (self.d.largeur(&s, 16., 1) + 40.).min(tout.l - 40.);
            let y = if self.mini() { tout.h - 44. } else { self.barre_zone().y - 56. };
            let zone = r((tout.l - l) / 2., y, l, 40.);
            let k = self.a(24, 0, self.avis_vu as u8 as f32, grandir(r(zone.x, zone.y, zone.l, zone.h + 14.)));
            self.d.op = k;
            let b = r(zone.x, zone.y + (1. - k) * 12., zone.l, 36.);
            self.d.boite(b, 7., (0.03, 0.05, 0.07, 0.94));
            self.d.texte(&s, b, 16., 1, Al::C, BLANC);
            self.d.op = 1.;
        }
    }

    fn boutons_fenetre(&mut self, tout: R) {
        let grande = unsafe { IsZoomed(self.h) }.as_bool();
        let mini = self.mini();
        // Dans le mini-lecteur, ils n'apparaissent qu'au survol.
        let c = !mini || self.sur(&tout);
        let vu = self.a(21, 9, c as u8 as f32, r(tout.l - 190., 0., 190., 40.));
        if vu < 0.02 { return; }
        self.d.op = vu;
        let (l, h) = if mini { (34., 28.) } else { (46., 34.) };
        let v = [(SC_CLOSE, 0xE8BBu32), (SC_MAXIMIZE, if grande { 0xE923 } else { 0xE922 }), (SC_MINIMIZE, 0xE921), (0, if mini { 0xE740 } else { 0xE73F }), (1, 0xE712)];
        let mut x = tout.l;
        for (i, (cmd, ic)) in v.into_iter().enumerate() {
            if mini && (cmd == SC_MAXIMIZE || cmd == 1) { continue; }
            x -= l;
            let b = r(x, 0., l, h);
            let s = self.survol(21, i, b);
            self.d.boite(b, 0., if i == 0 { (0.85, 0.16, 0.18, s) } else { blanc(0.16 * s) });
            self.d.icone(ic, x + l / 2., h / 2., if i > 2 { 13. } else { 10. }, blanc(0.75 + 0.25 * s));
            self.hit(b, tout, match cmd { 0 => Act::Mini, 1 => Act::Menu, c => Act::Fenetre(c) });
        }
        self.d.op = 1.;
    }

    fn ascenseur(&mut self, i: usize, tout: R) {
        if self.max[i] <= 0. { return; }
        let (c, t) = (self.course(i), self.poignee(i));
        let zone = r(c.x + c.l - 13., c.y, 13., c.h);
        let tire = matches!(self.glisse, Some((Prise::Ascenseur(j), ..)) if j == i);
        let s = self.a(22, 10 + i, (tire || self.sur(&zone)) as u8 as f32, zone);
        let b = r(c.x + c.l - 6. - 3. * s, c.y + (c.h - t) * self.def[i] / self.max[i], 3. + 4. * s, t);
        self.d.boite(b, 1.5, blanc(0.26 + 0.34 * s));
        self.hit(r(zone.x, b.y, 13., t), tout, Act::Prise(Prise::Ascenseur(i)));
    }

    fn egaliseur(&mut self, x: f32, y: f32) {
        let n = if self.l.joue { onde::niveau() } else { 0. };
        for i in 0..4 {
            let f = 0.5 + 0.5 * (self.phase * (7.3 + i as f32 * 2.1) + i as f32 * 1.7).sin();
            let h = 3. + 13. * (0.25 + 0.75 * n) * if self.l.joue { f } else { 0. };
            self.d.boite(r(x - 8. + i as f32 * 4.5, y + 7. - h, 2.8, h), 1., self.accent);
        }
        self.egaliseurs.push(r(x - 11., y - 11., 22., 22.));
    }

    fn panneau_gauche(&mut self, tout: R) {
        let etroit = self.etroit();
        let g = self.gauche();
        // Colonne réduite : le filtre ne se voit plus, il ne doit donc plus rien cacher.
        if etroit && !self.filtre.is_empty() { self.filtre.clear(); self.trier(); }
        if !etroit {
            self.d.icone(0xE8F1, g.x + 35., g.y + 38., 21., BLANC);
            self.d.texte("Your Library", r(g.x + 66., g.y + 20., g.l - 188., 36.), 20., 2, Al::G, BLANC);
            let trois = [(g.x + g.l - 80., 0xE72Cu32, Act::Recharger), (g.x + g.l - 38., 0xE8F4, Act::NouveauDossier), (g.x + g.l - 122., 0xE8A9, Act::Grille(self.genre))];
            for (i, (x, ic, a)) in trois.into_iter().take(if g.l < 330. { 2 } else { 3 }).collect::<Vec<_>>().into_iter().enumerate() {
                self.bouton(ic, x, g.y + 38., 16., a, 30 + i, None, tout);
            }
            // Onglets : le trait glisse de l'un à l'autre.
            let zone = r(g.x, g.y + 68., g.l, 38.);
            let mut x = g.x + 24.;
            let (mut tx, mut tl) = (x, 40.);
            for (i, t) in ["Playlists", "Artists", "Albums"].iter().enumerate() {
                let on = self.genre == i as u8;
                let l = self.d.largeur(t, 16.5, 1);
                let b = r(x - 8., zone.y, l + 16., 36.);
                let s = self.survol(2, i, b);
                self.d.texte(t, r(x, zone.y, l + 6., 32.), 16.5, 1, Al::G, blanc(if on { 1. } else { 0.6 + 0.4 * s }));
                self.hit(b, tout, Act::Filtre(i as u8));
                if on { tx = x; tl = l; }
                x += l + 28.;
            }
            let (tx, tl) = (self.a(2, 8, tx, zone), self.a(2, 9, tl, zone));
            self.d.boite(r(tx, zone.y + 32.5, tl, 2.5), 1., self.accent);
            // Filtre et tri.
            let bf = self.filtre_zone();
            let on = self.champ == Champ::Filtre;
            let s = self.a(2, 7, if on { 1. } else if self.sur(&bf) { 0.5 } else { 0. }, grandir(bf));
            self.d.boite(bf, 6., blanc(0.11 * s));
            self.d.icone(0xE721, bf.x + 18., bf.y + 19., 14., blanc(0.7 + 0.3 * s));
            self.hit(bf, tout, Act::Champ(Champ::Filtre));
            let t = self.filtre.clone();
            self.champ_texte(&t, "Filter", on, r(bf.x + 40., bf.y, bf.l - 74., bf.h), 16., 0);
            if !t.is_empty() { self.bouton(0xE711, bf.x + bf.l - 18., bf.y + 19., 11., Act::Effacer(Champ::Filtre), 45, None, tout); }
            let bt = r(g.x + g.l - 116., g.y + 122., 88., 38.);
            let s = self.survol(2, 6, bt);
            self.d.texte(match self.rang.tri { 1 => "A to Z", 2 if self.genre == 0 => "My order", _ => "Recents" }, r(bt.x, bt.y, 66., 38.), 15.5, 1, Al::D, blanc(0.7 + 0.3 * s));
            self.d.forme(&[(-5., -2.5), (5., -2.5), (0., 3.5)], bt.x + 79., bt.y + 19., blanc(0.7 + 0.3 * s));
            self.hit(bt, tout, Act::Tri);
        }
        let z = self.course(0);
        let v = std::mem::take(&mut self.bib);
        let pas = 78.;
        self.max[0] = (v.len() as f32 * pas + 6. - z.h).max(0.);
        self.cible[0] = self.cible[0].min(self.max[0]);
        self.def[0] = self.def[0].min(self.max[0]);
        let (vh, vb) = self.bords(0);
        self.d.voile(z, vh, vb);
        let deb = (self.def[0] / pas) as usize;
        let (pris, sous) = match &self.tenu { Some(t) if t.actif => (Some(t.i), t.sur), _ => (None, None) };
        for (i, c) in v.iter().enumerate().skip(deb.saturating_sub(1)) {
            if pris == Some(i) { continue; }
            let y0 = z.y + i as f32 * pas - self.def[0];
            if y0 > z.y + z.h + pas { break; }
            let y0 = y0 + self.decalage(i, g);
            let y = y0 + self.entre_de(self.entree_g, i.saturating_sub(deb));
            let b = r(z.x + 12., y, z.l - 24., 74.);
            let s = self.survol(3, i, b.coupe(&z));
            let vise = self.a(10, i, (sous == Some(i)) as u8 as f32, g);
            self.d.boite(b, 7., blanc(0.11 * s));
            self.d.boite(b, 7., alpha(self.accent, 0.24 * vise));
            self.ouvre = s.max(vise);
            let x = if etroit { z.x + (z.l - 54.) / 2. } else { z.x + 24. };
            self.vignette(c, 54., grossir(r(x, y + 10., 54., 54.), 1. + 0.05 * s + 0.08 * vise), false);
            let joue = self.l.piste.is_some() && (self.page_joue(&c.uri) || self.rang.trouver(&c.uri).is_some_and(|d| d.dedans.iter().any(|u| self.page_joue(u))));
            if !etroit {
                let l = z.l - 122. - if joue { 34. } else { 0. };
                self.d.texte(&c.nom, r(z.x + 94., y + 11., l, 27.), 18., 1, Al::G, if joue { self.accent } else { BLANC });
                self.d.texte(&c.sous, r(z.x + 94., y + 38., l, 24.), 15., 0, Al::G, blanc(0.62));
                if joue { self.egaliseur(z.x + z.l - 40., y + 37.); }
            } else if joue { self.d.boite(r(z.x, y + 18., 3., 38.), 0., self.accent); }
            self.hit(b, z, Act::Carte(c.clone()));
        }
        self.d.op = 1.;
        if v.is_empty() && !etroit {
            let t = if !self.signe { "Sign in to see your library" } else if self.chargement { "Loading..." } else if !self.filtre.is_empty() { "No match" } else { "Nothing here" };
            self.d.texte(t, r(z.x, z.y + 20., z.l, 40.), 16., 0, Al::C, blanc(0.6));
        }
        self.d.devoile();
        self.bib = v;
        self.ascenseur(0, tout);
    }

    /// Texte d'un champ : l'indication reste jusqu'à la première lettre, et un texte trop long défile vers sa fin.
    fn champ_texte(&mut self, t: &str, vide: &str, on: bool, b: R, taille: f32, g: u8) {
        let l = if t.is_empty() { 0. } else { self.d.largeur(t, taille, g) };
        if t.is_empty() { self.d.texte(vide, b, taille, g, Al::G, blanc(0.55)); }
        else if !on { self.d.texte(t, b, taille, g, Al::G, BLANC); }
        else {
            let x = b.x - (l + 4. - b.l).max(0.);
            self.d.clip(b);
            if self.tout_pris { self.d.boite(r(x - 1., b.y + b.h / 2. - taille * 0.68, l + 2., taille * 1.36), 2., alpha(self.accent, 0.35)); }
            self.d.texte(t, r(x, b.y, l + 20., b.h), taille, g, Al::G, BLANC);
            self.d.declip();
        }
        if on && self.caret && !self.tout_pris { self.d.boite(r(b.x + l.min(b.l - 4.) + 1., b.y + b.h / 2. - taille * 0.6, 1.5, taille * 1.2), 0., self.accent); }
    }

    /// Mot cliquable, souligné au survol. Rend sa largeur.
    fn lien(&mut self, t: &str, a: Act, b: R, taille: f32, c: f32, clip: R) -> f32 {
        let l = self.d.largeur(t, taille, 0).min(b.l);
        let zone = r(b.x, b.y, l, b.h);
        let s = self.sur(&zone.coupe(&clip)) as u8 as f32;
        self.d.texte(t, b, taille, 0, Al::G, blanc(c + (1. - c) * s));
        self.d.boite(r(b.x, b.y + b.h / 2. + taille * 0.46, l, 1.), 0., blanc(s));
        self.hit(zone, clip, a);
        l
    }
    /// Les artistes d'un titre, chacun menant à sa page.
    fn artistes(&mut self, p: &Piste, b: R, taille: f32, c: f32, clip: R) {
        // Même hors de la zone redessinée, le lien doit rester cliquable.
        if self.rapide && !b.touche(&self.d.zone) { return; }
        if p.qui.is_empty() { return self.d.texte(&p.artistes, b, taille, 0, Al::G, blanc(c)); }
        let mut x = b.x;
        for (i, (uri, nom)) in p.qui.iter().enumerate() {
            let reste = b.x + b.l - x;
            if reste < taille { break; }
            let nom = if i + 1 < p.qui.len() { format!("{nom},") } else { nom.clone() };
            let carte = Carte { genre: Genre::Artiste, uri: uri.clone(), nom: p.qui[i].1.clone(), sous: "Artist".into(), petite: String::new(), grande: String::new() };
            x += self.lien(&nom, Act::Carte(carte), r(x, b.y, reste, b.h), taille, c, clip) + taille * 0.28;
        }
    }
    fn album(&mut self, p: &Piste, b: R, taille: f32, c: f32, clip: R) {
        if p.lien_album.is_empty() { return self.d.texte(&p.album, b, taille, 0, Al::G, blanc(c)); }
        let carte = Carte { genre: Genre::Album, uri: p.lien_album.clone(), nom: p.album.clone(), sous: format!("Album . {}", p.artistes), petite: p.petite.clone(), grande: p.grande.clone() };
        self.lien(&p.album, Act::Carte(carte), b, taille, c, clip);
    }

    /// Bouton icône : il s'éclaire au survol et s'enfonce au clic.
    fn bouton(&mut self, ic: u32, x: f32, y: f32, taille: f32, a: Act, cle: usize, c: Option<C>, clip: R) {
        let b = r(x - 18., y - 18., 36., 36.);
        let s = self.survol(20, cle, b);
        let e = if self.presse && self.sur(&b) { 0.82 } else { 1. };
        let p = self.a(25, cle, e, grandir(b));
        let c = c.unwrap_or(blanc(0.7 + 0.3 * s));
        let t = taille * p * (1. + 0.08 * s);
        if ic == 0xE892 || ic == 0xE893 {
            let k = t / 20.;
            let q = if ic == 0xE893 { k } else { -k };
            self.d.forme(&[(-8. * q, -9.5 * k), (7. * q, 0.), (-8. * q, 9.5 * k)], x, y, c);
            self.d.boite(r(if q > 0. { x + 7.2 * k } else { x - 9.4 * k }, y - 9.5 * k, 2.2 * k, 19. * k), 0.8, c);
        } else { self.d.icone(ic, x, y, (t * 2.).round() / 2., c); }
        self.hit(b, clip, a);
    }

    /// Le triangle se coupe en deux et devient les barres de pause.
    fn bouton_lecture(&mut self, x: f32, y: f32, ray: f32, cle: usize, joue: bool, a: Act, clip: R) {
        let b = r(x - ray, y - ray, ray * 2., ray * 2.);
        let op = self.d.op;
        let s = self.survol(20, cle, b);
        let e = if self.presse && self.sur(&b) { 0.9 } else { 1. };
        let p = self.a(25, cle, e, grandir(b)) * (1. + 0.06 * s);
        let m = self.a(26, cle, joue as u8 as f32, grandir(b));
        self.d.op = op;
        self.d.rond(x, y, ray * p, BLANC);
        let k = ray * p / 23.;
        let f = |a: [(f32, f32); 4], b: [(f32, f32); 4]| -> Vec<(f32, f32)> { a.iter().zip(&b).map(|(p, q)| (mel(p.0, q.0, m) * k, mel(p.1, q.1, m) * k)).collect() };
        let c = (0.06, 0.08, 0.09, 1.);
        self.d.forme(&f([(-6., -10.), (2.3, -4.8), (2.3, 4.8), (-6., 10.)], [(-7., -8.5), (-2., -8.5), (-2., 8.5), (-7., 8.5)]), x, y, c);
        self.d.forme(&f([(1.7, -5.2), (10., 0.), (10., 0.), (1.7, 5.2)], [(2., -8.5), (7., -8.5), (7., 8.5), (2., 8.5)]), x, y, c);
        self.hit(b, clip, a);
    }

    /// Le logo ramène à l'accueil. Au survol ses pixels s'écartent, et quelques-uns s'en détachent avec la musique.
    fn disque(&mut self, tout: R) {
        let bl = self.logo_zone();
        let k = self.survol(22, 3, bl);
        let (cx, cy, cote) = (M + 41., T / 2., 34.);
        let t = (cote * self.z).round() as u32;
        if self.logo.as_ref().map(|l| l.0) != Some(t) { self.logo = image::interne(crate::logo(t), t).and_then(|p| self.d.bitmap(&p)).map(|b| (t, b)); }
        let ms = self.revenu.elapsed().as_millis() as f32;
        let vu = doux((ms - FORME + 300.) / 700.);
        self.d.halo(cx, cy, 58., (0.42, 0.26, 0.95, (0.30 + 0.16 * k) * vu));
        self.grains.poussiere(&self.d, cx, cy, cote, self.phase, vu);
        if ms < FORME + 160. { self.grains.arrivee(&self.d, cx, cy, cote, ms); }
        else if k > 0.004 { self.grains.ecarter(&self.d, cx, cy, cote, k); }
        if let Some((_, l)) = self.logo.clone() {
            let b = self.d.cale(r(cx - cote / 2., cy - cote / 2., cote, cote));
            self.d.image(&l, b, b, 0., ((ms - FORME + 160.) / 320.).clamp(0., 1.) * (1. - k * 4.).max(0.));
        }
        self.hit(bl, tout, Act::Accueil);
    }

    fn bandeau(&mut self, tout: R) {
        self.disque(tout);
        let bs = self.recherche();
        let cy = bs.y + bs.h / 2.;
        let ok = [self.ici > 0, self.ici + 1 < self.hist.len()];
        for (i, ic) in [0xE72Bu32, 0xE72A].into_iter().enumerate() {
            self.bouton(ic, bs.x - 86. + i as f32 * 46., cy, 18., Act::Hist(i as i32 * 2 - 1), 40 + i, if ok[i] { None } else { Some(blanc(0.25)) }, tout);
        }
        let on = self.champ == Champ::Recherche;
        let zone = grandir(bs);
        let s = self.a(22, 2, if on { 1. } else if self.sur(&bs) { 0.5 } else { 0. }, zone);
        let trait_ = self.a(22, 1, on as u8 as f32, zone);
        self.d.boite(bs, 8., blanc(0.09 + 0.05 * s));
        self.d.boite(r(bs.x + 8. + (bs.l - 16.) * (1. - trait_) / 2., bs.y + bs.h - 2.5, (bs.l - 16.) * trait_, 2.5), 1., self.accent);
        self.d.icone(0xE721, bs.x + 30., cy, 19., blanc(0.75 + 0.25 * s));
        self.hit(bs, tout, Act::Recherche);
        let t = self.q.clone();
        self.champ_texte(&t, if bs.l > 330. { "Search songs, artists, albums" } else { "Search" }, on, r(bs.x + 60., bs.y, bs.l - 110., bs.h), 20., 0);
        if !t.is_empty() { self.bouton(0xE711, bs.x + bs.l - 28., cy, 13., Act::Effacer(Champ::Recherche), 46, None, tout); }
    }

    fn panneau_droit(&mut self, tout: R) {
        let z = self.course(1);
        let (vh, vb) = self.bords(1);
        self.d.voile(z, vh, vb);
        let h = if matches!(self.vue, Vue::Lecture) { self.en_grand(z) } else if self.signe || matches!(self.vue, Vue::File) { self.contenu(z) } else { self.bienvenue(z) };
        self.d.op = 1.;
        self.d.devoile();
        self.max[1] = (h - z.h).max(0.);
        if self.cible[1] > self.max[1] { self.cible[1] = self.max[1]; self.def[1] = self.def[1].min(self.max[1]); }
        self.ascenseur(1, tout);
    }

    fn bienvenue(&mut self, z: R) -> f32 {
        let y = z.y + z.h * 0.28 + self.entre(0);
        self.d.texte("Welcome", r(z.x, y, z.l, 54.), 42., 2, Al::C, BLANC);
        self.d.texte("Sign in to bring in your playlists and liked songs.", r(z.x, y + 54., z.l, 34.), 18., 0, Al::C, blanc(0.8));
        let b = r(z.x + z.l / 2. - 125., y + 108., 250., 50.);
        let s = self.survol(22, 5, b);
        self.d.boite(b, 7., blanc(1. - 0.12 * s));
        self.d.texte(if self.attente_nav { "Check your browser..." } else { "Sign in with Spotify" }, b, 18., 2, Al::C, (0.04, 0.06, 0.07, 1.));
        self.hit(b, z, Act::Connexion);
        0.
    }

    fn cartes(&mut self, v: &[Carte], z: R, y0: f32) -> f32 {
        let (x0, l) = (z.x + 36., z.l - 72.);
        let n = ((l + 24.) / 222.).floor().max(2.);
        let lc = (l - 24. * (n - 1.)) / n;
        let hc = lc + 44.;
        let mut vus = 0;
        for (i, c) in v.iter().enumerate() {
            let (cx, cy) = (x0 + (i % n as usize) as f32 * (lc + 24.), y0 + (i / n as usize) as f32 * (hc + 24.));
            if !r(cx, cy, lc, hc).touche(&z) { continue; }
            let cy = cy + self.entre_de(self.entree_l, vus + 2);
            vus += 1;
            let b = r(cx, cy, lc, hc);
            let s = self.survol(4, i, b.coupe(&z));
            self.d.boite(b, 8., blanc(0.13 * s));
            let li = lc - 32.;
            self.vignette(c, li, grossir(r(cx + 16., cy + 16., li, li), 1. + 0.03 * s), true);
            self.d.texte(&c.nom, r(cx + 16., cy + lc - 8., li, 26.), 17.5, 1, Al::G, BLANC);
            self.d.texte(&c.sous, r(cx + 16., cy + lc + 16., li, 22.), 14.5, 0, Al::G, blanc(0.65));
            self.hit(b, z, Act::Carte(c.clone()));
            if s > 0.02 && c.genre != Genre::Artiste {
                let op = self.d.op;
                self.d.op = op * s;
                let joue = self.l.joue && self.page_joue(&c.uri);
                self.bouton_lecture(cx + lc - 44., cy + lc - 44. + (1. - s) * 12., 21., 1000 + i, joue, Act::JouerCarte(c.clone()), z);
                if matches!(self.vue, Vue::Dossier(_)) { self.bouton(0xE711, cx + lc - 34., cy + 34., 13., Act::Sortir(c.uri.clone()), 3000 + i, None, z); }
                self.d.op = op;
            }
        }
        self.d.op = 1.;
        (v.len() as f32 / n).ceil() * (hc + 24.)
    }

    fn lignes(&mut self, file: bool, z: R, y0: f32) -> f32 {
        let v = if file { std::mem::take(&mut self.file) } else { std::mem::take(&mut self.pistes) };
        let album = !matches!(&self.vue, Vue::Page(c) if c.genre == Genre::Album) && z.l > 600.;
        let (x0, l) = (z.x + 28., z.l - 56.);
        // La date d'ajout, si la place le permet.
        let date = !file && album && l > 900. && matches!(self.vue, Vue::Page(_)) && v.iter().any(|p| !p.ajoute.is_empty());
        let ici_date = tri::ici();
        let deb = ((z.y - y0) / 68.).floor().max(0.) as usize;
        for (i, p) in v.iter().enumerate().skip(deb) {
            let y = y0 + i as f32 * 68.;
            if y > z.y + z.h { break; }
            let y = y + self.entre_de(self.entree_l, i - deb + 1);
            let b = r(x0, y, l, 64.);
            let s = self.survol(5, i, b.coupe(&z));
            let ici = !file && self.l.piste.as_ref().is_some_and(|q| q.uri == p.uri);
            self.d.boite(b, 7., blanc(0.12 * s + if ici { 0.07 } else { 0. }));
            let op = self.d.op;
            if ici && s < 0.5 { self.egaliseur(x0 + 30., y + 32.); } else {
                self.d.op = op * (1. - s);
                self.d.texte(&(i + 1).to_string(), r(x0 + 6., y, 46., 64.), 16.5, 0, Al::C, blanc(0.55));
                self.d.op = op * s;
                self.d.forme(&[(-5., -7.), (7., 0.), (-5., 7.)], x0 + 29., y + 32., BLANC);
                self.d.op = op;
            }
            self.pochette(&p.petite, 46., r(x0 + 64., y + 9., 46., 46.), 4.);
            let dx = 4. * s;
            let lt = if album { l * 0.5 - 76. } else { l - 250. };
            self.d.texte(&p.nom, r(x0 + 128. + dx, y + 8., lt, 27.), 18., 1, Al::G, if ici { self.accent } else { BLANC });
            self.d.texte(&duree(p.duree), r(x0 + l - 78., y, 58., 64.), 15.5, 0, Al::D, blanc(0.65));
            self.hit(b, z, if file { Act::PisteFile(i) } else { Act::Piste(i) });
            self.artistes(p, r(x0 + 128. + dx, y + 33., lt, 24.), 15.5, 0.65, z);
            if album { self.album(p, r(x0 + l * 0.5 + 76., y + 20., l * 0.5 - 212. - if date { 130. } else { 0. }, 24.), 15.5, 0.65, z); }
            if date { self.d.texte(&tri::depuis(&p.ajoute, ici_date), r(x0 + l - 250., y, 114., 64.), 15.5, 0, Al::G, blanc(0.65)); }
            if s > 0.02 && !file {
                self.d.op = op * s;
                self.bouton(0xE710, x0 + l - 104., y + 32., 15., Act::Ajouter(p.clone()), 2000 + i, None, z);
            }
        }
        self.d.op = 1.;
        let n = v.len();
        if file { self.file = v } else { self.pistes = v }
        n as f32 * 68.
    }

    fn titre_section(&mut self, t: &str, z: R, y: f32) { self.d.texte(t, r(z.x + 36., y, z.l - 200., 40.), 29., 1, Al::G, BLANC); }
    fn grand_titre(&mut self, t: &str, z: R, y: f32) {
        let dy = self.entre(0);
        self.d.texte(t, r(z.x + 36., y + 24. + dy, z.l - 72., 56.), 42., 2, Al::G, BLANC);
        self.d.op = 1.;
    }

    /// Dessine la page en cours et rend sa hauteur.
    fn contenu(&mut self, z: R) -> f32 {
        let haut = z.y - self.def[1];
        let vue = self.vue.clone();
        let mut y = haut;
        match vue {
            Vue::Accueil => {
                let he = if cfg!(feature = "film") { 20 } else { unsafe { GetLocalTime() }.wHour };
                let t = if he < 5 { "Good night" } else if he < 12 { "Good morning" } else if he < 18 { "Good afternoon" } else { "Good evening" };
                self.grand_titre(t, z, y);
                y += 106.;
                let col = if z.l > 900. { 3 } else { 2 };
                let lt = (z.l - 72. - 22. * (col - 1) as f32) / col as f32;
                let v: Vec<Carte> = self.tops.iter().take(6).cloned().collect();
                for (i, c) in v.iter().enumerate() {
                    let dy = self.entre(i);
                    let b = r(z.x + 36. + (i % col) as f32 * (lt + 22.), y + (i / col) as f32 * 98. + dy, lt, 76.);
                    let s = self.survol(6, i, b.coupe(&z));
                    self.d.boite(b, 6., blanc(0.08 + 0.10 * s));
                    self.pochette(&c.petite, 76., r(b.x, b.y, 76., 76.), 6.);
                    self.d.boite(r(b.x + 76., b.y + b.h - 2., (b.l - 82.) * s, 2.), 0., self.accent);
                    self.d.texte(&c.nom, r(b.x + 98. + 4. * s, b.y, lt - 112., 76.), 21., 2, Al::G, BLANC);
                    self.hit(b, z, Act::Carte(c.clone()));
                }
                self.d.op = 1.;
                y += v.len().div_ceil(col) as f32 * 98. + 24.;
                if self.recents.is_empty() {
                    if self.chargement { self.d.texte("Loading your music...", r(z.x, y + 60., z.l, 40.), 18., 0, Al::C, blanc(0.7)); }
                } else {
                    self.titre_section("Made For You", z, y);
                    let ba = r(z.x + z.l - 120., y + 6., 84., 30.);
                    let s = self.survol(22, 6, ba);
                    self.d.texte("Show all", ba, 15.5, 1, Al::D, blanc(0.7 + 0.3 * s));
                    self.hit(ba, z, Act::Grille(3));
                    let n = (((z.l - 48.) / 222.).floor().max(2.)) as usize;
                    let v: Vec<Carte> = self.recents.iter().take(n * 2).cloned().collect();
                    y += 62.;
                    y += self.cartes(&v, z, y);
                }
            }
            Vue::Dossier(id) => y += self.page_dossier(&id, z, y),
            Vue::Grille(g) => {
                let (t, v) = match g { 0 => ("Playlists", self.playlists.clone()), 1 => ("Artists", self.suivis.clone()), 2 => ("Albums", self.albums.clone()), _ => ("Made For You", self.recents.clone()) };
                self.grand_titre(t, z, y);
                y += 106.;
                y += self.cartes(&v, z, y);
            }
            Vue::File | Vue::Lecture => {
                self.grand_titre("Queue", z, y);
                y += 106.;
                if self.file.is_empty() { self.d.texte("Nothing up next", r(z.x, y + 40., z.l, 40.), 18., 0, Al::C, blanc(0.7)); }
                y += self.lignes(true, z, y);
            }
            Vue::Recherche => {
                y += 24.;
                if self.pistes.is_empty() && self.cartes.is_empty() {
                    let t = if self.q.trim().is_empty() { "What do you want to play?" } else if !self.fini { "Searching..." } else if self.q.trim() == self.cherche { "No results" } else { "" }; // on tape encore : rien à annoncer
                    self.d.texte(t, r(z.x, y + z.h * 0.35, z.l, 44.), 26., 1, Al::C, blanc(0.8 * if t.starts_with('S') { self.patience() } else { 1. }));
                } else {
                    self.titre_section("Songs", z, y);
                    y += 60.;
                    y += self.lignes(false, z, y) + 30.;
                    let v = self.cartes.clone();
                    if !v.is_empty() { self.titre_section("Artists, albums and playlists", z, y); y += 62.; y += self.cartes(&v, z, y); }
                }
            }
            Vue::Page(c) => {
                let dy = self.entre(0);
                // En attendant la grande pochette, la petite de la colonne de gauche est déjà là.
                if let Some(Etat::Pret(b, ..)) = self.images.get(&(c.petite.clone(), (54. * self.z).round() as u32)) { self.dessous = Some(b.clone()); }
                self.vignette(&c, 190., grossir(r(z.x + 36., y + 28., 190., 190.), 0.94 + 0.06 * self.d.op), true);
                let (x, lt) = (z.x + 258., z.l - 294.);
                self.d.texte(&c.nom, r(x, y + 38. + dy, lt, 66.), 48., 2, Al::G, BLANC);
                let s = if self.total > 0 { format!("{} . {} songs", c.sous.split(" . ").next().unwrap_or(""), self.total) } else { c.sous.clone() };
                let br = r(x, y + 104. + dy, lt, 28.);
                match self.pistes.first().filter(|p| c.genre == Genre::Album && !p.qui.is_empty()).cloned() {
                    Some(mut p) => {
                        p.qui.truncate(1);
                        let s = format!("Album . {} songs . ", self.total);
                        let l = self.d.largeur(&s, 18., 0);
                        self.d.texte(&s, br, 18., 0, Al::G, blanc(0.75));
                        self.artistes(&p, r(x + l, br.y, lt - l, br.h), 18., 0.95, z);
                    }
                    None => self.d.texte(&s, br, 18., 0, Al::G, blanc(0.75)),
                }
                {
                    let on = self.l.joue && self.page_joue(&c.uri);
                    self.bouton_lecture(x + 27., y + 184. + dy, 27., 50, on, Act::JouerCarte(c.clone()), z);
                    self.d.texte(if on { "Pause" } else { "Play" }, r(x + 70., y + 166. + dy, 100., 36.), 19., 1, Al::G, BLANC);
                }
                self.dessous = None;
                if matches!(c.genre, Genre::Playlist | Genre::Aimes) && !self.pistes.is_empty() {
                    // Fenêtre étroite : les choix passent sous la pochette.
                    let large = lt > 520.;
                    self.choix_tri(c.genre == Genre::Aimes, if large { z.x + z.l - 48. } else { z.x + 36. }, y + if large { 165. + dy } else { 234. + dy }, large, z);
                    if !large { y += 36.; }
                }
                self.d.op = 1.;
                y += 250.;
                if c.genre == Genre::Artiste {
                    if !self.pistes.is_empty() {
                        self.titre_section("Songs", z, y);
                        y += 58.;
                        y += self.lignes(false, z, y) + 34.;
                    }
                    if !self.cartes.is_empty() { self.titre_section("Albums and singles", z, y); }
                    y += 62.;
                    let v = self.cartes.clone();
                    y += self.cartes(&v, z, y);
                } else if self.pistes.is_empty() || (!self.fini && self.mode() != 0) { // trié : on attend tous les titres plutôt que de les voir sauter
                    let t = if self.fini { "Spotify does not share the songs of this playlist, but Play works" } else { "Loading..." };
                    self.d.texte(t, r(z.x, y + 30., z.l, 40.), 17., 0, Al::C, blanc(0.7 * self.patience()));
                } else { y += self.lignes(false, z, y); }
            }
        }
        y - haut + 20.
    }

    /// Le morceau en grand. La pochette recule un peu quand la musique est en pause.
    fn en_grand(&mut self, z: R) -> f32 {
        let Some(p) = self.l.piste.clone() else {
            self.d.texte("Nothing playing", r(z.x, z.y + z.h * 0.4, z.l, 44.), 26., 1, Al::C, blanc(0.8));
            return 0.;
        };
        let c = (z.h - 72.).min(z.l * 0.44).min(520.).max(120.);
        let dy = self.entre(0);
        let k = self.a(22, 7, if self.l.joue { 1. } else { 0.93 }, z);
        let n = doux(self.change.elapsed().as_millis() as f32 / 480.);
        let b = r(z.x + 40., z.y + (z.h - c) / 2., c, c);
        let op = self.d.op;
        if n < 1. { if let Some(a) = self.avant.clone() { self.d.op = op * (1. - n); self.pochette(&a.grande, c, grossir(r(b.x - self.sens * n * 60., b.y, c, c), k), 8.); } }
        self.d.op = op * n;
        self.pochette(&p.grande, c, grossir(r(b.x + self.sens * (1. - n) * 60., b.y, c, c), k * (0.96 + 0.04 * op)), 8.);
        let (x, l) = (b.x + c + 52., z.l - c - 132.);
        let y = b.y + (c * 0.5 - 150.).max(0.) + dy + (1. - n) * 14.;
        self.d.texte("Now playing", r(x, y, l, 26.), 16., 1, Al::G, self.accent);
        // Un titre long rapetisse plutôt que d'être coupé.
        let t = [48., 42., 36., 31., 27.].into_iter().find(|&t| self.d.largeur(&p.nom, t, 2) <= l).unwrap_or(27.);
        self.d.texte(&p.nom, r(x, y + 26., l, 64.), t, 2, Al::G, BLANC);
        self.artistes(&p, r(x, y + 90., l, 34.), 22., 0.85, z);
        self.album(&p, r(x, y + 122., l, 28.), 17., 0.62, z);
        self.d.op = op;
        let v: Vec<Piste> = self.file.iter().take(3).cloned().collect();
        if !v.is_empty() && y + 390. < z.y + z.h + 60. {
            self.d.texte("Up next", r(x, y + 176., l, 28.), 17., 1, Al::G, blanc(0.75));
            for (i, q) in v.iter().enumerate() {
                let yy = y + 208. + i as f32 * 56.;
                let b = r(x - 8., yy, l + 8., 54.);
                let s = self.survol(7, i, b);
                self.d.boite(b, 7., blanc(0.12 * s));
                self.pochette(&q.petite, 40., r(x, yy + 7., 40., 40.), 4.);
                self.d.texte(&q.nom, r(x + 52., yy + 5., l - 60., 25.), 16.5, 1, Al::G, BLANC);
                self.d.texte(&q.artistes, r(x + 52., yy + 27., l - 60., 22.), 14.5, 0, Al::G, blanc(0.62));
                self.hit(b, z, Act::PisteFile(i));
            }
        }
        0.
    }

    /// Titre et pochette du morceau : l'ancien sort d'un côté pendant que le nouveau entre de l'autre.
    fn morceau(&mut self, b: R, cote: f32, taille: f32, liens: bool) {
        let n = doux(self.change.elapsed().as_millis() as f32 / 420.);
        let x = b.x + cote + 14.;
        let l = b.l - cote - 14.;
        let cy = b.y + b.h / 2.;
        let bi = r(b.x, cy - cote / 2., cote, cote);
        self.d.clip(r(b.x - 6., b.y, b.l + 6., b.h));
        for (p, op, dx) in [(self.avant.clone(), 1. - n, -n * 26.), (self.l.piste.clone(), n, (1. - n) * 26.)] {
            let Some(p) = p else { continue };
            if op < 0.01 { continue; }
            self.d.op = op;
            self.pochette(&p.petite, cote, bi, 5.);
            self.d.texte(&p.nom, r(x + dx * self.sens, cy - taille * 1.45, l, taille * 1.5), taille, 2, Al::G, BLANC);
            let ba = r(x + dx * self.sens, cy + taille * 0.08, l, taille * 1.35);
            if liens { self.artistes(&p, ba, taille * 0.86, 0.72, b); } else { self.d.texte(&p.artistes, ba, taille * 0.86, 0, Al::G, blanc(0.72)); }
        }
        self.d.op = 1.;
        self.d.declip();
        if self.l.piste.is_none() {
            let t = match self.l.connecte { None => "Starting...", Some(false) => "Pick \"Fate On\" in Spotify", _ => "Nothing playing" };
            self.d.texte(t, r(b.x + 6., b.y, b.l, b.h), taille, 1, Al::G, blanc(0.85));
        }
    }

    /// La progression, dessinée par la musique : corde, forme d'onde ou simple ligne.
    fn onde(&mut self, b: R, tout: R) {
        let d = self.l.piste.as_ref().map(|p| p.duree).unwrap_or(0);
        let f = if d > 0 { self.position() as f32 / d as f32 } else { 0. };
        let zone = r(b.x - 8., b.y - 4., b.l + 16., b.h + 8.);
        let tire = matches!(self.glisse, Some((Prise::Avance, ..)));
        let s = self.a(23, 1, (tire || self.sur(&zone)) as u8 as f32, zone);
        let corde = self.a(23, 2, (self.style == 0) as u8 as f32, zone);
        let barres = self.a(23, 3, (self.style == 1) as u8 as f32, zone);
        self.corde_zone = r(b.x, b.y, b.l, b.h);
        let niv = if self.l.joue { onde::niveau() } else { 0. };
        let (cy, xf) = (b.y + b.h / 2., b.x + b.l * f);
        let ac = self.accent;
        if barres > 0.01 {
            self.d.op = barres;
            let v = onde::dessin();
            let mx = v.iter().copied().max().unwrap_or(1).max(60) as f32;
            let n = (b.l / 4.2).floor().max(1.) as usize;
            for i in 0..n {
                let (g, h) = (i * onde::N / n, ((i + 1) * onde::N / n).max(i * onde::N / n + 1));
                let m = v[g..h.min(onde::N)].iter().copied().max().unwrap_or(0) as f32 / mx;
                let x = b.x + i as f32 * b.l / n as f32;
                // Ce qui entoure la tête de lecture bat avec le son.
                let pres = (1. - (x - xf).abs() / 26.).max(0.);
                let hh = (3. + (b.h - 4.) * m.powf(1.7) * (0.82 + 0.18 * s) + pres * niv * 9.).min(b.h);
                let k = ((xf - x) / 4.2).clamp(0., 1.);
                self.d.boite(r(x, cy - hh / 2., 2.5, hh), 1.2, melc(blanc(0.30), ac, k));
            }
        }
        if barres < 0.99 {
            self.d.op = 1. - barres;
            // Au-delà de quelques pixels, la hauteur est tassée : la corde reste dans sa bande.
            let h = |x: f32| { let v = self.corde.hauteur(x) * corde; 5. * (v / 5.).tanh() };
            let n = corde::N;
            let pt = |x: f32| (b.x + b.l * x, cy + h(x));
            let mut lu = vec![];
            let mut reste = vec![pt(f)];
            for i in 0..n {
                let x = i as f32 / (n - 1) as f32;
                if x < f { lu.push(pt(x)); } else { reste.push(pt(x)); }
            }
            lu.push(pt(f));
            let yt = cy + h(f);
            if reste.len() > 1 { self.d.trace(&reste, 1.5, blanc(0.36)); }
            if lu.len() > 1 { self.d.trace(&lu, 1.9 + 0.5 * s, ac); }
            self.d.op = 1.;
            self.d.rond(xf, yt, 3.6 + 2. * s, BLANC);
        } else { self.d.op = 1.; self.d.boite(r(xf - 1., b.y - 1., 2., b.h + 2.), 1., blanc(s)); }
        self.d.op = 1.;
        self.hit(r(b.x, b.y - 4., b.l, b.h + 8.), tout, Act::Prise(Prise::Avance));
    }

    fn commandes(&mut self, x: f32, y: f32, k: f32, ray: f32, tout: R) {
        // Halo qui bat avec la musique.
        let n = if self.l.joue { onde::niveau() } else { 0. };
        self.d.rond(x, y, ray + 2. + 7. * n, alpha(self.accent, 0.28 * n));
        let j = self.l.joue && self.l.actif;
        self.bouton_lecture(x, y, ray, 60, j, Act::Lecture, tout);
        self.bouton(0xE892, x - 52. * k, y, 19., Act::Precedent, 61, None, tout);
        self.bouton(0xE893, x + 52. * k, y, 19., Act::Suivant, 62, None, tout);
    }

    fn barre(&mut self, b: R, tout: R) {
        let ac = self.accent;
        let lc = (b.l * 0.42).clamp(280., 640.);
        let xc = b.x + (b.l - lc) / 2.;
        let lm = xc - b.x - 90.;
        let bm = r(b.x + 24., b.y + 12., lm, b.h - 24.);
        let s = self.survol(23, 9, bm);
        self.d.boite(r(bm.x - 7., bm.y, bm.l + 7., bm.h), 7., blanc(0.08 * s));
        self.hit(bm, tout, Act::VueLecture);
        self.morceau(bm, 70., 18.5, true);
        let (x, y) = (b.x + b.l / 2., b.y + 38.);
        self.commandes(x, y, 1., 21., tout);
        let rep = self.l.repete.clone();
        self.bouton(0xE8B1, x - 108., y, 17., Act::Aleatoire, 63, self.l.aleatoire.then_some(ac), tout);
        self.bouton(if rep == "track" { 0xE8ED } else { 0xE8EE }, x + 108., y, 17., Act::Repeter, 64, (rep != "off").then_some(ac), tout);
        let bo = r(xc, b.y + 70., lc, 26.);
        self.onde(bo, tout);
        self.onde_zone = r(xc - 62., bo.y - 4., lc + 124., bo.h + 8.);
        self.halo_zone = r(x - 32., y - 32., 64., 64.);
        let pos = self.position();
        let d = self.l.piste.as_ref().map(|p| p.duree).unwrap_or(0);
        self.d.texte(&duree(pos), r(xc - 60., bo.y, 48., 28.), 14., 1, Al::D, blanc(0.85));
        self.d.texte(&duree(d), r(xc + lc + 12., bo.y, 48., 28.), 14., 1, Al::G, blanc(0.6));
        // À droite : volume, file d'attente, style de la barre.
        let y = b.y + b.h / 2.;
        let xd = b.x + b.l - 30.;
        let lv = (b.x + b.l - (xc + lc) - 306.).clamp(40., 120.);
        let v = self.l.volume as f32 / 100.;
        let bv = r(xd - lv, y - 2., lv, 4.);
        let hv = r(bv.x - 4., y - 13., lv + 8., 26.);
        let s = self.a(23, 8, (matches!(self.glisse, Some((Prise::Volume, ..))) || self.sur(&hv)) as u8 as f32, grandir(hv));
        let h = 3. + 2. * s;
        self.d.boite(r(bv.x, y - h / 2., lv, h), h / 2., blanc(0.3));
        self.d.boite(r(bv.x, y - h / 2., lv * v, h), h / 2., melc(BLANC, ac, s));
        self.d.rond(bv.x + lv * v, y, 6. * s, BLANC);
        self.hits.push((r(bv.x, y - 13., lv, 26.), Act::Prise(Prise::Volume)));
        let x = bv.x - 26.;
        self.bouton(match self.l.volume { 0 => 0xE74F, 1..=33 => 0xE993, 34..=66 => 0xE994, _ => 0xE767 }, x, y, 16., Act::Muet, 65, None, tout);
        let on = matches!(self.vue, Vue::File);
        self.bouton(0xE8FD, x - 44., y, 16., Act::File, 66, on.then_some(ac), tout);
        self.bouton(0xE9D9, x - 88., y, 16., Act::Style, 67, None, tout);
        if let Some(p) = self.l.piste.clone() { self.bouton(0xE710, x - 132., y, 16., Act::Ajouter(p), 68, None, tout); }
    }

    /// Fenêtre réduite : seulement la pochette, le titre, les commandes et l'onde.
    fn petit(&mut self, tout: R) {
        let (w, h) = (tout.l, tout.h);
        let b = r(12., 10., w - 24. - if h < 170. { 100. } else { 0. }, 58.);
        self.morceau(b, 54., 17., false);
        self.hit(r(12., 10., 54., 58.), tout, Act::Mini);
        let y = h - 32.;
        self.commandes(86., y, 0.86, 18., tout);
        let l = w - 160. - 66.;
        let bo = r(160., y - 13., l, 26.);
        self.onde(bo, tout);
        let pos = self.position();
        self.d.texte(&duree(pos), r(w - 60., y - 13., 48., 26.), 14., 1, Al::D, blanc(0.85));
        self.onde_zone = r(120., y - 17., w - 120., 34.);
        self.halo_zone = r(54., y - 32., 64., 64.);
    }
}

fn grandir(b: R) -> R { r(b.x - 4., b.y - 4., b.l + 8., b.h + 8.) }

fn presse_papiers(h: HWND) -> String {
    unsafe {
        if OpenClipboard(h).is_err() { return String::new(); }
        let mut s = String::new();
        if let Ok(d) = GetClipboardData(13) {
            let p = GlobalLock(HGLOBAL(d.0)) as *const u16;
            if !p.is_null() {
                let mut n = 0;
                while *p.add(n) != 0 && n < 400 { n += 1; }
                s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                let _ = GlobalUnlock(HGLOBAL(d.0));
            }
        }
        let _ = CloseClipboard();
        s
    }
}
