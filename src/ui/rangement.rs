//! Glisser les playlists dans la colonne, et la page d'un dossier avec ses pochettes flottantes.
use super::*;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

const PAS: f32 = 78.; // hauteur d'une ligne de la colonne
const HAUT: f32 = 330.; // bandeau d'un dossier

/// Une playlist tenue à la souris.
pub struct Tenu {
    pub carte: Carte,
    pub i: usize, // sa place dans la colonne
    de: (f32, f32),
    pub actif: bool,
    pub trou: usize,        // où elle tomberait
    pub sur: Option<usize>, // la ligne sur laquelle elle serait posée
    pub page: bool,         // au-dessus de la page du dossier ouvert
    pub pente: f32,
}

/// Une pochette du bandeau, tenue à sa place par un ressort.
pub struct Flot { carte: Carte, hx: f32, hy: f32, x: f32, y: f32, vx: f32, vy: f32, angle: f32, cote: f32, gros: f32 }

fn part(v: f32) -> f32 { v - v.floor() }

impl App {
    // ---------- tenir et poser ----------
    pub fn tient(&self) -> bool { self.tenu.as_ref().is_some_and(|t| t.actif) }
    /// Début d'un appui sur une ligne de la colonne. Faux : c'est un clic ordinaire.
    pub fn prendre(&mut self, c: &Carte) -> bool {
        if self.genre != 0 || !self.filtre.is_empty() || c.genre == Genre::Aimes || !self.gauche().a(self.souris.0, self.souris.1) { return false; }
        let Some(i) = self.bib.iter().position(|b| b.uri == c.uri) else { return false };
        self.tenu = Some(Tenu { carte: c.clone(), i, de: self.souris, actif: false, trou: i, sur: None, page: false, pente: 0. });
        true
    }
    /// La souris bouge en tenant une playlist.
    pub fn porter(&mut self, dx: f32) {
        let s = self.souris;
        let Some(t) = self.tenu.as_mut() else { return };
        if !t.actif && (s.0 - t.de.0).hypot(s.1 - t.de.1) > 6. { t.actif = true; }
        if !t.actif { return; }
        t.pente = (t.pente + dx * 0.5).clamp(-13., 13.);
        self.viser();
        let b = self.tout_r();
        self.animer(b, 160);
    }
    fn viser(&mut self) {
        let Some(mut t) = self.tenu.take() else { return };
        let ((px, py), g) = (self.souris, self.course(0));
        let dossier = t.carte.genre == Genre::Dossier;
        (t.sur, t.page) = (None, false);
        if self.droite().a(px, py) { t.page = !dossier && matches!(self.vue, Vue::Dossier(_)); }
        else if g.a(px, py) {
            let n = self.bib.len() - 1;
            let q = ((py - g.y + self.def[0]) / PAS).max(0.);
            let (j, f) = (q as usize, part(q));
            if j != t.trou {
                let k = if j < t.trou { j } else { j - 1 };
                if k >= n { t.trou = n; } else {
                    let i = k + (k >= t.i) as usize;
                    // Au milieu d'une ligne : on range dedans. Près d'un bord : on glisse entre deux.
                    if !dossier && self.bib[i].genre != Genre::Aimes && (0.22..0.78).contains(&f) { t.sur = Some(i); }
                    else { t.trou = if f < 0.5 { k } else { k + 1 }; }
                }
            }
            let min = self.bib.first().is_some_and(|c| c.genre == Genre::Aimes) as usize;
            t.trou = t.trou.clamp(min, n.max(min));
        }
        self.tenu = Some(t);
    }
    /// Pendant le geste : la colonne défile près de ses bords, et la pochette se redresse.
    pub fn suivre_geste(&mut self, dt: f32) {
        if !self.tient() { return; }
        let g = self.course(0);
        let (px, py) = self.souris;
        if px < g.x + g.l {
            let v = if py < g.y + 46. { -1. } else if py > g.y + g.h - 46. { 1. } else { 0. };
            if v != 0. { self.cible[0] = (self.cible[0] + v * 620. * dt).clamp(0., self.max[0]); self.viser(); }
        }
        if let Some(t) = &mut self.tenu { t.pente *= (-dt / 0.12).exp(); }
        let b = self.tout_r();
        self.animer(b, 160);
    }
    /// Décalage d'une ligne pour ouvrir la place de celle que l'on tient.
    pub fn decalage(&mut self, i: usize, zone: R) -> f32 {
        let c = match &self.tenu {
            Some(t) if t.actif && i != t.i => { let k = i - (i > t.i) as usize; ((k + (k >= t.trou) as usize) as f32 - i as f32) * PAS }
            _ => 0.,
        };
        self.a(9, i, c, zone)
    }
    pub fn deposer(&mut self) {
        let Some(t) = self.tenu.take() else { return };
        let uri = t.carte.uri.clone();
        if t.page {
            if let Vue::Dossier(id) = self.vue.clone() { self.rang.ranger(&uri, &id); self.dossier_change(&id); }
        } else if let Some(c) = t.sur.and_then(|i| self.bib.get(i)).cloned() {
            if c.genre == Genre::Dossier {
                self.rang.ranger(&uri, &c.uri);
                self.dossier_change(&c.uri);
                self.avis(format!("Moved to {}", c.nom));
            } else {
                let id = self.rang.creer(vec![c.uri, uri]);
                self.ouvrir_nouveau(id);
            }
        } else if t.trou != t.i && self.gauche().a(self.souris.0, self.souris.1) {
            let mut v: Vec<String> = self.bib.iter().map(|c| c.uri.clone()).filter(|u| *u != uri).collect();
            v.insert(t.trou.min(v.len()), uri);
            self.rang.ordre = v;
            self.rang.tri = 2;
        }
        // Les lignes sont déjà à l'écran là où la nouvelle liste les met.
        self.anims.retain(|k, _| k.0 != 9);
        self.rang.sauver();
        self.trier();
        let b = self.tout_r();
        self.animer(b, 200);
    }

    // ---------- dossiers ----------
    pub fn dedans(&self, id: &str) -> Vec<Carte> {
        self.rang.trouver(id).map(|d| d.dedans.iter().filter_map(|u| self.playlists.iter().find(|p| p.uri == *u).cloned()).collect()).unwrap_or_default()
    }
    pub fn nom_dossier(&self, id: &str) -> String {
        self.rang.trouver(id).map(|d| d.nom.trim()).filter(|n| !n.is_empty()).unwrap_or("New folder").into()
    }
    pub fn cartes_dossiers(&self) -> Vec<Carte> {
        self.rang.dossiers.iter().map(|d| {
            let n = self.dedans(&d.id).len();
            let sous = match n { 0 => "Empty folder".into(), 1 => "Folder . 1 playlist".into(), n => format!("Folder . {n} playlists") };
            Carte { genre: Genre::Dossier, uri: d.id.clone(), nom: self.nom_dossier(&d.id), sous, petite: String::new(), grande: String::new() }
        }).collect()
    }
    /// Un dossier neuf s'ouvre avec son nom prêt à être tapé.
    pub fn ouvrir_nouveau(&mut self, id: String) {
        self.rang.sauver();
        self.trier();
        self.aller(Vue::Dossier(id));
        self.nom.clear();
        self.champ = Champ::Nom;
        self.foyer();
    }
    /// Le contenu a changé : on oublie sa page, et on la refait si elle est ouverte.
    pub fn dossier_change(&mut self, id: &str) {
        self.memo.retain(|m| m.uri != id);
        self.rang.sauver();
        self.trier();
        if matches!(&self.vue, Vue::Dossier(v) if v == id) { self.ouverte = None; self.afficher(); }
    }
    pub fn supprimer_dossier(&mut self) {
        let Vue::Dossier(id) = self.vue.clone() else { return };
        // Deux clics : le premier demande confirmation.
        if !self.suppr.is_some_and(|t| t.elapsed().as_secs() < 4) {
            self.suppr = Some(Instant::now());
            return self.avis("Click again to delete this folder, its playlists stay".into());
        }
        self.suppr = None;
        self.rang.supprimer(&id);
        self.rang.sauver();
        self.trier();
        self.hist.retain(|v| !matches!(v, Vue::Dossier(d) if *d == id));
        if self.hist.is_empty() { self.hist.push(Vue::Accueil); }
        self.ici = self.hist.len() - 1;
        self.vue = self.hist[self.ici].clone();
        self.ouverte = None;
        self.afficher();
    }
    /// Lit les titres du dossier dans le désordre.
    pub fn jouer_dossier(&mut self) {
        let mut v: Vec<String> = self.pistes.iter().map(|p| p.uri.clone()).collect();
        if v.is_empty() { return; }
        let mut g = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1;
        for i in (1..v.len()).rev() {
            g ^= g << 13; g ^= g >> 7; g ^= g << 17;
            v.swap(i, (g % (i as u64 + 1)) as usize);
        }
        v.truncate(100);
        self.joue_trie = None;
        let _ = self.tx_jeu.send(Dem::Jouer { contexte: None, uri: None, uris: v });
    }

    // ---------- pochettes flottantes ----------
    fn bandeau_dossier(&self) -> R { let z = self.course(1); r(z.x, z.y - self.def[1], z.l, HAUT) }
    pub fn nom_zone(&self) -> R { let b = self.bandeau_dossier(); r(b.x + 28., b.y + 92., (b.l * 0.40 - 28.).max(200.), 62.) }
    /// Ajoute les albums de ces titres, jusqu'à `max` pochettes différentes.
    pub fn poser_flots(&mut self, v: &[Piste], max: usize) {
        if v.is_empty() { return; }
        let b = self.bandeau_dossier();
        let mut pris = 0;
        for i in 0..v.len() {
            if self.flots.len() >= 16 || pris >= max { break; }
            let p = &v[if v.len() % 7 == 0 { i } else { i * 7 % v.len() }];
            if p.grande.is_empty() || p.lien_album.is_empty() || self.flots.iter().any(|f| f.carte.grande == p.grande) { continue; }
            pris += 1;
            let n = self.flots.len() as f32;
            // Suite bien répartie : jamais deux pochettes au même endroit, sans avoir l'air rangées.
            self.flots.push(Flot {
                carte: Carte { genre: Genre::Album, uri: p.lien_album.clone(), nom: p.album.clone(), sous: format!("Album . {}", p.artistes), petite: p.petite.clone(), grande: p.grande.clone() },
                hx: part(0.12 + n * 0.7549), hy: part(0.55 + n * 0.5698), x: b.l * 0.70, y: HAUT * 0.5, vx: 0., vy: 0.,
                angle: (part(0.3 + n * 0.618) - 0.5) * 24., cote: (80. + 56. * part(0.9 + n * 0.414)).round(), gros: 0.,
            });
        }
        if pris > 0 { self.pose = Instant::now(); }
        self.minuterie();
    }
    /// Le bandeau ne vit que s'il se voit et que la fenêtre est devant ; il a toujours le temps de se déployer.
    pub fn flotte(&self) -> bool {
        self.visible && !self.mini() && matches!(self.vue, Vue::Dossier(_)) && !self.flots.is_empty() && (self.pose.elapsed().as_secs() < 4 || cfg!(feature = "film") || unsafe { GetForegroundWindow() } == self.h)
    }
    pub fn flotter(&mut self) {
        let dt = self.dernier_flot.elapsed().as_secs_f32().min(0.05);
        self.dernier_flot = Instant::now();
        if self.def[1] > HAUT { return; }
        let b = self.bandeau_dossier();
        self.temps += dt;
        let t = self.temps;
        let m = (self.souris.0 - b.x, self.souris.1 - b.y);
        let libre = self.choix.is_none() && !self.tient() && self.course(1).a(self.souris.0, self.souris.1);
        // La pochette visée le reste tant que la souris est dessus : pas d'hésitation entre deux qui se chevauchent.
        let dessus = |f: &Flot| (f.x - m.0).abs() < f.cote / 2. && (f.y - m.1).abs() < f.cote / 2.;
        let garde = self.vise_flot.filter(|&i| self.flots.get(i).is_some_and(dessus));
        self.vise_flot = if !libre { None } else { garde.or_else(|| self.flots.iter().rposition(dessus)) };
        let choisi = self.vise_flot;
        // Le regard et le son sont lissés : tout glisse, rien ne sursaute.
        let but = if libre { (m.0 - b.l / 2., m.1 - HAUT / 2.) } else { (0., 0.) };
        let k = 1. - (-dt / 0.55).exp();
        self.regard.0 += (but.0 - self.regard.0) * k;
        self.regard.1 += (but.1 - self.regard.1) * k;
        let niv = if self.l.joue { onde::niveau() } else { 0. };
        self.souffle += (niv - self.souffle) * (1. - (-dt / 0.7).exp());
        let (x0, l) = (b.l * 0.46, b.l * 0.49);
        let place = |f: &Flot| (x0 + f.hx * l, 62. + f.hy * (HAUT - 124.));
        let ancre = choisi.map(|i| place(&self.flots[i]));
        let regard = self.regard;
        for (i, f) in self.flots.iter_mut().enumerate() {
            let k = i as f32;
            let fond = f.cote / 136.; // les grandes sont plus proches : elles bougent davantage
            let h = place(f);
            let mut c = (h.0 + (t * 0.24 + k * 1.9).sin() * 9. * fond - regard.0 * 0.02 * fond, h.1 + (t * 0.31 + k * 2.7).cos() * 7. * fond - regard.1 * 0.03 * fond);
            // Autour de celle que l'on vise, les voisines s'écartent un peu.
            if let Some(a) = ancre.filter(|_| choisi != Some(i)) {
                let (dx, dy) = (h.0 - a.0, h.1 - a.1);
                let d = dx.hypot(dy).max(1.);
                if d < 160. { c.0 += dx / d * (160. - d) * 0.26; c.1 += dy / d * (160. - d) * 0.20; }
            }
            // Ressort amorti juste assez pour arriver sans rebond.
            for _ in 0..4 {
                let h = dt / 4.;
                f.vx += ((c.0 - f.x) * 13. - f.vx * 7.3) * h;
                f.vy += ((c.1 - f.y) * 13. - f.vy * 7.3) * h;
                f.x += f.vx * h;
                f.y += f.vy * h;
            }
            let g = (choisi == Some(i)) as u8 as f32;
            f.gros += (g - f.gros) * (1. - (-dt / 0.20).exp());
        }
        self.peindre(Some(b.coupe(&self.course(1))));
    }

    pub fn page_dossier(&mut self, id: &str, z: R, haut: f32) -> f32 {
        let b = r(z.x, haut, z.l, HAUT);
        let niv = self.souffle;
        let flots = std::mem::take(&mut self.flots);
        let mut ordre: Vec<usize> = (0..flots.len()).collect();
        ordre.sort_by(|&i, &j| flots[i].gros.total_cmp(&flots[j].gros));
        for &i in &ordre {
            let f = &flots[i];
            let (cx, cy) = (b.x + f.x, b.y + f.y);
            let e = r(cx - f.cote / 2., cy - f.cote / 2., f.cote, f.cote);
            let g = grossir(e, 1. + 0.12 * f.gros + 0.03 * niv * (f.cote / 136.));
            self.d.tourner(cx, cy, f.angle * (1. - f.gros) + (self.temps * 0.2 + i as f32).sin() * 1.3);
            self.d.op = 1.;
            self.d.boite(r(g.x + 1., g.y + 5., g.l, g.h), 8., noir(0.26));
            self.pochette(&f.carte.grande, f.cote, g, 7.);
            self.d.droit();
            self.hit(e, z, Act::Carte(f.carte.clone()));
            if f.gros > 0.05 {
                self.d.op = f.gros;
                let l = (self.d.largeur(&f.carte.nom, 15., 1) + 22.).min(260.);
                let bt = r((cx - l / 2.).min(z.x + z.l - l - 8.), (g.y + g.h + 6.).min(z.y + z.h - 30.), l, 26.);
                self.d.boite(bt, 6., (0.05, 0.065, 0.08, 0.92));
                self.d.texte(&f.carte.nom, r(bt.x + 11., bt.y, bt.l - 20., bt.h), 15., 1, Al::G, BLANC);
            }
        }
        self.flots = flots;
        // Nom, à gauche.
        let dy = self.entre(0);
        let dans = self.dedans(id);
        let bn = self.nom_zone();
        let bn = r(bn.x, bn.y + dy, bn.l, bn.h);
        self.d.texte("Folder", r(bn.x + 8., bn.y - 26., bn.l, 24.), 16., 1, Al::G, self.accent);
        let on = self.champ == Champ::Nom;
        let op = self.d.op;
        let s = self.a(22, 12, if on { 1. } else if self.sur(&bn) { 0.6 } else { 0. }, bn);
        self.d.boite(bn, 7., blanc(0.10 * s));
        self.hit(bn, z, Act::Champ(Champ::Nom));
        let t = if on { self.nom.clone() } else { self.nom_dossier(id) };
        self.champ_texte(&t, "Name this folder", on, r(bn.x + 8., bn.y, bn.l - 16., bn.h), if bn.l > 330. { 44. } else { 34. }, 2);
        let titres: u32 = dans.iter().filter_map(|c| c.sous.strip_prefix("Playlist . ")?.split(' ').next()?.parse::<u32>().ok()).sum();
        let s = match dans.len() { 0 => "Empty for now".into(), 1 => format!("1 playlist . {titres} songs"), n => format!("{n} playlists . {titres} songs") };
        self.d.texte(&s, r(bn.x + 8., bn.y + 62., bn.l, 28.), 18., 0, Al::G, blanc(0.75));
        self.d.op = op;
        let yb = bn.y + 130.;
        let mut x = bn.x + 8.;
        if !dans.is_empty() {
            self.bouton_lecture(x + 27., yb, 27., 51, false, Act::JouerDossier, z);
            self.d.texte("Shuffle", r(x + 68., yb - 18., 90., 36.), 19., 1, Al::G, BLANC);
            x += 168.;
        }
        self.bouton(0xE74D, x + 12., yb, 16., Act::SupprimerDossier, 52, None, z);
        self.d.op = 1.;
        let mut y = haut + HAUT + 10.;
        if dans.is_empty() {
            let v = r(z.x + 36., y, z.l - 72., 150.);
            self.d.boite(v, 8., blanc(0.05));
            self.d.texte("Drag playlists here from the left", v, 19., 1, Al::C, blanc(0.7));
            y += 170.;
        } else {
            let v = std::mem::take(&mut self.cartes);
            y += self.cartes(&v, z, y);
            self.cartes = v;
        }
        if self.tenu.as_ref().is_some_and(|t| t.actif && t.page) {
            self.d.boite(z, 8., alpha(self.accent, 0.14));
        }
        y - haut + 20.
    }

    /// Icône d'un dossier : ses pochettes en éventail, qui s'ouvre au survol.
    pub fn eventail(&mut self, c: &Carte, base: f32, b: R, grande: bool) {
        let k = std::mem::take(&mut self.ouvre);
        let v: Vec<Carte> = self.dedans(&c.uri).into_iter().take(3).collect();
        if v.is_empty() {
            self.d.boite(b, 5., blanc(0.10));
            return self.d.icone(0xE8B7, b.x + b.l / 2., b.y + b.h / 2., base * 0.42, blanc(0.7));
        }
        let (n, t) = (v.len(), (base * 0.72).round());
        let e = t * b.l / base;
        for j in (0..n).rev() {
            let d = j as f32 - (n as f32 - 1.) / 2.;
            let (cx, cy) = (b.x + b.l / 2. + d * b.l * (0.13 + 0.10 * k), b.y + b.h / 2. + d.abs() * b.l * 0.03);
            self.d.tourner(cx, cy, d * (9. + 9. * k));
            self.pochette(if grande { &v[j].grande } else { &v[j].petite }, t, r(cx - e / 2., cy - e / 2., e, e), 4.);
            self.d.droit();
        }
    }
    /// La playlist tenue suit la souris, penchée par le mouvement.
    pub fn fantome(&mut self) {
        let Some((c, pente, sur)) = self.tenu.as_ref().filter(|t| t.actif).map(|t| (t.carte.clone(), t.pente, t.sur.is_some() || t.page)) else { return };
        let (x, y) = self.souris;
        let k = self.a(22, 13, sur as u8 as f32, r(0., 0., 1., 1.));
        let e = 54. * (1.12 - 0.30 * k);
        self.d.tourner(x, y, pente);
        let b = r(x - e / 2., y - e / 2., e, e);
        self.d.op = 0.96;
        self.d.boite(r(b.x + 2., b.y + 7., e, e), 7., noir(0.35));
        self.vignette(&c, 54., b, false);
        self.d.droit();
        let l = (self.d.largeur(&c.nom, 16., 1) + 24.).min(240.);
        self.d.op = 0.96 * (1. - k);
        let bt = r(x + e / 2. + 10., y - 15., l, 30.);
        self.d.boite(bt, 6., (0.05, 0.065, 0.08, 0.92));
        self.d.texte(&c.nom, r(bt.x + 12., bt.y, l - 20., 30.), 16., 1, Al::G, BLANC);
        self.d.op = 1.;
    }
}
