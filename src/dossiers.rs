//! Rangement de la colonne de gauche : ordre choisi à la main et dossiers.
//! Spotify ne donne pas ses dossiers aux autres applis : ceux-ci restent sur ce PC.
use crate::auth;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub struct Dossier { pub id: String, pub nom: String, pub dedans: Vec<String> }
/// `tri` : 0 récents, 1 alphabétique, 2 à la main. `tris` : le tri des titres de chaque playlist (voir ui/tri.rs).
#[derive(Default)]
pub struct Rangement { pub ordre: Vec<String>, pub dossiers: Vec<Dossier>, pub tri: u8, pub tris: BTreeMap<String, u8> }

fn fichier() -> std::path::PathBuf { auth::dossier().join(if std::env::var_os("LECTEUR_CAPTURE").is_some() { "dossiers-essai.json" } else { "dossiers.json" }) }
fn textes(v: &Value) -> Vec<String> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() }

impl Rangement {
    pub fn lire() -> Self {
        let v: Value = std::fs::read(fichier()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Rangement {
            ordre: textes(&v["ordre"]), tri: v["tri"].as_u64().unwrap_or(0) as u8 % 3,
            tris: v["tris"].as_object().map(|o| o.iter().filter_map(|(u, m)| Some((u.clone(), m.as_u64().filter(|m| (1..=4).contains(m))? as u8))).collect()).unwrap_or_default(),
            dossiers: v["dossiers"].as_array().map(|a| a.iter().filter_map(|d| Some(Dossier { id: d["id"].as_str()?.into(), nom: d["nom"].as_str()?.into(), dedans: textes(&d["dedans"]) })).collect()).unwrap_or_default(),
        }
    }
    pub fn sauver(&self) {
        let d: Vec<Value> = self.dossiers.iter().map(|d| json!({"id": d.id, "nom": d.nom, "dedans": d.dedans})).collect();
        // Écrit à côté puis renommé : une coupure ne peut pas laisser un fichier à moitié écrit.
        let t = fichier().with_extension("tmp");
        if std::fs::write(&t, json!({"tri": self.tri, "tris": self.tris, "ordre": self.ordre, "dossiers": d}).to_string()).is_ok() { let _ = std::fs::rename(t, fichier()); }
    }
    pub fn trouver(&self, id: &str) -> Option<&Dossier> { self.dossiers.iter().find(|d| d.id == id) }
    pub fn trouver_mut(&mut self, id: &str) -> Option<&mut Dossier> { self.dossiers.iter_mut().find(|d| d.id == id) }
    pub fn range(&self, uri: &str) -> bool { self.dossiers.iter().any(|d| d.dedans.iter().any(|u| u == uri)) }

    pub fn sortir(&mut self, uri: &str) { for d in &mut self.dossiers { d.dedans.retain(|u| u != uri); } }
    pub fn ranger(&mut self, uri: &str, id: &str) {
        if self.trouver(id).is_none() { return; }
        self.sortir(uri);
        self.ordre.retain(|u| u != uri);
        if let Some(d) = self.trouver_mut(id) { d.dedans.push(uri.into()); }
    }
    /// Nouveau dossier, à la place qu'occupait son premier élément.
    pub fn creer(&mut self, dedans: Vec<String>) -> String {
        let n = self.dossiers.iter().filter_map(|d| d.id.strip_prefix("dossier:")?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
        let id = format!("dossier:{n}");
        let place = dedans.first().and_then(|u| self.ordre.iter().position(|o| o == u));
        for u in &dedans { self.sortir(u); }
        match place { Some(i) => self.ordre[i] = id.clone(), None => self.ordre.insert(0, id.clone()) }
        self.ordre.retain(|o| !dedans.contains(o));
        self.dossiers.push(Dossier { id: id.clone(), nom: String::new(), dedans });
        id
    }
    /// Le dossier disparaît, son contenu reprend sa place dans la colonne.
    pub fn supprimer(&mut self, id: &str) {
        let Some(i) = self.dossiers.iter().position(|d| d.id == id) else { return };
        let d = self.dossiers.remove(i);
        if let Some(i) = self.ordre.iter().position(|o| o == id) { self.ordre.splice(i..=i, d.dedans); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn v(s: &str) -> Vec<String> { s.split_whitespace().map(String::from).collect() }

    #[test]
    fn poser_une_playlist_sur_une_autre() {
        let mut r = Rangement { ordre: v("a b c d"), ..Default::default() };
        let id = r.creer(v("b d"));
        assert_eq!(r.ordre, vec!["a".to_string(), id.clone(), "c".into()]);
        assert!(r.range("d") && !r.range("c"));
        r.ranger("c", &id);
        assert_eq!(r.trouver(&id).unwrap().dedans, v("b d c"));
        r.sortir("d");
        r.supprimer(&id);
        assert_eq!(r.ordre, v("a b c"));
        assert!(r.dossiers.is_empty());
    }
    #[test]
    fn rien_en_double_ni_perdu() {
        let mut r = Rangement::default();
        let (x, y) = (r.creer(v("a b")), r.creer(vec![]));
        assert_ne!(x, y);
        r.ranger("a", &y);
        r.ranger("a", &y);
        r.ranger("b", "dossier:99");
        assert_eq!((r.trouver(&x).unwrap().dedans.clone(), r.trouver(&y).unwrap().dedans.clone()), (v("b"), v("a")));
    }
}
