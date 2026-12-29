//! Petite couche au-dessus de Direct2D, en rendu logiciel : le pilote graphique n'est pas chargé.
use crate::image::Pixels;
use std::collections::HashMap;
use windows::core::*;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::HDC;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R { pub x: f32, pub y: f32, pub l: f32, pub h: f32 }
pub fn r(x: f32, y: f32, l: f32, h: f32) -> R { R { x, y, l, h } }
impl R {
    pub fn a(&self, x: f32, y: f32) -> bool { x >= self.x && x < self.x + self.l && y >= self.y && y < self.y + self.h }
    pub fn touche(&self, o: &R) -> bool { self.x < o.x + o.l && o.x < self.x + self.l && self.y < o.y + o.h && o.y < self.y + self.h }
    pub fn contient(&self, o: &R) -> bool { o.x >= self.x && o.y >= self.y && o.x + o.l <= self.x + self.l && o.y + o.h <= self.y + self.h }
    pub fn union(&self, o: &R) -> R {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        r(x, y, (self.x + self.l).max(o.x + o.l) - x, (self.y + self.h).max(o.y + o.h) - y)
    }
    pub fn coupe(&self, o: &R) -> R {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        r(x, y, ((self.x + self.l).min(o.x + o.l) - x).max(0.0), ((self.y + self.h).min(o.y + o.h) - y).max(0.0))
    }
    fn d(&self) -> D2D_RECT_F { D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.l, bottom: self.y + self.h } }
}
pub type C = (f32, f32, f32, f32);
pub const BLANC: C = (1., 1., 1., 1.);
pub fn blanc(a: f32) -> C { (1., 1., 1., a) }
pub fn noir(a: f32) -> C { (0.02, 0.05, 0.07, a) }
fn col(c: C) -> D2D1_COLOR_F { D2D1_COLOR_F { r: c.0, g: c.1, b: c.2, a: c.3 } }

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Al { G, C, D }

pub struct Dessin {
    pub rt: ID2D1DCRenderTarget,
    pub usine: ID2D1Factory,
    dw: IDWriteFactory5,
    polices: IDWriteFontCollection1,
    formats: HashMap<(u32, u8, Al), IDWriteTextFormat>,
    pinceau: ID2D1SolidColorBrush,
    pub zone: R,
    pub op: f32, // opacité de tout ce qui est dessiné, pour les fondus
    pub z: f32,
    base: Matrix3x2,
    libre: std::cell::Cell<bool>, // dessin tourné : le caler sur les pixels le ferait trembler
}

fn polices(dw: &IDWriteFactory5) -> Result<IDWriteFontCollection1> {
    static F: [&[u8]; 3] = [include_bytes!("../assets/AbhayaLibre-Medium.ttf"),
        include_bytes!("../assets/AbhayaLibre-SemiBold.ttf"), include_bytes!("../assets/AbhayaLibre-Bold.ttf")];
    unsafe {
        let c = dw.CreateInMemoryFontFileLoader()?;
        dw.RegisterFontFileLoader(&c)?;
        let b: IDWriteFontSetBuilder1 = dw.CreateFontSetBuilder()?;
        for f in F {
            b.AddFontFile(&c.CreateInMemoryFontFileReference(dw, f.as_ptr() as *const _, f.len() as u32, None)?)?;
        }
        dw.CreateFontCollectionFromFontSet(&b.CreateFontSet()?)
    }
}

impl Dessin {
    pub fn nouveau() -> Result<Self> {
        unsafe {
            let usine: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let rt = usine.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0, dpiY: 96.0, ..Default::default()
            })?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let dw: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let polices = polices(&dw)?;
            let pinceau = rt.CreateSolidColorBrush(&col(BLANC), None)?;
            Ok(Dessin { rt, usine, dw, polices, formats: HashMap::new(), pinceau, zone: R::default(), op: 1., z: 1., base: Matrix3x2::identity(), libre: std::cell::Cell::new(false) })
        }
    }

    pub fn debut(&mut self, dc: HDC, px: RECT, z: f32) -> Result<()> {
        self.z = z;
        self.op = 1.;
        self.zone = r(px.left as f32 / z, px.top as f32 / z, (px.right - px.left) as f32 / z, (px.bottom - px.top) as f32 / z);
        unsafe {
            self.rt.BindDC(dc, &px)?;
            self.rt.BeginDraw();
            self.base = Matrix3x2 { M11: z, M12: 0., M21: 0., M22: z, M31: -px.left as f32, M32: -px.top as f32 };
            self.rt.SetTransform(&self.base);
            self.rt.Clear(Some(&col((0., 0., 0., 0.))));
        }
        Ok(())
    }
    /// Ce qui suit est tourné de `deg` degrés autour de (x, y), jusqu'à `droit`.
    pub fn tourner(&self, x: f32, y: f32, deg: f32) {
        self.libre.set(true);
        let (s, c) = deg.to_radians().sin_cos();
        let (z, b) = (self.base.M11, &self.base);
        let (tx, ty) = (x - x * c + y * s, y - x * s - y * c);
        unsafe { self.rt.SetTransform(&Matrix3x2 { M11: c * z, M12: s * z, M21: -s * z, M22: c * z, M31: tx * z + b.M31, M32: ty * z + b.M32 }); }
    }
    pub fn droit(&self) { self.libre.set(false); unsafe { self.rt.SetTransform(&self.base) } }
    pub fn fin(&self) -> Result<()> { unsafe { self.rt.EndDraw(None, None) } }

    fn p(&self, c: C) -> &ID2D1SolidColorBrush { unsafe { self.pinceau.SetColor(&col((c.0, c.1, c.2, c.3 * self.op))) }; &self.pinceau }
    /// Cale un rectangle sur les pixels de l'écran, pour des bords nets.
    pub fn cale(&self, b: R) -> R {
        if self.libre.get() { return b; }
        let k = |v: f32| (v * self.z).round() / self.z;
        let (x, y) = (k(b.x), k(b.y));
        r(x, y, k(b.x + b.l) - x, k(b.y + b.h) - y)
    }
    fn rr(b: R, ray: f32) -> D2D1_ROUNDED_RECT { D2D1_ROUNDED_RECT { rect: b.d(), radiusX: ray, radiusY: ray } }

    pub fn boite(&self, b: R, ray: f32, c: C) {
        if c.3 * self.op < 0.004 || !b.touche(&self.zone) { return; }
        unsafe { if ray == 0. { self.rt.FillRectangle(&self.cale(b).d(), self.p(c)) } else { self.rt.FillRoundedRectangle(&Self::rr(self.cale(b), ray), self.p(c)) } }
    }
    pub fn rond(&self, x: f32, y: f32, ray: f32, c: C) {
        unsafe { self.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: ray, radiusY: ray }, self.p(c)) }
    }
    /// Lueur ronde, pleine au centre et nulle au bord.
    pub fn halo(&self, x: f32, y: f32, ray: f32, c: C) {
        unsafe {
            let s = [(0., 1.), (0.35, 0.62), (0.7, 0.16), (1., 0.)].map(|(p, a)| D2D1_GRADIENT_STOP { position: p, color: col((c.0, c.1, c.2, c.3 * a * self.op)) });
            let Ok(a) = self.rt.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: ray, radiusY: ray };
            let pr = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: e.point, gradientOriginOffset: D2D_POINT_2F::default(), radiusX: ray, radiusY: ray };
            if let Ok(g) = self.rt.CreateRadialGradientBrush(&pr, None, &a) { self.rt.FillEllipse(&e, &g); }
        }
    }
    pub fn degrade(&self, b: R, ray: f32, haut: C, bas: C) {
        unsafe {
            let s = [D2D1_GRADIENT_STOP { position: 0., color: col((haut.0, haut.1, haut.2, haut.3 * self.op)) }, D2D1_GRADIENT_STOP { position: 1., color: col((bas.0, bas.1, bas.2, bas.3 * self.op)) }];
            let Ok(a) = self.rt.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let pr = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: b.x, y: b.y }, endPoint: D2D_POINT_2F { x: b.x, y: b.y + b.h } };
            if let Ok(g) = self.rt.CreateLinearGradientBrush(&pr, None, &a) { self.rt.FillRoundedRectangle(&Self::rr(b, ray), &g); }
        }
    }
    pub fn bitmap(&self, p: &Pixels) -> Option<ID2D1Bitmap> { self.bitmap_brut(p.l, p.h, &p.d) }
    pub fn bitmap_brut(&self, l: u32, h: u32, d: &[u8]) -> Option<ID2D1Bitmap> {
        unsafe {
            self.rt.CreateBitmap(D2D_SIZE_U { width: l, height: h }, Some(d.as_ptr() as *const _), l * 4, &D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96., dpiY: 96.,
            }).ok()
        }
    }
    /// Remplit `b` avec l'image étirée sur `cible` (identiques pour une pochette, l'écran entier pour le verre).
    pub fn image(&self, bm: &ID2D1Bitmap, cible: R, b: R, ray: f32, op: f32) {
        if !b.touche(&self.zone) { return; }
        unsafe {
            let t = bm.GetSize();
            let pr = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
            let pb = D2D1_BRUSH_PROPERTIES { opacity: op * self.op, transform: Matrix3x2 { M11: cible.l / t.width, M12: 0., M21: 0., M22: cible.h / t.height, M31: cible.x, M32: cible.y } };
            if let Ok(br) = self.rt.CreateBitmapBrush(bm, Some(&pr), Some(&pb)) { self.rt.FillRoundedRectangle(&Self::rr(b, ray), &br); }
        }
    }

    /// Graisses : 0 à 2 pour Abhaya Libre, 9 pour les icônes de Windows, 8 pour une police droite.
    fn format(&mut self, taille: f32, g: u8, al: Al) -> Result<IDWriteTextFormat> {
        let cle = ((taille * 10.) as u32, g, al);
        if let Some(f) = self.formats.get(&cle) { return Ok(f.clone()); }
        unsafe {
            let poids = match g { 0 => DWRITE_FONT_WEIGHT_MEDIUM, 1 => DWRITE_FONT_WEIGHT_SEMI_BOLD, 9 => DWRITE_FONT_WEIGHT_NORMAL, _ => DWRITE_FONT_WEIGHT_BOLD };
            let (nom, coll): (_, Option<IDWriteFontCollection>) = match g {
                9 => (w!("Segoe Fluent Icons"), None),
                8 => (w!("Segoe UI"), None),
                _ => (w!("Abhaya Libre"), Some(self.polices.cast()?)),
            };
            let f = self.dw.CreateTextFormat(nom, coll.as_ref(), poids, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, taille, w!("en-us"))?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            f.SetTextAlignment(match al { Al::G => DWRITE_TEXT_ALIGNMENT_LEADING, Al::C => DWRITE_TEXT_ALIGNMENT_CENTER, Al::D => DWRITE_TEXT_ALIGNMENT_TRAILING })?;
            if g != 9 {
                let s = self.dw.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &s)?;
            }
            self.formats.insert(cle, f.clone());
            Ok(f)
        }
    }
    pub fn texte(&mut self, s: &str, b: R, taille: f32, g: u8, al: Al, c: C) {
        if !b.touche(&self.zone) || s.is_empty() || self.op < 0.01 { return; }
        let Ok(f) = self.format(taille, g, al) else { return };
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.rt.DrawText(&u, &f, &b.d(), self.p(c), D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL) }
    }
    pub fn largeur(&mut self, s: &str, taille: f32, g: u8) -> f32 {
        let Ok(f) = self.format(taille, g, Al::G) else { return 0. };
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let mut m = DWRITE_TEXT_METRICS::default();
            if let Ok(l) = self.dw.CreateTextLayout(&u, &f, 4000., 100.) { let _ = l.GetMetrics(&mut m); }
            m.widthIncludingTrailingWhitespace
        }
    }
    pub fn icone(&mut self, code: u32, x: f32, y: f32, taille: f32, c: C) {
        let s = char::from_u32(code).unwrap_or(' ').to_string();
        self.texte(&s, r(x - taille, y - taille, taille * 2., taille * 2.), taille, 9, Al::C, c);
    }
    pub fn clip(&self, b: R) { unsafe { self.rt.PushAxisAlignedClip(&b.d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) } }
    pub fn declip(&self) { unsafe { self.rt.PopAxisAlignedClip() } }

    /// Pose un calque de la taille de la fenêtre, pixel pour pixel.
    pub fn calque(&self, bm: &ID2D1Bitmap, z: f32) {
        unsafe {
            let (t, b) = (bm.GetSize(), self.zone);
            let src = D2D_RECT_F { left: (b.x * z).round(), top: (b.y * z).round(), right: ((b.x + b.l) * z).round().min(t.width), bottom: ((b.y + b.h) * z).round().min(t.height) };
            // Large d'un seul pixel : la colonne est étirée sur toute la largeur.
            let (g, d, src) = if t.width < 2. { (b.x, b.x + b.l, D2D_RECT_F { left: 0., right: 1., ..src }) } else { (src.left / z, src.right / z, src) };
            let dst = D2D_RECT_F { left: g, top: src.top / z, right: d, bottom: src.bottom / z };
            self.rt.DrawBitmap(bm, Some(&dst), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, Some(&src));
        }
    }

    /// Comme `clip`, mais le contenu s'efface en douceur aux bords (0 = bord net, 1 = fondu complet).
    pub fn voile(&self, b: R, haut: f32, bas: f32) {
        unsafe {
            let k = (34. / b.h).min(0.4);
            let st = |p: f32, a: f32| D2D1_GRADIENT_STOP { position: p, color: col(blanc(a)) };
            let s = [st(0., 1. - haut), st(k, 1.), st(1. - k, 1.), st(1., 1. - bas)];
            let pr = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: 0., y: b.y }, endPoint: D2D_POINT_2F { x: 0., y: b.y + b.h } };
            let g = self.rt.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .and_then(|a| self.rt.CreateLinearGradientBrush(&pr, None, &a)).and_then(|g| g.cast::<ID2D1Brush>()).ok();
            let mut l = D2D1_LAYER_PARAMETERS {
                contentBounds: b.d(), geometricMask: std::mem::ManuallyDrop::new(None), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(), opacity: 1., opacityBrush: std::mem::ManuallyDrop::new(g), layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            self.rt.PushLayer(&l, None);
            std::mem::ManuallyDrop::drop(&mut l.opacityBrush);
        }
    }
    pub fn devoile(&self) { unsafe { self.rt.PopLayer() } }

    /// Forme pleine, points donnés autour de (0, 0).
    pub fn forme(&self, pts: &[(f32, f32)], x: f32, y: f32, c: C) {
        unsafe {
            let Ok(g) = self.usine.CreatePathGeometry() else { return };
            let Ok(s) = g.Open() else { return };
            let v: Vec<_> = pts.iter().map(|p| D2D_POINT_2F { x: p.0 + x, y: p.1 + y }).collect();
            s.BeginFigure(v[0], D2D1_FIGURE_BEGIN_FILLED);
            s.AddLines(&v[1..]);
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = s.Close();
            self.rt.FillGeometry(&g, self.p(c), None);
        }
    }
    /// Ligne continue passant par les points donnés.
    pub fn trace(&self, pts: &[(f32, f32)], e: f32, c: C) {
        unsafe {
            let Ok(g) = self.usine.CreatePathGeometry() else { return };
            let Ok(s) = g.Open() else { return };
            let v: Vec<_> = pts.iter().map(|p| D2D_POINT_2F { x: p.0, y: p.1 }).collect();
            s.BeginFigure(v[0], D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddLines(&v[1..]);
            s.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = s.Close();
            self.rt.DrawGeometry(&g, self.p(c), e, None);
        }
    }
}
