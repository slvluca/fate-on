//! Décodage des images par Windows (WIC), réduites tout de suite à la taille affichée.
use crate::{envoyer, net, Evt};
use std::sync::mpsc::{channel, Sender};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;

pub struct Pixels { pub l: u32, pub h: u32, pub d: Vec<u8> }

fn usine() -> windows::core::Result<IWICImagingFactory> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
    }
}

/// Réduit pour couvrir `l` x `h`, puis coupe ce qui dépasse au centre.
fn reduire(f: &IWICImagingFactory, dec: &IWICBitmapDecoder, l: u32, h: u32) -> windows::core::Result<Pixels> {
    unsafe {
        let cadre = dec.GetFrame(0)?;
        let (mut a, mut b) = (0, 0);
        cadre.GetSize(&mut a, &mut b)?;
        let k = (l as f64 / a as f64).max(h as f64 / b as f64);
        let (nl, nh) = (((a as f64 * k).round() as u32).max(l), ((b as f64 * k).round() as u32).max(h));
        let e = f.CreateBitmapScaler()?;
        e.Initialize(&cadre, nl, nh, WICBitmapInterpolationModeFant)?;
        let c = f.CreateFormatConverter()?;
        c.Initialize(&e, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut d = vec![0u8; (l * h * 4) as usize];
        let r = WICRect { X: ((nl - l) / 2) as i32, Y: ((nh - h) / 2) as i32, Width: l as i32, Height: h as i32 };
        c.CopyPixels(&r, l * 4, &mut d)?;
        Ok(Pixels { l, h, d })
    }
}

fn de_memoire(f: &IWICImagingFactory, o: &[u8], t: u32) -> windows::core::Result<Pixels> {
    unsafe {
        let s = f.CreateStream()?;
        s.InitializeFromMemory(o)?;
        reduire(f, &f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?, t, t)
    }
}

/// Une image du programme, réduite à `t` pixels.
pub fn interne(o: &[u8], t: u32) -> Option<Pixels> { usine().and_then(|f| de_memoire(&f, o, t)).ok() }

/// Une image réduite à `l` x `h`, pour le fond de la vidéo.
#[cfg(feature = "film")]
pub fn rectangle(o: &[u8], l: u32, h: u32) -> Option<Pixels> {
    let f = usine().ok()?;
    unsafe {
        let s = f.CreateStream().ok()?;
        s.InitializeFromMemory(o).ok()?;
        reduire(&f, &f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?, l, h).ok()
    }
}

/// Fil des pochettes : une demande = (adresse, taille en pixels). Taille 0 : fond d'ambiance tiré de la pochette.
pub fn demarrer() -> Sender<(String, u32)> {
    let (tx, rx) = channel::<(String, u32)>();
    std::thread::Builder::new().stack_size(512 * 1024).spawn(move || {
        let Ok(f) = usine() else { return };
        while let Ok((url, t)) = rx.recv() {
            let o = net::requete("GET", &url, "", &[]).ok().filter(|r| r.code == 200);
            if t == 0 {
                if let Some(p) = o.and_then(|r| de_memoire(&f, &r.corps, FL as u32).ok()) { envoyer(Evt::Ambiance(url, ambiance(p))); }
            } else {
                envoyer(Evt::Image(url, t, o.and_then(|r| de_memoire(&f, &r.corps, t).ok())));
            }
        }
    }).unwrap();
    tx
}

pub const FL: usize = 192;
pub const FH: usize = 108;

/// La pochette (192 x 192) devient de grandes taches de couleur.
pub fn ambiance(p: Pixels) -> Pixels {
    let haut = (FL - FH) / 2 * FL * 4;
    adoucir(p.d[haut..haut + FL * FH * 4].to_vec(), 9, 1.45, 104.)
}

/// Flou, saturation, puis luminosité moyenne fixée pour que le texte blanc reste lisible.
fn adoucir(d: Vec<u8>, rayon: i32, sat: f32, but: f32) -> Pixels {
    let mut a: Vec<f32> = d.iter().map(|&v| v as f32).collect();
    for _ in 0..3 {
        a = flou(&a, FL, FH, 4, FL * 4, rayon);
        a = flou(&a, FH, FL, FL * 4, 4, rayon);
    }
    let lum = |c: &[f32]| 0.11 * c[0] + 0.59 * c[1] + 0.3 * c[2];
    let moy = a.chunks(4).map(lum).sum::<f32>() / (FL * FH) as f32;
    let k = (but / moy.max(1.0)).min(1.5);
    // Une pochette pâle est colorée davantage, sinon le fond serait gris ; un vrai noir et blanc reste gris.
    let chroma = a.chunks(4).map(|c| c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])).sum::<f32>() / (FL * FH) as f32 * k;
    let sat = if chroma > 2.5 { (46. / chroma).clamp(sat, 3.6) } else { sat };
    let mut s = Vec::with_capacity(a.len());
    for c in a.chunks(4) {
        let g = lum(c);
        // Les zones claires sont tassées : pas de tache blanche derrière un titre.
        let t = k / (1. + (g * k / 230.).powi(2) * 0.5);
        for v in &c[..3] { s.push(((g + (v - g) * sat) * t).clamp(0., 255.) as u8); }
        s.push(255);
    }
    Pixels { l: FL as u32, h: FH as u32, d: s }
}

pub fn flou(s: &[f32], n: usize, lignes: usize, pas: usize, saut: usize, r: i32) -> Vec<f32> {
    let mut d = vec![0f32; s.len()];
    for j in 0..lignes { for c in 0..4 {
        let at = |i: i32| s[j * saut + i.clamp(0, n as i32 - 1) as usize * pas + c];
        let mut somme: f32 = (-r..=r).map(at).sum();
        for i in 0..n as i32 {
            d[j * saut + i as usize * pas + c] = somme / (2 * r + 1) as f32;
            somme += at(i + r + 1) - at(i - r);
        }
    }}
    d
}
