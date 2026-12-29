//! Lance Soloist (le lecteur officiel, sans fenêtre) et dialogue avec lui en WebSocket local.
use crate::{envoyer, Evt};
use serde_json::{json, Value};
use std::net::TcpStream;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;
use tungstenite::{client, Message, WebSocket};
use windows::core::PCWSTR;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::*;

const ADRESSE: &str = "127.0.0.1:8850";
pub const APPAREIL: &str = "Fate On";

fn exe() -> Option<PathBuf> {
    let moi = std::env::current_exe().ok()?;
    moi.ancestors().skip(1).map(|d| d.join("soloist").join("soloist.exe")).find(|p| p.exists())
}

/// Soloist s'arrête avec l'appli, même si elle plante : Windows ferme la tâche avec nous.
fn lancer() -> Option<Child> {
    let e = Command::new(exe()?)
        .args(["--device-name", APPAREIL, "--cache-size", "500", "--ws", ADRESSE])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .creation_flags(0x0800_0000).spawn().ok()?;
    unsafe {
        if let Ok(t) = CreateJobObjectW(None, PCWSTR::null()) {
            let mut i = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let _ = SetInformationJobObject(t, JobObjectExtendedLimitInformation, &i as *const _ as *const _,
                std::mem::size_of_val(&i) as u32);
            let _ = AssignProcessToJobObject(t, HANDLE(e.as_raw_handle()));
            // La poignée reste ouverte jusqu'à la fin de l'appli, exprès.
        }
    }
    Some(e)
}

fn joindre() -> Option<WebSocket<TcpStream>> {
    let f = TcpStream::connect_timeout(&ADRESSE.parse().unwrap(), Duration::from_millis(800)).ok()?;
    client(format!("ws://{ADRESSE}"), f).ok().map(|x| x.0)
}

/// Fil d'écoute : il dort tant que Soloist n'envoie rien.
pub fn ecouter() {
    std::thread::Builder::new().stack_size(512 * 1024).spawn(|| {
        let mut enfant: Option<Child> = None;
        loop {
            let Some(mut ws) = joindre() else {
                match enfant.as_mut().map(|e| e.try_wait()) {
                    Some(Ok(None)) => {}
                    Some(Ok(Some(c))) if c.code() == Some(10) => {
                        envoyer(Evt::Avis("Soloist has expired: download the new version from Spotify".into()));
                        return;
                    }
                    _ => {
                        enfant = lancer();
                        if enfant.is_none() { envoyer(Evt::Avis("soloist.exe not found".into())); return; }
                    }
                }
                std::thread::sleep(Duration::from_millis(700));
                continue;
            };
            while let Ok(m) = ws.read() {
                if let Message::Text(t) = m {
                    if let Ok(v) = serde_json::from_str::<Value>(t.as_str()) { envoyer(Evt::Soloist(v)); }
                }
            }
            envoyer(Evt::SoloistPerdu);
            std::thread::sleep(Duration::from_millis(700));
        }
    }).unwrap();
}

/// Fil des commandes : garde l'ordre, et confirme chaque envoi.
pub fn commandes() -> Sender<Value> {
    let (tx, rx) = channel::<Value>();
    std::thread::Builder::new().stack_size(512 * 1024).spawn(move || {
        while let Ok(v) = rx.recv() {
            let Some(mut ws) = joindre() else { envoyer(Evt::Avis("Player is not ready yet".into())); continue };
            let _ = ws.get_ref().set_read_timeout(Some(Duration::from_secs(2)));
            let mut suite = Some(v);
            while let Some(v) = suite.take() {
                if ws.send(Message::Text(v.to_string().into())).is_err() { break; }
                let demande = v["command"].as_str().unwrap_or("").starts_with("get_");
                while let Ok(m) = ws.read() {
                    let Message::Text(t) = m else { continue };
                    let r: Value = serde_json::from_str(t.as_str()).unwrap_or_default();
                    match r["type"].as_str() {
                        Some("command_result") => break,
                        Some("error") => { envoyer(Evt::Avis(r["message"].as_str().unwrap_or("Player error").into())); break }
                        Some("queue_changed") if demande => { envoyer(Evt::Soloist(r)); break }
                        _ => {}
                    }
                }
                suite = rx.try_recv().ok();
            }
            let _ = ws.close(None);
            let _ = ws.flush();
        }
    }).unwrap();
    tx
}

pub fn cmd(nom: &str) -> Value { json!({"type":"command","command":nom}) }
