//! Le tri des titres d'une playlist : ordre d'origine, date d'ajout ou artiste. Chaque playlist garde le sien.
use super::*;
use std::cmp::Reverse;

/// 0 ordre de la playlist, 1 ajouts récents d'abord, 2 ajouts anciens d'abord, 3 artistes de A à Z, 4 de Z à A.
/// Les titres retirés de Spotify n'ont plus de nom : par artiste, ils passent à la fin.
fn ordonner(v: &mut [Piste], mode: u8) {
    let artiste = |p: &Piste| plier(p.qui.first().map_or(&p.artistes, |a| &a.1));
    match mode {
        1 => v.sort_by(|a, b| b.ajoute.cmp(&a.ajoute).then(a.rang.cmp(&b.rang))),
        2 => v.sort_by(|a, b| (a.ajoute.is_empty(), &a.ajoute, a.rang).cmp(&(b.ajoute.is_empty(), &b.ajoute, b.rang))),
        3 => v.sort_by_cached_key(|p| (p.nom.trim().is_empty(), artiste(p), plier(&p.album), p.rang)),
        4 => v.sort_by_cached_key(|p| (p.nom.trim().is_empty(), Reverse(artiste(p)), plier(&p.album), p.rang)),
        _ => v.sort_by_key(|p| p.rang),
    }
}
/// Le mode obtenu en cliquant sur un des trois choix : recliquer inverse le sens.
/// Les titres likés sont déjà rangés par date, leur ordre d'origine vaut donc « ajouts récents ».
fn suivant(mode: u8, choix: u8, aimes: bool) -> u8 {
    let recent = if aimes { 0 } else { 1 };
    match choix { 0 => 0, 1 => if mode == recent { 2 } else { recent }, _ => if mode == 3 { 4 } else { 3 } }
}

/// Jours écoulés depuis 1970, calendrier grégorien.
fn jours(a: i64, m: i64, j: i64) -> i64 {
    let a = if m <= 2 { a - 1 } else { a };
    let (e, m) = (a.div_euclid(400), (m + 9) % 12);
    let n = a.rem_euclid(400);
    e * 146_097 + n * 365 + n / 4 - n / 100 + (153 * m + 2) / 5 + j - 1 - 719_468
}
/// Année, mois et jour d'un nombre de jours depuis 1970.
fn date(n: i64) -> (i64, i64, i64) {
    let n = n + 719_468;
    let (e, d) = (n.div_euclid(146_097), n.rem_euclid(146_097));
    let a = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let d = d - (365 * a + a / 4 - a / 100);
    let m = (5 * d + 2) / 153;
    let mois = if m < 10 { m + 3 } else { m - 9 };
    (a + e * 400 + (mois <= 2) as i64, mois, d - (153 * m + 2) / 5 + 1)
}
/// « 2026-12-29T13:05:00Z » en secondes depuis 1970.
fn secondes(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    Some(jours(n(0, 4)?, n(5, 7)?, n(8, 10)?) * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?)
}
fn utc() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }
/// L'heure du PC, et son écart avec l'heure universelle au quart d'heure près.
pub fn ici() -> (i64, i64) {
    let (t, u) = (unsafe { GetLocalTime() }, utc());
    let l = jours(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * 86_400 + t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64;
    (l, ((l - u) as f64 / 900.).round() as i64 * 900)
}
pub fn maintenant() -> String {
    let u = utc();
    let ((a, m, j), s) = (date(u.div_euclid(86_400)), u.rem_euclid(86_400));
    format!("{a:04}-{m:02}-{j:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}
/// La date d'ajout, dite simplement.
pub fn depuis(s: &str, (local, ecart): (i64, i64)) -> String {
    let Some(t) = secondes(s) else { return String::new() };
    let j = (t + ecart).div_euclid(86_400);
    match local.div_euclid(86_400) - j {
        ..=0 => "Today".into(),
        1 => "Yesterday".into(),
        n @ 2..=6 => format!("{n} days ago"),
        7..=13 => "1 week ago".into(),
        n @ 14..=27 => format!("{} weeks ago", n / 7),
        _ => {
            let (a, m, j) = date(j);
            format!("{j} {} {a}", ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][m as usize - 1])
        }
    }
}

impl App {
    /// Le tri de la page ouverte. Zéro partout ailleurs que dans une playlist.
    pub fn mode(&self) -> u8 {
        match &self.vue { Vue::Page(c) if matches!(c.genre, Genre::Playlist | Genre::Aimes) => self.rang.tris.get(&c.uri).copied().unwrap_or(0), _ => 0 }
    }
    /// Remet les titres dans l'ordre choisi, une fois qu'ils sont tous arrivés.
    pub fn ranger_titres(&mut self) {
        let m = self.mode();
        if self.fini && matches!(self.vue, Vue::Page(_)) { ordonner(&mut self.pistes, m); }
    }
    pub fn trier_page(&mut self, choix: u8) {
        let Vue::Page(c) = &self.vue else { return };
        let (uri, m) = (c.uri.clone(), suivant(self.mode(), choix, c.genre == Genre::Aimes));
        if m == self.mode() { return; }
        if m == 0 { self.rang.tris.remove(&uri); } else { self.rang.tris.insert(uri, m); }
        self.rang.sauver();
        self.ranger_titres();
        self.animer_liste();
    }
    /// La page `uri` est-elle en train de jouer, dans son ordre à elle ou dans l'ordre trié ?
    pub fn page_joue(&self, uri: &str) -> bool {
        if let (Some((u, v)), Some(p)) = (&self.joue_trie, &self.l.piste) { if v.contains(&p.uri) { return u == uri; } }
        self.l.contexte == uri
    }
    /// Lance la page `c`, au titre `i` s'il est donné. Spotify ne connaît que l'ordre d'origine :
    /// pour suivre un tri, on lui envoie les titres eux-mêmes. En aléatoire, l'ordre ne compte pas.
    pub fn lancer_page(&mut self, uri: String, i: Option<usize>) {
        let ouverte = matches!(&self.vue, Vue::Page(c) if c.uri == uri);
        let d = i.unwrap_or(0);
        self.joue_trie = None;
        if ouverte && self.fini && self.mode() != 0 && !self.l.aleatoire && !self.pistes.is_empty() {
            let v: Vec<String> = self.pistes.iter().skip(d.saturating_sub(50)).take(500).map(|p| p.uri.clone()).filter(|u| !u.starts_with("spotify:local:")).collect();
            let titre = self.pistes.get(d).map(|p| p.uri.clone()).filter(|u| v.contains(u));
            if !v.is_empty() {
                self.joue_trie = Some((uri, v.clone()));
                let _ = self.tx_jeu.send(Dem::Jouer { contexte: None, uri: titre, uris: v });
                return;
            }
        }
        let uris = if ouverte { self.pistes.iter().skip(d).take(100).map(|p| p.uri.clone()).collect() } else { vec![] };
        let titre = i.and_then(|i| self.pistes.get(i)).map(|p| p.uri.clone());
        let _ = self.tx_jeu.send(Dem::Jouer { contexte: Some(uri), uri: titre, uris });
    }
    /// Les trois choix, écrits à la suite à partir de `x`, ou finissant à `x` si `droite`.
    pub fn choix_tri(&mut self, aimes: bool, x: f32, y: f32, droite: bool, z: R) {
        let m = self.mode();
        let actif = match m { 0 if !aimes => 0, 0..=2 => 1, _ => 2 };
        let noms = [(0u8, "Playlist order"), (1, "Date added"), (2, "Artist")];
        let noms = &noms[aimes as usize..];
        const FLECHE: f32 = 17.;
        let l: Vec<f32> = noms.iter().map(|n| self.d.largeur(n.1, 15.5, 1) + if n.0 > 0 { FLECHE } else { 0. }).collect();
        let mut x = if droite { x - l.iter().sum::<f32>() - 26. * (l.len() - 1) as f32 } else { x };
        for (&(i, nom), l) in noms.iter().zip(l) {
            let b = r(x - 10., y, l + 20., 38.);
            let s = self.survol(27, i as usize, b.coupe(&z));
            let on = self.a(27, 10 + i as usize, (actif == i) as u8 as f32, b);
            let k = 0.6 + 0.4 * s.max(on);
            self.d.texte(nom, r(x, y, l + 4., 36.), 15.5, 1, Al::G, blanc(k));
            // La flèche descend pour « récents d'abord » et « A à Z », monte dans l'autre sens.
            if i > 0 && on > 0.02 {
                let v = if matches!(m, 2 | 4) { -1. } else { 1. };
                self.d.forme(&[(-4.5, -2.5 * v), (4.5, -2.5 * v), (0., 3. * v)], x + l - 6., y + 19., blanc(on));
            }
            let t = l * on;
            self.d.boite(r(x, y + 33., t, 2.5), 1., self.accent);
            self.hit(b, z, Act::TriPage(i));
            x += l + 26.;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(rang: u32, nom: &str, album: &str, ajoute: &str) -> Piste {
        Piste { uri: rang.to_string(), nom: "x".into(), qui: vec![(String::new(), nom.into())], artistes: format!("{nom}, Zed"), album: album.into(), ajoute: ajoute.into(), rang, ..Default::default() }
    }
    fn ordre(mode: u8) -> Vec<u32> {
        let mut v = vec![p(0, "émile", "b", "2024-05-01T10:00:00Z"), p(1, "Zoe", "a", ""), p(2, "Fred", "a", "2026-01-01T00:00:00Z"), p(3, "Emile", "A", "2024-05-01T10:00:00Z"), p(4, "abba", "x", "2020-02-29T00:00:00Z")];
        ordonner(&mut v, 3);
        ordonner(&mut v, mode);
        v.iter().map(|p| p.rang).collect()
    }
    #[test]
    fn chaque_tri_et_retour_a_l_origine() {
        assert_eq!(ordre(0), [0, 1, 2, 3, 4]);
        assert_eq!(ordre(1), [2, 0, 3, 4, 1]);
        assert_eq!(ordre(2), [4, 0, 3, 2, 1]);
        assert_eq!(ordre(3), [4, 3, 0, 2, 1]);
        assert_eq!(ordre(4), [1, 2, 3, 0, 4]);
    }
    #[test]
    fn titres_retires_a_la_fin() {
        for m in [3, 4] {
            let mut v = vec![Piste { rang: 7, ..Default::default() }, p(1, "a", "", ""), p(2, "z", "", "")];
            ordonner(&mut v, m);
            assert_eq!(v[2].rang, 7);
        }
    }
    #[test]
    fn recliquer_inverse() {
        assert_eq!((suivant(0, 1, false), suivant(1, 1, false), suivant(2, 1, false)), (1, 2, 1));
        assert_eq!((suivant(0, 1, true), suivant(2, 1, true), suivant(3, 1, true)), (2, 0, 0));
        assert_eq!((suivant(1, 2, false), suivant(3, 2, false), suivant(4, 0, false)), (3, 4, 0));
    }
    #[test]
    fn dates() {
        for n in [-1, 0, 11_016, 20_000, 20_816, 47_541] { let (a, m, j) = date(n); assert_eq!(jours(a, m, j), n); }
        assert_eq!((date(0), date(11_016)), ((1970, 1, 1), (2000, 2, 29)));
        let t = |s: &str| depuis(s, (secondes("2026-12-30T00:30:00Z").unwrap(), 3600));
        assert_eq!(t("2026-12-29T23:10:00Z"), "Today"); // 0 h 10 à Paris
        assert_eq!(t("2026-12-29T22:50:00Z"), "Yesterday");
        assert_eq!(t("2026-12-25T12:00:00Z"), "5 days ago");
        assert_eq!(t("2026-12-10T12:00:00Z"), "2 weeks ago");
        assert_eq!(t("2024-02-29T12:00:00Z"), "29 Feb 2024");
        assert_eq!(t(""), "");
        assert!(secondes(&maintenant()).is_some());
    }
}
