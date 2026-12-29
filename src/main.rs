#![windows_subsystem = "windows"]
#![cfg_attr(feature = "film", allow(dead_code))]
//! Fate On, lecteur Spotify léger : fenêtre et événements. Le son vient de Soloist, dans un autre processus.
mod api;
mod auth;
mod corde;
mod dessin;
mod dossiers;
mod grains;
mod image;
mod net;
mod onde;
mod soloist;
mod temps;
mod ui;

use api::{Carte, Piste};
use serde_json::Value;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Mutex;
use ui::App;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Tout ce que les fils de travail renvoient à la fenêtre.
pub enum Evt {
    Soloist(Value),
    SoloistPerdu,
    Avis(String),
    Connecte,
    Deconnecte,
    Bibliotheque { playlists: Vec<Carte>, suivis: Vec<Carte>, albums: Vec<Carte>, tops: Vec<Carte>, recents: Vec<Carte>, miennes: Vec<String> },
    Ajoute { uri: String, piste: Piste },
    Entete { page: u32, carte: api::Carte },
    Pistes { page: u32, pistes: Vec<Piste>, total: usize, fini: bool },
    Cartes { page: u32, cartes: Vec<Carte> },
    Image(String, u32, Option<image::Pixels>),
    Ambiance(String, image::Pixels),
}

static FENETRE: AtomicIsize = AtomicIsize::new(0);
static FILE: Mutex<Vec<Evt>> = Mutex::new(Vec::new());
pub const M_EVT: u32 = WM_APP + 1;
pub const M_MENU: u32 = WM_APP + 2;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_NCMOUSELEAVE: u32 = 0x02A2;
const M_ICONE: u32 = WM_APP + 3;
const M_MONTRER: u32 = WM_APP + 4;
const M_CAPTURE: u32 = WM_APP + 5;
pub const M_MINI: u32 = WM_APP + 6;

pub fn envoyer(e: Evt) {
    FILE.lock().unwrap().push(e);
    let h = FENETRE.load(Ordering::Relaxed);
    if h != 0 { unsafe { let _ = PostMessageW(HWND(h as *mut _), M_EVT, WPARAM(0), LPARAM(0)); } }
}

static mut APP: *mut App = std::ptr::null_mut();

/// Le logo, un disque brisé, en plusieurs tailles.
static LOGO: &[u8] = include_bytes!("../assets/fate.ico");
/// L'image (PNG) du logo la plus petite qui fait au moins `t` pixels.
pub fn logo(t: u32) -> &'static [u8] {
    let n = u16::from_le_bytes([LOGO[4], LOGO[5]]) as usize;
    let lire = |i: usize| u32::from_le_bytes(LOGO[i..i + 4].try_into().unwrap()) as usize;
    let taille = |e: usize| if LOGO[e] == 0 { 256 } else { LOGO[e] as u32 };
    let e = (0..n).map(|i| 6 + 16 * i).min_by_key(|&e| (taille(e) < t, taille(e).abs_diff(t))).unwrap();
    &LOGO[lire(e + 12)..lire(e + 12) + lire(e + 8)]
}
fn icone(t: i32) -> HICON {
    unsafe { CreateIconFromResourceEx(logo(t as u32), true, 0x30000, t, t, LR_DEFAULTCOLOR).unwrap_or_default() }
}
fn zone_notif(h: HWND, action: NOTIFY_ICON_MESSAGE, texte: &str) {
    let mut n = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: M_ICONE, ..Default::default() };
    if action != NIM_DELETE { n.hIcon = icone(32); }
    for (d, s) in n.szTip.iter_mut().take(127).zip(texte.encode_utf16()) { *d = s; }
    unsafe {
        let _ = Shell_NotifyIconW(action, &n);
        if !n.hIcon.is_invalid() { let _ = DestroyIcon(n.hIcon); }
    }
}

fn menu(h: HWND) {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let app = &mut *APP;
        for (id, t) in [(1, w!("Show")), (2, w!("Hide to tray")), (3, w!("Always on top")), (7, w!("Mini player")), (8, w!("Colors from the album cover")), (0, w!("")), (4, w!("Refresh library")), (5, w!("Sign out")), (0, w!("")), (6, w!("Quit"))] {
            let mut f = if id == 0 { MF_SEPARATOR } else { MF_STRING };
            if (id == 3 && app.dessus) || (id == 7 && app.mini()) || (id == 8 && app.couleurs) { f |= MF_CHECKED; }
            let _ = AppendMenuW(m, f, id, t);
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = SetForegroundWindow(h);
        let c = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, h, None).0;
        let _ = DestroyMenu(m);
        let app = &mut *APP;
        match c {
            1 => montrer(h, true),
            2 => montrer(h, false),
            3 => {
                app.dessus = !app.dessus;
                let _ = SetWindowPos(h, if app.dessus { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            4 => app.recharger(),
            7 => { let _ = PostMessageW(h, M_MINI, WPARAM(0), LPARAM(0)); }
            8 => app.changer_fond(),
            5 => { auth::oublier(); envoyer(Evt::Deconnecte); }
            6 => { let _ = DestroyWindow(h); }
            _ => {}
        }
    }
}

/// Verre : Windows floute en direct tout ce qui est derrière la fenêtre.
pub fn verre(h: HWND, oui: bool) {
    let v = if oui { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_NONE };
    unsafe { let _ = DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, &v as *const _ as *const _, 4); }
}

fn montrer(h: HWND, oui: bool) {
    unsafe {
        // ShowWindow rappelle `proc` : on ne garde aucune référence pendant ce temps.
        if oui {
            let revient = !(*APP).visible;
            (*APP).visible = true;
            if revient { (*APP).revenir(); }
            let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
            let _ = SetForegroundWindow(h);
        } else {
            (*APP).sauver();
            (*APP).visible = false;
            let _ = ShowWindow(h, SW_HIDE);
            (*APP).alleger();
        }
        (*APP).minuterie();
    }
}

fn xy(l: LPARAM) -> (i32, i32) { ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32) }

extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if APP.is_null() { return DefWindowProcW(h, m, wp, lp); }
        let app = &mut *APP;
        match m {
            M_EVT => {
                let e = std::mem::take(&mut *FILE.lock().unwrap());
                let titre = app.titre();
                for x in e { app.evenement(x); }
                app.rafraichir();
                if app.titre() != titre {
                    let _ = SetWindowTextW(h, &HSTRING::from(app.titre()));
                    zone_notif(h, NIM_MODIFY, &app.titre());
                }
            }
            M_MENU => menu(h),
            M_MONTRER => montrer(h, true),
            M_CAPTURE => app.capture(),
            M_ICONE => match lp.0 as u32 {
                WM_LBUTTONUP => { let v = !app.visible || IsIconic(h).as_bool() || GetForegroundWindow() != h; montrer(h, v) }
                WM_RBUTTONUP => menu(h),
                _ => {}
            },
            M_MINI => {
                let (x, y, l, ha) = app.basculer_mini();
                if IsZoomed(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
                let _ = SetWindowPos(h, None, x, y, l, ha, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                app.copier(dc, ps.rcPaint);
                let _ = EndPaint(h, &ps);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_NCCALCSIZE if wp.0 != 0 => {
                // Toute la fenêtre est à nous ; agrandie, Windows la fait déborder de l'écran.
                if IsZoomed(h).as_bool() {
                    let p = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
                    let b = GetSystemMetrics(SM_CXSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER);
                    let q = &mut p.rgrc[0];
                    q.left += b; q.top += b; q.right -= b; q.bottom -= b;
                }
            }
            // Toujours « active » pour Windows : sinon le verre devient un aplat dès qu'on clique ailleurs.
            WM_NCACTIVATE => { DefWindowProcW(h, m, WPARAM(1), LPARAM(-1)); return LRESULT(1); }
            WM_NCMOUSEMOVE => {
                let (x, y) = xy(lp);
                let mut p = POINT { x, y };
                let _ = ScreenToClient(h, &mut p);
                app.souris(p.x, p.y);
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                return DefWindowProcW(h, m, wp, lp);
            }
            WM_NCMOUSELEAVE => app.souris(-9999, -9999),
            WM_NCLBUTTONDOWN if wp.0 as u32 == HTMAXBUTTON => {}
            WM_NCLBUTTONUP if wp.0 as u32 == HTMAXBUTTON => {
                let _ = PostMessageW(h, WM_SYSCOMMAND, WPARAM(if IsZoomed(h).as_bool() { SC_RESTORE } else { SC_MAXIMIZE } as usize), LPARAM(0));
            }
            WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => {
                let c = match app.forme_curseur() { 1 => IDC_SIZEWE, 2 => IDC_IBEAM, 3 => IDC_HAND, _ => IDC_ARROW };
                SetCursor(LoadCursorW(None, c).unwrap_or_default());
                return LRESULT(1);
            }
            WM_ACTIVATE => { app.minuterie(); return DefWindowProcW(h, m, wp, lp); }
            WM_NCHITTEST => {
                let (x, y) = xy(lp);
                let mut p = POINT { x, y };
                let _ = ScreenToClient(h, &mut p);
                return LRESULT(app.zone_souris(p.x, p.y) as isize);
            }
            WM_GETMINMAXINFO => {
                let i = &mut *(lp.0 as *mut MINMAXINFO);
                i.ptMinTrackSize = POINT { x: (360. * app.z) as i32, y: (112. * app.z) as i32 };
            }
            WM_SIZE => {
                if wp.0 as u32 != SIZE_MINIMIZED { app.taille((lp.0 & 0xffff) as i32, (lp.0 >> 16 & 0xffff) as i32); }
                app.minuterie();
            }
            WM_MOVE => { let (x, y) = xy(lp); if !IsIconic(h).as_bool() { app.deplace(x, y); } }
            WM_MOUSEMOVE => {
                let (x, y) = xy(lp);
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
                app.souris(x, y);
            }
            WM_MOUSELEAVE => if GetCapture() != h { app.souris(-9999, -9999) },
            WM_LBUTTONDOWN => { let (x, y) = xy(lp); SetCapture(h); app.appui(x, y); }
            WM_RBUTTONDOWN => { let (x, y) = xy(lp); app.clic_droit(x, y); }
            WM_LBUTTONUP => { let _ = ReleaseCapture(); app.relache(); }
            WM_XBUTTONDOWN => { app.historique(if wp.0 >> 16 & 1 != 0 { -1 } else { 1 }); return LRESULT(1); }
            WM_MOUSEWHEEL => {
                let (x, y) = xy(lp);
                let mut p = POINT { x, y };
                let _ = ScreenToClient(h, &mut p);
                app.molette(p.x, p.y, (wp.0 >> 16 & 0xffff) as i16 as f32 / 120., wp.0 & 8 != 0);
            }
            WM_TIMER => app.tic(wp.0),
            WM_HOTKEY => app.touche_media(wp.0 as i32),
            WM_CHAR => app.caractere(wp.0 as u16),
            WM_KEYDOWN => app.touche(wp.0 as u16, GetKeyState(VK_CONTROL.0 as i32) < 0),
            WM_IME_STARTCOMPOSITION => {
                let c = ImmGetContext(h);
                let (x, y) = app.curseur();
                let _ = ImmSetCompositionWindow(c, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: POINT { x, y }, rcArea: RECT::default() });
                let _ = ImmReleaseContext(h, c);
                return DefWindowProcW(h, m, wp, lp);
            }
            WM_CLOSE => montrer(h, false),
            WM_DESTROY => { if app.visible { app.sauver(); } zone_notif(h, NIM_DELETE, ""); PostQuitMessage(0); }
            _ => return DefWindowProcW(h, m, wp, lp),
        }
        LRESULT(0)
    }
}

fn main() -> Result<()> {
    unsafe {
        let nom = w!("LecteurSpotifyLeger");
        #[cfg(not(feature = "film"))]
        if let Ok(h) = FindWindowW(nom, None) {
            let _ = PostMessageW(h, M_MONTRER, WPARAM(0), LPARAM(0));
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let inst = GetModuleHandleW(None)?;
        let wc = WNDCLASSEXW { cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc), hInstance: inst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: nom, hIcon: icone(48), hIconSm: icone(16), ..Default::default() };
        RegisterClassExW(&wc);
        let (x, y, l, ha) = ui::place();
        let h = CreateWindowExW(WS_EX_APPWINDOW, nom, w!("Fate On"), WINDOW_STYLE(WS_OVERLAPPEDWINDOW.0 & !WS_SYSMENU.0), // sans quoi Windows dessine ses boutons sous les nôtres
            x, y, l, ha, None, None, inst, None)?;
        FENETRE.store(h.0 as isize, Ordering::Relaxed);
        // Coins légèrement arrondis par Windows, et l'ombre de Windows autour.
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &1i32 as *const _ as *const _, 4);
        let _ = DwmExtendFrameIntoClientArea(h, &windows::Win32::UI::Controls::MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 });
        APP = Box::into_raw(Box::new(App::nouveau(h, x, y, l, ha)?));
        #[cfg(feature = "film")]
        { let a = Box::from_raw(APP); APP = std::ptr::null_mut(); ui::film::tourner(*a); return Ok(()); }
        #[cfg(not(feature = "film"))]
        suite(h)
    }
}

#[cfg(not(feature = "film"))]
fn suite(h: HWND) -> Result<()> {
    unsafe {
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
        zone_notif(h, NIM_ADD, "Fate On");
        for (i, k) in [VK_MEDIA_PLAY_PAUSE, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PREV_TRACK].iter().enumerate() {
            let _ = RegisterHotKey(h, i as i32 + 1, HOT_KEY_MODIFIERS(0), k.0 as u32);
        }
        // Les données se chargent pendant que le disque se forme.
        (*APP).demarrer();
        if std::env::var_os("LECTEUR_CAPTURE").is_none() { (*APP).ouverture(|| montrer(h, true)); } else { montrer(h, true); }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        Ok(())
    }
}
