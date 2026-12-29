//! Le disque du logo, pixel par pixel : il se forme à l'ouverture et s'écarte au survol.
use crate::dessin::*;
use crate::image;

static DISQUE: &[u8] = include_bytes!("../assets/disque.png");
const VOL: f32 = 820.; // durée du vol d'un pixel, en millisecondes
const RETARD: f32 = 260.;
pub const FORME: f32 = VOL + RETARD; // le dernier pixel arrive ici
pub const FIN: f32 = FORME + 420.;

struct Grain { x: f32, y: f32, dx: f32, dy: f32, retard: f32, c: C } // place dans un disque de côté 1, centré sur zéro
pub struct Grains { v: Vec<Grain>, pas: f32 }

impl Grains {
    /// Le disque découpé en `n` x `n` (52 : un grain par pixel du dessin d'origine).
    pub fn nouveau(n: u32) -> Self {
        let mut g = 0x9E37_79B9u32;
        let mut hasard = move || { g ^= g << 13; g ^= g >> 17; g ^= g << 5; g as f32 / u32::MAX as f32 };
        let mut v = vec![];
        if let Some(p) = image::interne(DISQUE, n) {
            for (i, c) in p.d.chunks_exact(4).enumerate().filter(|(_, c)| c[3] > 110) {
                let a = c[3] as f32;
                let (angle, rayon) = (hasard() * std::f32::consts::TAU, 0.54 + hasard() * 0.54);
                v.push(Grain {
                    x: ((i as u32 % n) as f32 + 0.5) / n as f32 - 0.5, y: ((i as u32 / n) as f32 + 0.5) / n as f32 - 0.5,
                    dx: angle.cos() * rayon, dy: angle.sin() * rayon, retard: hasard() * RETARD,
                    c: (c[2] as f32 / a, c[1] as f32 / a, c[0] as f32 / a, 1.),
                });
            }
        }
        Grains { v, pas: 1. / n as f32 }
    }
    fn un(&self, d: &Dessin, x: f32, y: f32, e: f32, c: C, op: f32) { d.boite(r(x - e / 2., y - e / 2., e, e), 0., (c.0, c.1, c.2, op)); }

    /// Les pixels volent vers leur place. `ms` : temps écoulé depuis le début.
    pub fn arrivee(&self, d: &Dessin, cx: f32, cy: f32, cote: f32, ms: f32) {
        d.tourner(cx, cy, 0.); // sans calage sur l'écran : le vol reste fluide
        for g in &self.v {
            let u = ((ms - g.retard) / VOL).min(1.);
            if u <= 0. { continue; }
            let e = 1. - (1. - u).powi(3);
            let (x, y) = (g.dx + (g.x - g.dx) * e, g.dy + (g.y - g.dy) * e);
            self.un(d, cx + x * cote, cy + y * cote, self.pas * cote * (0.8 + 0.26 * e), g.c, (u * 2.2).min(1.));
        }
        d.droit();
    }
    /// Les pixels s'écartent de `k` (0 à 1), chacun à sa façon, surtout ceux du bord.
    pub fn ecarter(&self, d: &Dessin, cx: f32, cy: f32, cote: f32, k: f32) {
        d.tourner(cx, cy, 0.);
        for g in &self.v {
            let bord = (g.x.hypot(g.y) * 2.).min(1.).powi(3);
            let f = k * (0.04 + 0.42 * bord * (g.retard / RETARD).powi(3));
            self.un(d, cx + (g.x * (1. + f) + g.dx * f * 0.25) * cote, cy + (g.y * (1. + f) + g.dy * f * 0.25) * cote, self.pas * cote * 1.06, g.c, 1. - 0.45 * k * bord * g.retard / RETARD);
        }
        d.droit();
    }
    /// Quelques pixels se détachent du bord et s'effacent en montant. `t` : secondes.
    pub fn poussiere(&self, d: &Dessin, cx: f32, cy: f32, cote: f32, t: f32, op: f32) {
        if self.v.is_empty() { return; }
        d.tourner(cx, cy, 0.);
        for j in 0..11 {
            let (a, k) = (j as f32, t * (0.085 + 0.006 * (j % 4) as f32) + j as f32 * 0.618);
            let (p, tour) = (k.fract(), k.floor());
            let g = &self.v[((a * 131. + tour * 57.) as usize * 37) % self.v.len()];
            let angle = (a * 2.4 + tour * 1.3).sin() * 1.25 - 0.25;
            let l = cote * (0.47 + p * (0.55 + 0.25 * (a * 1.7).sin()));
            let (x, y) = (cx + angle.cos() * l, cy + angle.sin() * l * 0.8 - p * cote * 0.12);
            let e = cote * (0.055 - 0.025 * p);
            self.un(d, x, y, e, g.c, op * (p * std::f32::consts::PI).sin().powf(0.8) * 0.85);
        }
        d.droit();
    }
}
