//! Une corde tendue, fixée aux deux bouts : équation des ondes, avec amortissement.
pub const N: usize = 120;
const PAS: f32 = 1. / 300.; // durée d'un pas de calcul ; l'onde traverse la corde en un peu moins d'une seconde
const TENSION: f32 = 0.25; // stable tant que c'est inférieur à 1

pub struct Corde { pub y: [f32; N], v: [f32; N], reste: f32, sens: f32, elan: f32, ou: f32, depuis: f32 }

impl Corde {
    pub fn nouvelle() -> Self { Corde { y: [0.; N], v: [0.; N], reste: 0., sens: 1., elan: 0., ou: 0., depuis: 9. } }

    /// Pousse la corde en `x` (0 à 1), sur une bosse large et ronde. `f` vaut à peu près la hauteur de l'onde, en pixels.
    pub fn pincer(&mut self, x: f32, f: f32) {
        let c = (x * N as f32).clamp(14., N as f32 - 15.);
        for (i, v) in self.v.iter_mut().enumerate().take(N - 1).skip(1) { *v += f / 15. * (-((i as f32 - c) / 7.).powi(2) / 2.).exp(); }
    }
    /// Attaque sonore : la force est gardée puis rendue en douceur, un coup vers le haut, un coup vers le bas.
    pub fn frapper(&mut self, x: f32, f: f32) {
        if self.depuis > 0.24 && self.elan < 0.6 { self.sens = -self.sens; self.depuis = 0.; }
        self.elan = (self.elan + f).min(4.5);
        self.ou = x;
    }

    /// Avance de `dt` secondes ; `tenue` : point tenu par la souris (position, hauteur).
    pub fn avancer(&mut self, dt: f32, tenue: Option<(f32, f32)>) {
        self.reste = (self.reste + dt).min(0.06);
        while self.reste >= PAS {
            self.reste -= PAS;
            self.depuis += PAS;
            if self.elan > 0.01 { let d = self.elan * 0.05; self.elan -= d; self.pincer(self.ou, d * self.sens); }
            let (y, v) = (self.y, self.v);
            for i in 1..N - 1 {
                let courbe = y[i - 1] - 2. * y[i] + y[i + 1];
                let frein = v[i - 1] - 2. * v[i] + v[i + 1]; // use d'abord les petites vibrations
                self.v[i] = (v[i] + TENSION * courbe + 0.06 * frein) * 0.991;
            }
            if let Some((x, h)) = tenue {
                let c = ((x * N as f32) as usize).clamp(3, N - 4);
                self.v[c] = (h - self.y[c]) * 0.3;
            }
            for i in 1..N - 1 { self.y[i] = (self.y[i] + self.v[i]).clamp(-40., 40.); }
        }
    }
    pub fn bouge(&self) -> bool { self.elan > 0.05 || self.y.iter().chain(&self.v).any(|v| v.abs() > 0.05) }
    pub fn hauteur(&self, x: f32) -> f32 {
        let p = (x.clamp(0., 1.) * (N - 1) as f32).min(N as f32 - 1.001);
        let (i, k) = (p as usize, p.fract());
        self.y[i] + (self.y[i + 1] - self.y[i]) * k
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_puis_immobile() {
        let mut c = Corde::nouvelle();
        let mut haut = 0f32;
        for i in 0..1200 { if i % 8 == 0 { c.frapper(0.4, 6.); } c.avancer(1. / 60., None); haut = c.y.iter().fold(haut, |a, b| a.max(b.abs())); }
        assert!(haut.is_finite() && haut > 2. && haut < 30., "hauteur {haut}");
        assert_eq!((c.y[0], c.y[N - 1]), (0., 0.));
        for _ in 0..360 { c.avancer(1. / 60., None); }
        assert!(!c.bouge());
    }
    #[test]
    fn suit_la_souris() {
        let mut c = Corde::nouvelle();
        for _ in 0..120 { c.avancer(1. / 60., Some((0.5, 10.))); }
        assert!((c.hauteur(0.5) - 10.).abs() < 1.5, "{}", c.hauteur(0.5));
    }
    /// Un battement régulier donne une onde visible mais douce : quelques pixels, sans angle.
    #[test]
    fn souple_sur_un_rythme() {
        let mut c = Corde::nouvelle();
        let (mut haut, mut angle) = (0f32, 0f32);
        for i in 0..1200 {
            if i % 30 == 0 { c.frapper(0.4, 2.6); }
            c.avancer(1. / 60., None);
            haut = c.y.iter().fold(haut, |m, v| m.max(v.abs()));
            angle = c.y.windows(3).fold(angle, |m, w| m.max((w[0] - 2. * w[1] + w[2]).abs()));
        }
        println!("hauteur {haut:.2} angle {angle:.3}");
        assert!(haut > 1.5 && haut < 5. && angle < 0.25);
    }
}
