//! L'ouverture : le disque se forme pixel par pixel sur le bureau, puis la fenêtre prend sa place.
use super::*;
#[cfg(not(feature = "film"))]
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[cfg(not(feature = "film"))]
const L: f32 = 520.;
#[cfg(not(feature = "film"))]
const H: f32 = 520.;
#[cfg(not(feature = "film"))]
const COTE: f32 = 168.;

impl App {
    /// Une image de l'ouverture, `ms` après son début, centrée sur (cx, cy).
    pub fn image_ouverture(d: &mut Dessin, g: &Grains, net: &Option<ID2D1Bitmap>, cx: f32, cy: f32, cote: f32, ms: f32, op: f32) {
        d.op = op;
        if ms < FORME + 160. { g.arrivee(d, cx, cy, cote, ms); }
        // Le disque net prend le relais pendant que les derniers pixels arrivent.
        if let Some(b) = net.as_ref().filter(|_| ms > FORME - 160.) {
            let e = r(cx - cote / 2., cy - cote / 2., cote, cote);
            d.image(b, e, e, 0., ((ms - FORME + 160.) / 320.).min(1.));
        }
        d.op = 1.;
    }

    #[cfg(not(feature = "film"))]
    /// Joue l'ouverture au centre de la future fenêtre ; `pret` montre celle-ci avant le fondu final.
    pub fn ouverture(&mut self, pret: impl FnOnce()) {
        let mut pret = Some(pret);
        let z = self.dpi;
        let (l, h) = ((L * z) as i32, (H * z) as i32);
        let (x, y) = (self.pos.0 + (self.px.0 - l) / 2, self.pos.1 + (self.px.1 - h) / 2);
        unsafe {
            let f = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE, w!("Static"), None, WS_POPUP, x, y, l, h, None, None, None, None);
            let dc = CreateCompatibleDC(None);
            let i = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: l, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let dib = CreateDIBSection(dc, &i, DIB_RGB_COLORS, &mut bits, None, 0);
            if let (Ok(f), Ok(dib)) = (f, dib) {
                let vieux = SelectObject(dc, dib);
                let g = Grains::nouveau(52);
                let t = (COTE * z).round() as u32;
                let net = image::interne(crate::logo(t), t).and_then(|p| self.d.bitmap(&p));
                let debut = std::time::Instant::now();
                loop {
                    let ms = debut.elapsed().as_secs_f32() * 1000.;
                    if ms > FIN { if let Some(p) = pret.take() { p(); } }
                    let op = (1. - (ms - FIN - 40.) / 300.).clamp(0., 1.);
                    if op <= 0. || self.d.debut(dc, RECT { left: 0, top: 0, right: l, bottom: h }, z).is_err() { break; }
                    Self::image_ouverture(&mut self.d, &g, &net, L / 2., H / 2., COTE, ms, op);
                    if self.d.fin().is_err() { break; }
                    let _ = UpdateLayeredWindow(f, None, Some(&POINT { x, y }), Some(&SIZE { cx: l, cy: h }), dc, Some(&POINT::default()), COLORREF(0),
                        Some(&BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 }), ULW_ALPHA);
                    let _ = ShowWindow(f, SW_SHOWNOACTIVATE);
                    // Un clic passe l'animation.
                    if ms < FIN && GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 && ms > 250. && pret.is_some() { break; }
                    std::thread::sleep(Duration::from_millis(6));
                }
                SelectObject(dc, vieux);
                let _ = DeleteObject(dib);
                let _ = DestroyWindow(f);
            }
            let _ = DeleteDC(dc);
        }
        if let Some(p) = pret { p(); }
    }
}
