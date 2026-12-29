//! La vidéo de présentation : la vraie interface, pilotée par un scénario et rendue image par image, sans rien montrer à l'écran.
//! Musique, artistes et pochettes sont inventés. Variables : FILM_POCHETTES, FILM_FOND, FILM_FFMPEG, FILM_SORTIE,
//! et FILM_CHAQUE (secondes) pour n'écrire que quelques images à vérifier.
use super::*;
use crate::dossiers::Dossier;
use crate::image::Pixels;
use crate::temps;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};

const LV: f32 = 1920.;
const HV: f32 = 1080.;
const DT: f64 = 1. / 60.;
const GRANDE: (f32, f32) = (1360., 820.); // fenêtre, en unités de l'interface
const PETITE: (f32, f32) = (430., 128.);

const ARTISTES: [&str; 9] = ["Velmora", "Ilse Carrow", "Kaito Marsh", "Nordhavn Echo", "Odalys Rime", "Thornwick", "Wren Halloway", "Lune Abri", "Sable Quarry"];
const VISAGES: [u8; 9] = [11, 10, 18, 0, 6, 12, 7, 9, 5];
/// Album, artiste, pochette, titres.
const ALBUMS: [(&str, usize, u8, [&str; 4]); 18] = [
    ("Pale Summit", 3, 0, ["First Light, Last Snow", "Pale Summit", "Breath on Glass", "North of Here"]),
    ("Slow Horizon", 0, 1, ["Slow Horizon", "Amber Tide", "Half a Goodbye", "Shoreline Static"]),
    ("Soft Voltage", 2, 2, ["Soft Voltage", "Neon Lullaby", "Blue Hour Signal", "Afterimage"]),
    ("Windows at 2 AM", 2, 4, ["Windows at 2 AM", "Elevator Dreams", "Last Train Out", "Vacant Lots"]),
    ("Dune Letters", 8, 5, ["Dune Letters", "Red Dust Waltz", "Caravan Sleep", "Salt and Copper"]),
    ("Orbit Kitchen", 4, 6, ["Orbit Kitchen", "Tangerine Clock", "Two Left Feet", "Sugar Moon"]),
    ("Rain Check", 6, 7, ["Rain Check", "Umbrella Season", "Grey Is a Colour", "Puddle Maps"]),
    ("Quiet Altitude", 3, 8, ["Quiet Altitude", "Cloud Shepherd", "Thin Air", "Morning Ridge"]),
    ("Moonwater", 7, 9, ["Moonwater", "Silver Undertow", "Nightswim", "Lighthouse Hours"]),
    ("Peach Weather", 1, 10, ["Peach Weather", "Linen Sundays", "Honeylight", "Barefoot Radio"]),
    ("Concentric", 0, 11, ["Concentric", "Velvet Machine", "Magenta Room", "Ultraviolet Hush"]),
    ("Fern Cathedral", 5, 12, ["Fern Cathedral", "Moss and Marrow", "Owl Service", "Under the Canopy"]),
    ("Violet Drift", 7, 13, ["Violet Drift", "Sleepwalk Sand", "Dusk Engine", "Low Tide Heart"]),
    ("Rooftop Weather", 0, 15, ["Rooftop Weather", "City of Small Lights", "Taxi Constellation", "Midnight Arcade"]),
    ("Aurora Draft", 5, 16, ["Aurora Draft", "Green Static", "Signal Fires", "Northbound"]),
    ("Morning, Softly", 1, 17, ["Morning, Softly", "Kettle Song", "Rose Horizon", "Unhurried"]),
    ("Neon Rain", 2, 18, ["Neon Rain", "Wet Asphalt", "Hotel Aquarium", "Slow Zoom"]),
    ("Paper Lagoon", 4, 19, ["Paper Lagoon", "Tidepool Disco", "Lemon Eclipse", "Float On By"]),
];
/// Playlist, pochette, albums où elle puise.
const LISTES: [(&str, u8, [usize; 6]); 8] = [
    ("Night drive", 15, [13, 3, 16, 10, 2, 8]), ("Slow mornings", 17, [15, 9, 7, 0, 17, 6]), ("Rainy days", 7, [6, 16, 8, 12, 3, 7]),
    ("Deep focus", 8, [7, 0, 11, 14, 12, 8]), ("Long way home", 5, [4, 1, 9, 13, 5, 0]), ("Golden hour", 1, [1, 4, 9, 15, 5, 17]),
    ("Kitchen dancing", 6, [5, 17, 2, 10, 16, 9]), ("Under the stars", 0, [0, 8, 12, 14, 11, 13]),
];

fn pochette(c: u8) -> String { format!("c{c:02}") }
fn piste(a: usize, t: usize) -> Piste {
    let (album, q, c, titres) = ALBUMS[a];
    Piste {
        uri: format!("spotify:track:{a}x{t}"), nom: titres[t].into(), artistes: ARTISTES[q].into(), qui: vec![(format!("spotify:artist:{q}"), ARTISTES[q].into())],
        album: album.into(), lien_album: format!("spotify:album:{a}"), duree: 158_000 + ((a * 37 + t * 53) % 110) as u64 * 1000, petite: pochette(c), grande: pochette(c), ..Default::default()
    }
}
fn carte(genre: Genre, uri: String, nom: &str, sous: String, c: u8) -> Carte { Carte { genre, uri, nom: nom.into(), sous, petite: pochette(c), grande: pochette(c) } }
fn liste(i: usize) -> Carte { carte(Genre::Playlist, format!("spotify:playlist:{i}"), LISTES[i].0, "Playlist . 24 songs".into(), LISTES[i].1) }
fn album(i: usize) -> Carte { carte(Genre::Album, format!("spotify:album:{i}"), ALBUMS[i].0, format!("Album . {}", ARTISTES[ALBUMS[i].1]), ALBUMS[i].2) }
fn artiste(i: usize, c: u8) -> Carte { carte(Genre::Artiste, format!("spotify:artist:{i}"), ARTISTES[i], "Artist".into(), c) }
fn titres(uri: &str) -> Vec<Piste> {
    let n: usize = uri.rsplit(':').next().and_then(|n| n.parse().ok()).unwrap_or(0);
    if uri.contains(":playlist:") { (0..24).map(|k| piste(LISTES[n].2[k % 6], (k / 6 + k) % 4)).collect() }
    else if uri.contains(":album:") { (0..4).map(|t| piste(n, t)).collect() }
    else { (0..18).filter(|&a| ALBUMS[a].1 == n).flat_map(|a| (0..3).map(move |t| piste(a, t))).take(5).collect() }
}
fn pour_soloist(p: &Piste) -> Value {
    json!({"uri": p.uri, "decorations": {
        "identity": {"name": p.nom}, "visual_identity": {"cover": [{"size": "small", "url": p.petite}, {"size": "large", "url": p.grande}]},
        "creators": [{"entity": {"uri": p.qui[0].0, "decorations": {"identity": {"name": p.qui[0].1}}}}],
        "parent": {"entity": {"uri": p.lien_album, "decorations": {"identity": {"name": p.album}}}}, "playback": {"duration_ms": p.duree}}})
}

/// Une valeur qui va doucement de `a` à `b`.
#[derive(Clone, Copy)]
struct Va { a: f32, b: f32, t0: f64, d: f64 }
impl Va {
    fn fixe(v: f32) -> Self { Va { a: v, b: v, t0: 0., d: 1. } }
    fn val(&self, t: f64) -> f32 { let k = ((t - self.t0) / self.d).clamp(0., 1.) as f32; mel(self.a, self.b, k * k * k * (k * (k * 6. - 15.) + 10.)) }
    fn vers(&mut self, t: f64, b: f32, d: f64) { *self = Va { a: self.val(t), b, t0: t, d: d.max(DT) }; }
}

struct Film {
    app: App,
    api: Receiver<Dem>, sol: Receiver<Value>, img: Receiver<(String, u32)>,
    attente: Vec<(f64, Evt)>,
    lot: Vec<Piste>, rang: usize,
    n: u64, t: f64,
    d: Dessin, dc: HDC, bits: *mut u8,
    fond: ID2D1Bitmap, flou: ID2D1Bitmap, ombre: Option<ID2D1Bitmap>,
    grains: Grains, net: Option<ID2D1Bitmap>,
    cur: (f32, f32), cur_vu: Va, clic: f64, avis: f64,
    cam: [Va; 3], fen: Va, taille: (f32, f32), ech: f32, place: (f32, f32),
    legende: (String, Va), carton: u8, carton_t: f64, carton_op: Va, sombre: Va, noir: Va,
    sortie: Option<Child>, dossier: PathBuf, chaque: Option<f64>, prochaine: f64,
}

fn env(n: &str) -> PathBuf { std::env::var_os(n).map(PathBuf::from).unwrap_or_default() }

fn ombre(d: &Dessin, l: f32, h: f32) -> Option<ID2D1Bitmap> {
    let (m, l, h) = (16usize, (l / 8.) as usize, (h / 8.) as usize);
    let (w, t) = (l + 2 * m, h + 2 * m);
    let mut a = vec![0f32; w * t * 4];
    for y in m..m + h { for x in m..m + l { a[(y * w + x) * 4 + 3] = 255.; } }
    for _ in 0..3 { a = image::flou(&a, w, t, 4, w * 4, 4); a = image::flou(&a, t, w, w * 4, 4, 4); }
    d.bitmap_brut(w as u32, t as u32, &a.iter().map(|v| *v as u8).collect::<Vec<_>>())
}

impl Film {
    fn nouveau(mut app: App) -> Option<Self> {
        let (tx_api, api) = channel();
        let (tx_sol, sol) = channel();
        let (tx_img, img) = channel();
        app.tx_api = tx_api.clone(); app.tx_jeu = tx_api; app.tx_sol = tx_sol; app.tx_img = tx_img;
        let d = Dessin::nouveau().ok()?;
        let o = std::fs::read(env("FILM_FOND")).ok()?;
        let fond = d.bitmap(&image::rectangle(&o, 2496, 1404)?)?;
        let p = image::rectangle(&o, 384, 216)?;
        let mut a: Vec<f32> = p.d.iter().map(|&v| v as f32).collect();
        for _ in 0..3 { a = image::flou(&a, 384, 216, 4, 384 * 4, 6); a = image::flou(&a, 216, 384, 384 * 4, 4, 6); }
        let flou = d.bitmap(&Pixels { l: 384, h: 216, d: a.iter().map(|v| *v as u8).collect() })?;
        let (dc, bits) = unsafe {
            let dc = CreateCompatibleDC(None);
            let i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: LV as i32, biHeight: -HV as i32, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let mut b = std::ptr::null_mut();
            SelectObject(dc, CreateDIBSection(dc, &i, DIB_RGB_COLORS, &mut b, None, 0).ok()?);
            (dc, b as *mut u8)
        };
        let net = image::interne(crate::logo(230), 230).and_then(|p| d.bitmap(&p));
        let mut f = Film {
            app, api, sol, img, attente: vec![], lot: vec![], rang: 0, n: 0, t: 0., d, dc, bits, fond, flou, ombre: None, grains: Grains::nouveau(52), net,
            cur: (620., 420.), cur_vu: Va::fixe(0.), clic: -9., avis: 0., cam: [Va::fixe(LV / 2.), Va::fixe(HV / 2.), Va::fixe(1.)], fen: Va::fixe(0.),
            taille: GRANDE, ech: 1.12, place: (0., 0.), legende: (String::new(), Va::fixe(0.)), carton: 0, carton_t: 0., carton_op: Va::fixe(0.), sombre: Va::fixe(0.), noir: Va::fixe(1.),
            sortie: None, dossier: env("FILM_SORTIE"), chaque: std::env::var("FILM_CHAQUE").ok().and_then(|v| v.parse().ok()), prochaine: 0.,
        };
        if f.chaque.is_none() {
            f.sortie = Command::new(env("FILM_FFMPEG"))
                .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", "1920x1080", "-r", "60", "-i", "-", "-an", "-c:v", "libx264", "-preset", "medium", "-crf", "19", "-pix_fmt", "yuv420p", "-movflags", "+faststart"])
                .arg(f.dossier.join("fate-on.mp4")).stdin(Stdio::piped()).spawn().ok();
            f.sortie.as_ref()?;
        }
        f.installer();
        Some(f)
    }
    /// Une bibliothèque imaginaire, déjà chargée, et un titre en pause.
    fn installer(&mut self) {
        let a = &mut self.app;
        a.couleurs = false; a.style = 0; a.signe = true; a.visible = true; a.lat = 350.;
        a.l.connecte = Some(true); a.l.volume = 62;
        a.rang = Rangement { tri: 2, tris: Default::default(), ordre: ["spotify:playlist:0", "dossier:1", "spotify:playlist:1", "spotify:playlist:2", "spotify:playlist:3", "spotify:playlist:4"].map(String::from).to_vec(),
            dossiers: vec![Dossier { id: "dossier:1".into(), nom: "Weekend".into(), dedans: [5, 6, 7].map(|i| format!("spotify:playlist:{i}")).to_vec() }] };
        self.fenetre(GRANDE, 1.12, 1.7, (LV / 2., 507.));
        let mut playlists = vec![carte(Genre::Aimes, "spotify:user:me:collection".into(), "Liked Songs", "Playlist . 412 songs".into(), 0)];
        playlists.extend((0..8).map(liste));
        self.app.evenement(Evt::Bibliotheque {
            miennes: playlists.iter().map(|c| c.uri.clone()).collect(), playlists,
            suivis: (0..9).map(|i| artiste(i, VISAGES[i])).collect(), albums: (0..18).map(album).collect(),
            tops: [0, 7, 3, 2, 1, 6].map(|i| artiste(i, VISAGES[i])).to_vec(),
            recents: vec![album(1), album(8), liste(7), album(12), album(17), album(4), liste(5), album(0)],
        });
        self.lot = titres("spotify:playlist:1");
        self.jouer(0, "", false, 47_000.);
    }
    fn fenetre(&mut self, taille: (f32, f32), ech: f32, z: f32, centre: (f32, f32)) {
        self.taille = taille;
        self.ech = ech;
        self.place = (centre.0 - taille.0 * ech / 2., centre.1 - taille.1 * ech / 2.);
        self.app.z = z;
        self.app.images.clear();
        self.app.anims.clear();
        self.app.taille((taille.0 * z) as i32, (taille.1 * z) as i32);
        self.ombre = ombre(&self.d, taille.0 * ech, taille.1 * ech);
    }
    fn jouer(&mut self, i: usize, contexte: &str, joue: bool, ms: f64) {
        self.rang = i;
        let Some(p) = self.lot.get(i) else { return };
        self.app.soloist(json!({"is_active": true, "status": if joue { "playing" } else { "paused" }, "context": {"uri": contexte}, "item": pour_soloist(p), "position": {"position_ms": ms, "speed": 1.}}));
        let suite: Vec<Value> = self.lot.iter().skip(i + 1).take(12).map(|p| json!({"item": pour_soloist(p)})).collect();
        self.app.soloist(json!({"type": "queue_changed", "upcoming": suite}));
    }

    /// Joue le rôle de Spotify : bibliothèque, lecteur et pochettes.
    fn repondre(&mut self) {
        let t = self.t;
        while let Ok(q) = self.api.try_recv() {
            match q {
                Dem::Ouvrir(c, page) => {
                    let v = titres(&c.uri);
                    self.attente.push((t + 0.10, Evt::Pistes { page, total: v.len(), pistes: v, fini: true }));
                    if c.genre == Genre::Artiste {
                        let n: usize = c.id().parse().unwrap_or(0);
                        self.attente.push((t + 0.06, Evt::Entete { page, carte: artiste(n, VISAGES[n]) }));
                        self.attente.push((t + 0.14, Evt::Cartes { page, cartes: (0..18).filter(|&a| ALBUMS[a].1 == n).map(album).collect() }));
                    }
                }
                Dem::Dossier(v, page) => { let n = v.len(); for (i, c) in v.iter().enumerate() { let p = titres(&c.uri); self.attente.push((t + 0.12 + 0.1 * i as f64, Evt::Pistes { page, total: 24 * n, pistes: p, fini: i + 1 == n })); } }
                Dem::Chercher(q, page) => {
                    let q = plier(&q);
                    let a: Vec<usize> = (0..18).filter(|&a| plier(ARTISTES[ALBUMS[a].1]).contains(&q)).collect();
                    let mut v: Vec<Piste> = a.iter().flat_map(|&a| (0..2).map(move |k| piste(a, k * 2))).collect();
                    v.truncate(4);
                    let mut cartes: Vec<Carte> = (0..9).filter(|&i| plier(ARTISTES[i]).contains(&q)).map(|i| artiste(i, VISAGES[i])).collect();
                    cartes.extend(a.iter().map(|&a| album(a)));
                    self.attente.push((t + 0.12, Evt::Pistes { page, total: v.len(), pistes: v, fini: false }));
                    self.attente.push((t + 0.13, Evt::Cartes { page, cartes }));
                }
                Dem::Jouer { contexte, uri, .. } => {
                    let c = contexte.unwrap_or_default();
                    self.lot = titres(&c);
                    let i = uri.and_then(|u| self.lot.iter().position(|p| p.uri == u)).unwrap_or(0);
                    self.jouer(i, &c, true, 0.);
                }
                Dem::Bibliotheque => {}
            }
        }
        while let Ok(v) = self.sol.try_recv() {
            match v["command"].as_str().unwrap_or("") {
                "play" => self.app.soloist(json!({"status": "playing", "position": {"position_ms": self.app.position(), "speed": 1.}})),
                "pause" => self.app.soloist(json!({"status": "paused", "position": {"position_ms": self.app.position(), "speed": 1.}})),
                "skip_next" => { let c = self.app.l.contexte.clone(); self.jouer(self.rang + 1, &c, true, 0.); }
                _ => {}
            }
        }
        while let Ok((u, taille)) = self.img.try_recv() {
            let Ok(o) = std::fs::read(env("FILM_POCHETTES").join(format!("{u}.jpg"))) else { continue };
            let e = if taille == 0 { image::interne(&o, image::FL as u32).map(|p| Evt::Ambiance(u, image::ambiance(p))) } else { Some(Evt::Image(u, taille, image::interne(&o, taille))) };
            if let Some(e) = e { self.attente.push((t + 0.03, e)); }
        }
        let mut k = 0;
        while k < self.attente.len() { if self.attente[k].0 <= t { let e = self.attente.remove(k).1; self.app.evenement(e); } else { k += 1; } }
    }

    /// Une image : le temps avance d'un soixantième de seconde.
    fn avancer(&mut self) {
        self.n += 1;
        self.t = self.n as f64 * DT;
        temps::regler(self.t);
        temps::geler(true);
        self.repondre();
        // Un son imaginaire, à 92 battements par minute.
        let b = self.t * 92. / 60. * 2.;
        let (i, k) = (b.floor() as u64, b.fract() as f32);
        let fort = [1., 0.35, 0.6, 0.45, 0.9, 0.3, 0.7, 0.55][(i % 8) as usize];
        let neuf = (((self.t - DT) * 92. / 60. * 2.).floor() as u64) != i;
        onde::simuler(0.25 + 0.65 * fort * (-k * 2.2).exp(), if neuf { fort } else { 0. });
        let a = &mut self.app;
        a.phase += DT as f32;
        a.vibrer(DT as f32);
        if a.reveil { a.mouvement(); }
        if a.flotte() { a.flotter(); }
        if a.champ != Champ::Aucun && self.n % 32 == 0 { a.caret = !a.caret; }
        if a.avis_vu { if self.avis == 0. { self.avis = self.t; } else if self.t - self.avis > 2.6 { a.avis_vu = false; self.avis = 0.; } }
        temps::geler(false);
        if self.fen.val(self.t) > 0. || self.fen.b > 0. { a.peindre(None); }
        let garder = match self.chaque { None => true, Some(c) => self.t >= self.prochaine && { self.prochaine = self.t + c; true } };
        if garder { self.composer(); self.ecrire(); }
    }
    fn ecrire(&mut self) {
        unsafe { let _ = GdiFlush(); }
        let o = unsafe { std::slice::from_raw_parts(self.bits, (LV * HV * 4.) as usize) };
        if let Some(f) = &mut self.sortie { let _ = f.stdin.as_mut().map(|s| s.write_all(o)); return; }
        let mut b = b"BM".to_vec();
        for v in [54 + o.len() as i32, 0, 54, 40, LV as i32, -HV as i32, 1 | 32 << 16, 0, o.len() as i32, 0, 0, 0, 0] { b.extend(v.to_le_bytes()); }
        b.extend_from_slice(o);
        let _ = std::fs::write(self.dossier.join(format!("i{:05.0}.bmp", self.t * 1000.)), b);
    }

    fn composer(&mut self) {
        let t = self.t;
        let [cx, cy, k] = self.cam.map(|v| v.val(t));
        let ecran = r(0., 0., LV, HV);
        let sc = |x: f32, y: f32| ((x - cx) * k + LV / 2., (y - cy) * k + HV / 2.);
        if self.d.debut(self.dc, RECT { left: 0, top: 0, right: LV as i32, bottom: HV as i32 }, 1.).is_err() { return; }
        // Le fond s'éloigne moins vite que la fenêtre.
        let kb = 1.03 + (k - 1.) * 0.30 + 0.012 * (t as f32 * 0.12).sin();
        let (lb, hb) = (LV * kb, HV * kb);
        let fb = r(((LV - lb) / 2. - (cx - LV / 2.) * 0.3).clamp(LV - lb, 0.), ((HV - hb) / 2. - (cy - HV / 2.) * 0.3).clamp(HV - hb, 0.), lb, hb);
        self.d.image(&self.fond, fb, ecran, 0., 1.);
        let so = self.sombre.val(t);
        self.d.boite(ecran, 0., (0.02, 0.025, 0.04, so));
        let v = self.fen.val(t);
        if v > 0.003 {
            let (x, y) = sc(self.place.0, self.place.1);
            let e = self.ech * k;
            let f = r(x, y, self.taille.0 * e, self.taille.1 * e);
            let f = grossir(f, 0.955 + 0.045 * v);
            let ray = 8. * e;
            if let Some(o) = &self.ombre { let m = 128. * k; let b = r(f.x - m, f.y - m + 26. * k, f.l + 2. * m, f.h + 2. * m); self.d.image(o, b, b, 0., 0.62 * v); }
            self.d.image(&self.flou, fb, f, ray, v);
            self.d.op = v;
            self.d.boite(f, ray, (0.07, 0.075, 0.09, 0.30));
            self.d.op = 1.;
            unsafe { let _ = GdiFlush(); }
            let a = &self.app;
            let p = unsafe { std::slice::from_raw_parts(a.bits, (a.px.0 * a.px.1 * 4) as usize) };
            if let Some(b) = self.d.bitmap_brut(a.px.0 as u32, a.px.1 as u32, p) { self.d.image(&b, f, f, ray, v); }
        }
        // Souris et onde du clic.
        let c = self.cur_vu.val(t) * v;
        if c > 0.01 {
            let (x, y) = sc(self.place.0 + self.cur.0 * self.ech, self.place.1 + self.cur.1 * self.ech);
            let q = ((t - self.clic) / 0.45) as f32;
            if (0. ..1.).contains(&q) { self.d.rond(x, y, (6. + 24. * doux(q)) * k.sqrt(), blanc(0.32 * (1. - q) * c)); }
            let s = 1.5 * k.sqrt() * if (0. ..0.3).contains(&q) { 0.9 } else { 1. };
            let p = [(0., 0.), (0., 17.), (4., 13.2), (6.9, 19.6), (9.4, 18.5), (6.7, 12.3), (12.2, 12.)].map(|(a, b): (f32, f32)| (a * s, b * s));
            self.d.op = c;
            self.d.forme(&p, x + 1.5, y + 3., (0., 0., 0., 0.35));
            self.d.forme(&p, x, y, BLANC);
            let mut l: Vec<_> = p.iter().map(|(a, b)| (a + x, b + y)).collect();
            l.push(l[0]);
            self.d.trace(&l, 1.6, (0.05, 0.05, 0.08, 1.));
            self.d.op = 1.;
        }
        // Légende, en bas.
        let l = self.legende.1.val(t);
        if l > 0.01 {
            self.d.op = l;
            self.d.degrade(r(0., HV - 250., LV, 250.), 0., (0.01, 0.015, 0.03, 0.), (0.01, 0.015, 0.03, 0.80));
            let b = r(0., HV - 92. + (1. - l) * 12., LV, 60.);
            let s = self.legende.0.clone();
            self.d.texte(&s, r(b.x, b.y + 2., b.l, b.h), 40., 1, Al::C, (0., 0., 0., 0.45));
            self.d.texte(&s, b, 40., 1, Al::C, BLANC);
            self.d.op = 1.;
        }
        let (co, ct) = (self.carton_op.val(t), (t - self.carton_t) as f32);
        if co > 0.003 { match self.carton {
            1 => App::image_ouverture(&mut self.d, &self.grains, &self.net, LV / 2., HV / 2., 230., ct * 1000., co),
            2 => self.memoire(ct, co),
            _ => {
                App::image_ouverture(&mut self.d, &self.grains, &self.net, LV / 2., 440., 230., ct * 1000., co);
                self.d.op = co * doux((ct - 0.9) / 0.7);
                self.d.texte("Free and open source, for Spotify Premium", r(0., 620., LV, 50.), 34., 0, Al::C, blanc(0.85));
                self.d.texte("github.com/slvluca/fate-on", r(0., 676., LV, 60.), 44., 2, Al::C, BLANC);
            }
        } }
        self.d.op = 1.;
        self.d.boite(ecran, 0., (0., 0., 0., self.noir.val(t)));
        let _ = self.d.fin();
    }
    /// Deux barres à la même échelle.
    fn memoire(&mut self, t: f32, op: f32) {
        let x = 330.;
        self.d.op = op * doux(t / 0.6);
        self.d.texte("Memory in use, on the same PC", r(x, 270. + (1. - doux(t / 0.6)) * 14., 1200., 70.), 56., 2, Al::G, BLANC);
        for (i, (nom, v, c)) in [("Spotify", 880., blanc(0.34)), ("Fate On", 85., (0.58, 0.42, 1., 1.))].into_iter().enumerate() {
            let k = ((t - 0.5 - i as f32 * 0.5) / 1.3).clamp(0., 1.);
            let k = 1. - (1. - k).powi(4);
            let y = 420. + i as f32 * 170.;
            self.d.op = op * doux((t - 0.35 - i as f32 * 0.5) / 0.5);
            self.d.texte(nom, r(x, y, 500., 50.), 36., 1, Al::G, blanc(0.92));
            let l = 1040. * v / 880. * k;
            self.d.boite(r(x, y + 58., l.max(6.), 44.), 6., c);
            self.d.texte(&format!("{:.0} MB", v * k), r(x + l.max(6.) + 24., y + 50., 300., 60.), 42., 2, Al::G, BLANC);
        }
        self.d.op = op * doux((t - 2.) / 0.6);
        self.d.texte("Private memory of all their processes, player included", r(x, 772., 1200., 40.), 28., 0, Al::G, blanc(0.62));
        self.d.op = 1.;
    }

    // ---------- gestes du scénario ----------
    fn attendre(&mut self, s: f64) { let fin = self.t + s; while self.t < fin - 1e-6 { self.avancer(); } }
    fn dire(&mut self, s: &str) { let t = self.t; self.legende.0 = s.into(); self.legende.1 = Va { a: 0., b: 1., t0: t, d: 0.5 }; }
    fn taire(&mut self) { let t = self.t; self.legende.1.vers(t, 0., 0.35); }
    /// Le cadre va vers un point de l'interface.
    fn cadrer(&mut self, x: f32, y: f32, k: f32, d: f64) {
        let (t, c) = (self.t, if k == 1. { (LV / 2., HV / 2.) } else { (self.place.0 + x * self.ech, self.place.1 + y * self.ech) });
        for (v, b) in self.cam.iter_mut().zip([c.0, c.1, k]) { v.vers(t, b, d); }
    }
    fn large(&mut self, d: f64) { self.cadrer(0., 0., 1., d); }
    fn bouger(&mut self, p: (f32, f32)) {
        self.cur = p;
        temps::geler(true);
        let z = self.app.z;
        self.app.souris((p.0 * z) as i32, (p.1 * z) as i32);
        temps::geler(false);
    }
    /// La souris va en `p`, en `d` secondes, par une légère courbe.
    fn aller(&mut self, p: (f32, f32), d: f64) {
        let (o, t0) = (self.cur, self.t);
        let (dx, dy) = (p.0 - o.0, p.1 - o.1);
        let mut v = Va::fixe(0.);
        v.vers(t0, 1., d);
        while self.t < t0 + d - 1e-6 {
            let k = v.val(self.t + DT);
            let c = (k * std::f32::consts::PI).sin() * 0.07;
            self.bouger((o.0 + dx * k - dy * c, o.1 + dy * k + dx * c));
            self.avancer();
        }
    }
    fn appuyer(&mut self) { self.clic = self.t; let z = self.app.z; temps::geler(true); self.app.appui((self.cur.0 * z) as i32, (self.cur.1 * z) as i32); temps::geler(false); }
    fn lacher(&mut self) { temps::geler(true); self.app.relache(); temps::geler(false); }
    fn cliquer(&mut self) { self.attendre(0.12); self.appuyer(); self.attendre(0.1); self.lacher(); }
    fn ecrire_texte(&mut self, s: &str) { for c in s.encode_utf16() { temps::geler(true); self.app.caractere(c); temps::geler(false); self.attendre(0.075); } }
    fn ou(&self, f: impl Fn(&R, &Act) -> bool) -> (f32, f32) {
        let b = self.app.hits.iter().find(|(b, a)| f(b, a)).map(|h| h.0).unwrap_or(r(self.cur.0, self.cur.1, 0., 0.));
        (b.x + b.l / 2., b.y + b.h / 2.)
    }
    /// Une ligne de la colonne de gauche.
    fn ligne(&self, nom: &str) -> (f32, f32) {
        let x = self.app.droite().x;
        let p = self.ou(|b, a| b.x < x && matches!(a, Act::Carte(c) if c.nom == nom));
        (p.0 - 40., p.1 + 4.)
    }
}

/// Le scénario.
pub fn tourner(app: App) {
    let _ = std::fs::remove_file(auth::dossier().join("ondes.bin"));
    let Some(mut f) = Film::nouveau(app) else { return };
    // Le disque se forme sur le bureau, la fenêtre s'ouvre derrière lui.
    f.noir.vers(0., 0., 1.0);
    f.attendre(0.7);
    f.carton = 1; f.carton_t = f.t; f.carton_op = Va::fixe(1.);
    f.attendre(FIN as f64 / 1000. + 0.1);
    let t = f.t;
    temps::geler(true); f.app.revenir(); temps::geler(false);
    f.carton_op.vers(t, 0., 0.35); f.fen.vers(t, 1., 0.55);
    f.attendre(0.8);
    f.dire("Fate On, a Spotify player that runs in about 85 MB");
    let t = f.t; f.cur_vu.vers(t, 1., 0.3);
    f.aller((M + 44., T / 2. + 3.), 1.2);
    f.attendre(0.8);
    f.aller((820., 470.), 1.1);
    f.attendre(0.2);
    // Une playlist, puis lecture.
    f.taire();
    let p = f.ligne("Night drive");
    f.aller(p, 1.0);
    f.cliquer();
    f.attendre(0.7);
    let p = f.ou(|_, a| matches!(a, Act::JouerCarte(_)));
    f.aller(p, 0.7);
    f.cliquer();
    f.attendre(0.9);
    // La corde.
    let c = f.app.corde_zone;
    let y = c.y + c.h / 2.;
    f.cadrer(c.x + c.l * 0.5, y - 60., 1.95, 1.4);
    f.dire("The progress bar is a string, and it moves with the music");
    f.aller((c.x + c.l * 0.10, y), 1.2);
    f.appuyer();
    f.aller((c.x + c.l * 0.44, y - 9.), 1.1);
    f.aller((c.x + c.l * 0.52, y + 9.), 0.35);
    f.lacher();
    f.aller((c.x + c.l * 0.66, y - 26.), 0.5);
    for (x, dy) in [(0.70, 24.), (0.76, -24.), (0.82, 24.)] { f.aller((c.x + c.l * x, y + dy), 0.32); }
    f.aller((c.x + c.l * 0.9, y + 40.), 0.5);
    f.attendre(1.3);
    // Un dossier.
    f.taire();
    f.large(1.2);
    let p = f.ligne("Rainy days");
    f.aller(p, 1.0);
    f.dire("Drop a playlist on another to make a folder");
    f.attendre(0.3);
    f.appuyer();
    let p = f.ligne("Night drive");
    f.aller((p.0 + 24., p.1 + 2.), 1.0);
    f.attendre(0.45);
    f.lacher();
    f.attendre(0.75);
    f.ecrire_texte("Late nights");
    f.app.touche(0x0D, false);
    f.attendre(0.3);
    let d = f.app.droite();
    f.taire();
    f.cadrer(d.x + d.l * 0.60, d.y + 215., 1.42, 1.5);
    f.aller((d.x + d.l * 0.62, d.y + 190.), 1.1);
    f.attendre(0.6);
    f.aller((d.x + d.l * 0.80, d.y + 130.), 1.0);
    f.attendre(0.9);
    // Le morceau en grand, puis son artiste.
    f.large(1.1);
    let b = f.app.barre_zone();
    f.aller((b.x + 58., b.y + b.h / 2.), 1.0);
    f.cliquer();
    f.dire("Every artist and album is one click away");
    f.attendre(1.3);
    let x = f.app.droite().x;
    let p = f.ou(|b, a| b.x > x && b.y < 700. && matches!(a, Act::Carte(c) if c.genre == Genre::Artiste));
    f.aller(p, 0.8);
    f.cliquer();
    f.attendre(1.5);
    // Recherche.
    f.taire();
    let p = f.ou(|_, a| matches!(a, Act::Recherche));
    f.aller((p.0 - 120., p.1), 0.9);
    f.cliquer();
    f.dire("Search as you type");
    f.ecrire_texte("lune");
    f.attendre(0.3);
    temps::geler(true); f.app.lancer_recherche(); temps::geler(false);
    let t = f.t; f.cur_vu.vers(t, 0., 0.3);
    f.attendre(1.7);
    // Mini-lecteur.
    f.taire();
    let t = f.t; f.cur_vu.vers(t, 1., 0.2);
    let p = f.ou(|_, a| matches!(a, Act::Mini));
    f.aller(p, 0.8);
    f.cliquer();
    let t = f.t; f.fen.vers(t, 0., 0.35); f.cur_vu.vers(t, 0., 0.2);
    f.attendre(0.4);
    f.fenetre(PETITE, 1.9, 1.9, (LV / 2., 500.));
    f.cur = (330., 30.);
    let t = f.t; f.fen.vers(t, 1., 0.5);
    f.dire("Or just a mini player in the corner");
    f.attendre(0.8);
    let c = f.app.corde_zone;
    let t = f.t; f.cur_vu.vers(t, 1., 0.3);
    f.aller((c.x + c.l * 0.4, c.y - 10.), 0.7);
    for (x, dy) in [(0.46, 32.), (0.55, -8.), (0.64, 32.)] { f.aller((c.x + c.l * x, c.y + dy), 0.34); }
    f.attendre(0.9);
    // La mémoire, puis l'adresse.
    f.taire();
    let t = f.t; f.fen.vers(t, 0., 0.4); f.sombre.vers(t, 0.55, 0.8);
    f.attendre(0.5);
    f.carton = 2; f.carton_t = f.t; f.carton_op = Va::fixe(1.);
    f.attendre(4.6);
    let t = f.t; f.carton_op.vers(t, 0., 0.4);
    f.attendre(0.45);
    f.carton = 3; f.carton_t = f.t; f.carton_op = Va::fixe(1.);
    f.attendre(3.8);
    let t = f.t; f.noir.vers(t, 1., 0.8);
    f.attendre(0.9);
    if let Some(mut s) = f.sortie.take() { drop(s.stdin.take()); let _ = s.wait(); }
}
