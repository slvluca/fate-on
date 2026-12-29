//! L'horloge des animations. Pour la vidéo, elle avance d'une image à la fois au lieu de suivre le temps réel.
#[cfg(not(feature = "film"))]
pub use std::time::Instant;
#[cfg(not(feature = "film"))]
#[inline]
pub fn gele() -> bool { false }

#[cfg(feature = "film")]
pub use film::*;
#[cfg(feature = "film")]
mod film {
    use std::ops::{Add, Sub};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
    use std::time::Duration;
    static HEURE: AtomicU64 = AtomicU64::new(1_000_000_000); // microsecondes
    static GELE: AtomicBool = AtomicBool::new(false);
    pub fn regler(s: f64) { HEURE.store(1_000_000_000 + (s * 1e6) as u64, Relaxed); }
    /// Gelé : les calculs avancent sans rien dessiner.
    pub fn geler(oui: bool) { GELE.store(oui, Relaxed); }
    pub fn gele() -> bool { GELE.load(Relaxed) }

    #[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
    pub struct Instant(Duration);
    impl Instant {
        pub fn now() -> Self { Instant(Duration::from_micros(HEURE.load(Relaxed))) }
        pub fn elapsed(&self) -> Duration { Self::now().0.saturating_sub(self.0) }
    }
    impl Add<Duration> for Instant { type Output = Self; fn add(self, d: Duration) -> Self { Instant(self.0 + d) } }
    impl Sub<Duration> for Instant { type Output = Self; fn sub(self, d: Duration) -> Self { Instant(self.0.saturating_sub(d)) } }
}
