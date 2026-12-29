//! Lecture de la bibliothèque par l'API Web de Spotify.
use crate::net::{enc, requete};
use crate::{auth, envoyer, soloist, Evt};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Genre { Playlist, Album, Artiste, Aimes, Dossier }

#[derive(Clone, Debug)]
pub struct Carte {
    pub genre: Genre,
    pub uri: String,
    pub nom: String,
    pub sous: String,
    pub petite: String,
    pub grande: String,
}
impl Carte { pub fn id(&self) -> &str { self.uri.rsplit(':').next().unwrap_or("") } }

#[derive(Clone, Debug, Default)]
pub struct Piste {
    pub uri: String,
    pub nom: String,
    pub artistes: String,
    pub qui: Vec<(String, String)>, // lien et nom de chaque artiste
    pub album: String,
    pub lien_album: String,
    pub duree: u64,
    pub petite: String,
    pub grande: String,
    pub ajoute: String, // date d'ajout à la playlist, vide si Spotify ne la donne pas
    pub rang: u32,      // place dans la playlist, quel que soit le tri
}

pub enum Dem {
    Bibliotheque,
    Ouvrir(Carte, u32),
    Dossier(Vec<Carte>, u32),
    Chercher(String, u32),
    Jouer { contexte: Option<String>, uri: Option<String>, uris: Vec<String> },
}

/// Numéro de la dernière page ouverte : un chargement dépassé s'arrête de lui-même.
pub static PAGE: AtomicU32 = AtomicU32::new(0);

fn appel(methode: &str, chemin: &str, corps: Option<Value>) -> Result<Value, String> {
    let url = if chemin.starts_with("https://") { chemin.to_string() } else { format!("https://api.spotify.com/v1{chemin}") };
    let c = corps.map(|c| c.to_string()).unwrap_or_default();
    let mut forcer = false;
    for essai in 0..3 {
        let j = auth::acces(forcer).map_err(|e| {
            if e.contains("invalid_grant") { auth::oublier(); envoyer(Evt::Deconnecte); }
            e
        })?;
        let mut h = format!("Authorization: Bearer {j}\r\n");
        if !c.is_empty() { h += "Content-Type: application/json\r\n"; }
        let r = requete(methode, &url, &h, c.as_bytes())?;
        match r.code {
            200..=299 => return Ok(serde_json::from_slice(&r.corps).unwrap_or(Value::Null)),
            401 if !forcer => forcer = true,
            429 if essai < 2 && r.attendre <= 20 => std::thread::sleep(Duration::from_secs(r.attendre.max(1))),
            429 => return Err("Spotify asks to slow down, try again later".into()),
            code => {
                let v: Value = serde_json::from_slice(&r.corps).unwrap_or_default();
                return Err(format!("{} ({code})", v["error"]["message"].as_str().unwrap_or("Spotify error")));
            }
        }
    }
    Err("Spotify did not answer".into())
}

fn txt(v: &Value) -> String { v.as_str().unwrap_or("").to_string() }
fn vide() -> Vec<Value> { Vec::new() }
fn liste(v: &Value) -> Vec<Value> { v.as_array().cloned().unwrap_or_else(vide) }

/// Plus petite image d'au moins `min` pixels.
fn image(v: &Value, min: u64) -> String {
    let l = liste(v);
    l.iter().filter(|i| i["width"].as_u64().unwrap_or(0) >= min).min_by_key(|i| i["width"].as_u64().unwrap_or(0))
        .or(l.first()).map(|i| txt(&i["url"])).unwrap_or_default()
}
fn artistes(v: &Value) -> String {
    liste(v).iter().map(|a| txt(&a["name"])).collect::<Vec<_>>().join(", ")
}
pub fn carte(v: &Value, genre: Genre) -> Option<Carte> {
    let uri = v["uri"].as_str()?.to_string();
    let sous = match genre {
        Genre::Playlist => {
            let n = v["items"]["total"].as_u64().or(v["tracks"]["total"].as_u64());
            match n { Some(n) => format!("Playlist . {n} songs"), None => format!("Playlist . {}", txt(&v["owner"]["display_name"])) }
        }
        Genre::Album => format!("Album . {}", artistes(&v["artists"])),
        _ => "Artist".into(),
    };
    Some(Carte { genre, uri, nom: txt(&v["name"]), sous, petite: image(&v["images"], 60), grande: image(&v["images"], 200) })
}
fn piste(v: &Value) -> Option<Piste> {
    Some(Piste {
        uri: v["uri"].as_str()?.to_string(), nom: txt(&v["name"]),
        artistes: if v["artists"].is_array() { artistes(&v["artists"]) } else { txt(&v["show"]["name"]) },
        qui: liste(&v["artists"]).iter().map(|a| (txt(&a["uri"]), txt(&a["name"]))).collect(),
        album: txt(&v["album"]["name"]), lien_album: txt(&v["album"]["uri"]), duree: v["duration_ms"].as_u64().unwrap_or(0),
        petite: image(&v["album"]["images"], 40), grande: image(&v["album"]["images"], 200), ..Default::default()
    })
}

fn bibliotheque() -> Result<(), String> {
    let moi = appel("GET", "/me", None)?;
    let (mut playlists, mut miennes) = (Vec::new(), Vec::new());
    // Le total des titres likés, puis toutes les playlists.
    let aimes = appel("GET", "/me/tracks?limit=1", None)?;
    playlists.push(Carte { genre: Genre::Aimes, uri: format!("spotify:user:{}:collection", txt(&moi["id"])),
        nom: "Liked Songs".into(), sous: format!("Playlist . {} songs", aimes["total"].as_u64().unwrap_or(0)),
        petite: String::new(), grande: String::new() });
    let mut suite = Some("/me/playlists?limit=50".to_string());
    while let Some(u) = suite {
        let v = appel("GET", &u, None)?;
        let l = liste(&v["items"]);
        miennes.extend(l.iter().filter(|p| p["owner"]["id"] == moi["id"] || p["collaborative"] == true).map(|p| txt(&p["uri"])));
        playlists.extend(l.iter().filter_map(|p| carte(p, Genre::Playlist)));
        suite = v["next"].as_str().map(String::from);
    }
    // Le reste est secondaire : une erreur ici ne doit pas vider la page.
    let get = |c: &str| appel("GET", c, None).unwrap_or(Value::Null);
    let mut tops: Vec<Carte> = liste(&get("/me/top/artists?limit=6&time_range=short_term")["items"]).iter()
        .filter_map(|a| carte(a, Genre::Artiste)).collect();
    let suivis: Vec<Carte> = liste(&get("/me/following?type=artist&limit=50")["artists"]["items"]).iter()
        .filter_map(|a| carte(a, Genre::Artiste)).collect();
    let albums: Vec<Carte> = liste(&get("/me/albums?limit=50")["items"]).iter()
        .filter_map(|a| carte(&a["album"], Genre::Album)).collect();
    if tops.is_empty() { tops = suivis.iter().take(6).cloned().collect(); }
    let mut recents: Vec<Carte> = Vec::new();
    for e in liste(&get("/me/player/recently-played?limit=50")["items"]) {
        let ctx = e["context"]["uri"].as_str().unwrap_or("");
        let c = playlists.iter().find(|p| !ctx.is_empty() && (p.uri == ctx || (p.genre == Genre::Aimes && ctx.ends_with(":collection")))).cloned()
            .or_else(|| carte(&e["track"]["album"], Genre::Album));
        if let Some(c) = c { if !recents.iter().any(|r| r.uri == c.uri) { recents.push(c); } }
    }
    envoyer(Evt::Bibliotheque { playlists, suivis, albums, tops, recents, miennes });
    Ok(())
}

fn ouvrir(c: &Carte, page: u32) -> Result<(), String> {
    let actuel = || PAGE.load(Ordering::Relaxed) == page;
    if c.genre == Genre::Artiste {
        // Ouvert depuis un titre : on ne connaît que son nom.
        if c.grande.is_empty() {
            if let Some(carte) = appel("GET", &format!("/artists/{}", c.id()), None).ok().and_then(|v| carte(&v, Genre::Artiste)) { envoyer(Evt::Entete { page, carte }); }
        }
        // Spotify ne donne plus les titres phares : la recherche sur son nom rend les plus écoutés d'abord.
        if let Ok(v) = appel("GET", &format!("/search?q={}&type=track&limit=10", enc(&format!("artist:\"{}\"", c.nom.replace('"', " ")))), None) {
            let pistes: Vec<_> = liste(&v["tracks"]["items"]).iter().filter_map(piste).filter(|p| p.qui.iter().any(|a| a.0 == c.uri)).collect();
            if !pistes.is_empty() { envoyer(Evt::Pistes { page, pistes, total: 0, fini: false }); }
        }
        let mut cartes = Vec::new();
        let mut suite = Some(format!("/artists/{}/albums?include_groups=album,single&limit=10", c.id()));
        while let Some(u) = suite {
            if !actuel() || cartes.len() >= 60 { break; }
            let v = appel("GET", &u, None)?;
            cartes.extend(liste(&v["items"]).iter().filter_map(|a| carte(a, Genre::Album)));
            suite = v["next"].as_str().map(String::from);
        }
        envoyer(Evt::Cartes { page, cartes });
        return Ok(());
    }
    // Pour les playlists, seulement ce qui sert : les réponses sont bien plus légères.
    let quoi = "uri,name,duration_ms,artists(uri,name),album(uri,name,images),show(name)";
    let (base, pas) = match c.genre {
        Genre::Aimes => ("/me/tracks?limit=50".to_string(), 50),
        Genre::Album => (format!("/albums/{}/tracks?limit=50", c.id()), 50),
        _ => (format!("/playlists/{}/items?limit=100&additional_types=track,episode&fields=total,items(added_at,item({quoi}),track({quoi}))", c.id()), 100),
    };
    let lire = |v: &Value| -> Vec<Piste> {
        liste(&v["items"]).iter().filter_map(|e| {
            let t = if e["item"].is_object() { &e["item"] } else if e["track"].is_object() { &e["track"] } else { e };
            let mut p = piste(t)?;
            p.ajoute = e["added_at"].as_str().filter(|d| !d.starts_with("1970")).unwrap_or("").into();
            if c.genre == Genre::Album { p.album = c.nom.clone(); p.petite = c.petite.clone(); }
            Some(p)
        }).collect()
    };
    let v = appel("GET", &base, None)?;
    let total = v["total"].as_u64().unwrap_or(0) as usize;
    envoyer(Evt::Pistes { page, pistes: lire(&v), total, fini: total <= pas });
    drop(v);
    // La suite arrive par groupes de pages demandées ensemble, et reste dans l'ordre.
    let debuts: Vec<usize> = (pas..total).step_by(pas).collect();
    for (i, g) in debuts.chunks(4).enumerate() {
        if !actuel() { return Ok(()); }
        let r: Vec<Result<Vec<Piste>, String>> = std::thread::scope(|s| {
            let t: Vec<_> = g.iter().map(|d| { let (base, lire) = (&base, &lire); s.spawn(move || appel("GET", &format!("{base}&offset={d}"), None).map(|v| lire(&v))) }).collect();
            t.into_iter().map(|t| t.join().unwrap_or_else(|_| Err("Spotify error".into()))).collect()
        });
        let mut pistes = Vec::new();
        for r in r { pistes.extend(r?); }
        envoyer(Evt::Pistes { page, pistes, total, fini: (i + 1) * 4 >= debuts.len() });
    }
    Ok(())
}

/// Les premiers titres de chaque playlist d'un dossier : pour ses pochettes et sa lecture.
fn dossier(v: &[Carte], page: u32) {
    let v = &v[..v.len().min(8)];
    for (i, c) in v.iter().enumerate() {
        if PAGE.load(Ordering::Relaxed) != page { return; }
        let r = appel("GET", &format!("/playlists/{}/items?limit=50&additional_types=track", c.id()), None).unwrap_or_default();
        let pistes = liste(&r["items"]).iter().filter_map(|e| piste(if e["item"].is_object() { &e["item"] } else { &e["track"] })).collect();
        envoyer(Evt::Pistes { page, pistes, total: 0, fini: i + 1 == v.len() });
    }
}

fn chercher(q: &str, page: u32) -> Result<(), String> {
    let v = appel("GET", &format!("/search?q={}&type=track,artist,album,playlist&limit=10", enc(q)), None)?;
    let c = |cle: &str, g| liste(&v[cle]["items"]).iter().filter_map(|x| carte(x, g)).collect::<Vec<_>>();
    let mut cartes = c("artists", Genre::Artiste);
    cartes.truncate(3);
    cartes.extend(c("albums", Genre::Album).into_iter().take(6));
    cartes.extend(c("playlists", Genre::Playlist).into_iter().take(3));
    let pistes: Vec<_> = liste(&v["tracks"]["items"]).iter().filter_map(piste).collect();
    let total = pistes.len();
    envoyer(Evt::Pistes { page, pistes, total, fini: true });
    envoyer(Evt::Cartes { page, cartes });
    Ok(())
}

/// Ajoute un titre à une playlist (ou aux titres likés), sauf s'il y est déjà.
pub fn ajouter(c: Carte, p: Piste) {
    std::thread::spawn(move || {
        let r = (|| -> Result<bool, String> {
            if !auth::peut_modifier()? {
                envoyer(Evt::Avis("Accept the new permission in your browser, just this once".into()));
                auth::connexion()?;
                if !auth::peut_modifier()? { return Err("Spotify did not give the permission".into()); }
            }
            if c.genre == Genre::Aimes {
                if appel("GET", &format!("/me/library/contains?uris={}", enc(&p.uri)), None)?[0] == true { return Ok(false); }
                appel("PUT", &format!("/me/library?uris={}", enc(&p.uri)), None)?;
                return Ok(true);
            }
            let mut suite = Some(format!("/playlists/{}/items?limit=100&fields=next,items(item(uri))", c.id()));
            for _ in 0..10 {
                let Some(u) = suite else { break };
                let v = appel("GET", &u, None)?;
                if liste(&v["items"]).iter().any(|e| e["item"]["uri"] == p.uri.as_str()) { return Ok(false); }
                suite = v["next"].as_str().map(String::from);
            }
            appel("POST", &format!("/playlists/{}/items", c.id()), Some(json!({"uris": [p.uri]})))?;
            Ok(true)
        })();
        match r {
            Ok(true) => { envoyer(Evt::Avis(format!("Added to {}", c.nom))); envoyer(Evt::Ajoute { uri: c.uri, piste: p }); }
            Ok(false) => envoyer(Evt::Avis(format!("Already in {}", c.nom))),
            Err(e) => envoyer(Evt::Avis(e)),
        }
    });
}

fn appareil() -> Result<String, String> {
    let v = appel("GET", "/me/player/devices", None)?;
    liste(&v["devices"]).iter().find(|d| d["name"] == soloist::APPAREIL).map(|d| txt(&d["id"]))
        .ok_or_else(|| format!("Open Spotify once and choose the device \"{}\"", soloist::APPAREIL))
}

fn jouer(ctx: Option<String>, uri: Option<String>, uris: Vec<String>) -> Result<(), String> {
    let c = match (&ctx, &uri) {
        (Some(c), Some(u)) => json!({"context_uri": c, "offset": {"uri": u}}),
        (Some(c), None) => json!({"context_uri": c}),
        (None, Some(u)) => json!({"uris": uris, "offset": {"uri": u}}),
        _ => json!({"uris": uris}),
    };
    let chemin = format!("/me/player/play?device_id={}", enc(&appareil()?));
    match appel("PUT", &chemin, Some(c)) {
        // Certains contextes sont refusés : on envoie alors les titres eux-mêmes.
        Err(_) if ctx.is_some() && !uris.is_empty() => appel("PUT", &chemin, Some(json!({"uris": uris}))).map(|_| ()),
        // Trop de titres d'un coup : on s'en tient aux cent qui suivent.
        Err(_) if ctx.is_none() && uris.len() > 100 => {
            let d = uri.and_then(|u| uris.iter().position(|v| *v == u)).unwrap_or(0);
            appel("PUT", &chemin, Some(json!({"uris": uris[d..].iter().take(100).collect::<Vec<_>>()}))).map(|_| ())
        }
        r => r.map(|_| ()),
    }
}

pub fn demarrer() -> Sender<Dem> {
    let (tx, rx) = channel::<Dem>();
    std::thread::Builder::new().stack_size(1024 * 1024).spawn(move || {
        while let Ok(d) = rx.recv() {
            let r = match d {
                Dem::Bibliotheque => bibliotheque(),
                Dem::Ouvrir(c, p) => ouvrir(&c, p).inspect_err(|_| envoyer(Evt::Pistes { page: p, pistes: vec![], total: 0, fini: true })),
                Dem::Dossier(v, p) => { dossier(&v, p); Ok(()) }
                Dem::Chercher(q, p) => if PAGE.load(Ordering::Relaxed) == p { chercher(&q, p).inspect_err(|_| envoyer(Evt::Pistes { page: p, pistes: vec![], total: 0, fini: true })) } else { Ok(()) },
                Dem::Jouer { contexte, uri, uris } => jouer(contexte, uri, uris),
            };
            if let Err(e) = r { envoyer(Evt::Avis(e)); }
        }
    }).unwrap();
    tx
}
