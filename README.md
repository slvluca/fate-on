<p align="center"><img src="docs/icon.png" width="96" alt=""></p>
<h1 align="center">Fate On</h1>
<p align="center">A Spotify player for Windows that runs in about 85 MB of memory.</p>

<p align="center"><img src="docs/screenshot.png" width="900" alt="Fate On playing a piano playlist, with the library and folders on the left"></p>

## Low memory first

| Playing on the same PC | Memory |
|---|---|
| Spotify for Windows (7 processes) | about 880 MB |
| **Fate On, player included** | **76 to 88 MB** |

Private memory of all processes, measured on Windows 11 with a 1456 x 920 window. Your numbers will vary a little with the window size and the pages you open: a playlist of more than 1,500 songs brings it to about 95 MB.

How it stays small:

- **No browser inside.** The interface is written in Rust and drawn with Direct2D. There is no Electron and no web view.
- **Sound comes from [Spotify Soloist](https://developer.spotify.com/personal/documentation/soloist)**, Spotify's own headless player, which takes about 37 MB.
- **Covers are decoded at the size they are shown** and the cache is capped at 9 MB.
- **It rests when nothing moves.** Paused, it uses close to 0 % of the processor.

## What it does

- Your playlists, liked songs, albums and artists, with search as you type
- A progress bar that is a real string: it vibrates with the music and you can pluck it. A waveform and a plain line are there too
- Folders: drop a playlist on another one, or drag to set your own order
- Add any song to a playlist or to the queue
- Sort a playlist by date added or by artist, and play it in that order
- A glass window that blurs whatever is behind it, or colours taken from the album cover
- A mini player, media keys and a tray icon

[Watch it in motion](docs/fate-on.mp4)

## Install

You need Windows 11 and Spotify Premium.

1. **Get Fate On.** Download the zip from the [latest release](https://github.com/slvluca/fate-on/releases/latest) and extract it where you want to keep it. The file is not signed, so Windows may show a warning the first time: choose **More info**, then **Run anyway**. You can also [build it yourself](#build-it-yourself).

2. **Add Soloist.** Download the Windows build from [Spotify's page](https://developer.spotify.com/personal/documentation/soloist/reference/downloads-and-updates) and extract it into a `soloist` folder next to `Fate On.exe`. Create your own key on the [Soloist API key page](https://developer.spotify.com/dashboard/soloist), then save it once:

   ```powershell
   .\soloist\soloist.exe setup-api-key
   ```

3. **Create a Spotify app** in the [developer dashboard](https://developer.spotify.com/dashboard) with the Web API enabled and this redirect address: `http://127.0.0.1:8989/login`. Copy its Client ID. The client secret is not needed.

4. **Start `Fate On.exe`** and click **Sign in with Spotify**. The app reads the Client ID from your clipboard.

5. **Pair it once.** In the official Spotify app on your phone or PC, open the device list and pick **Fate On**.

## Good to know

- Soloist builds expire 90 days after they are made. Fate On tells you when it is time to download a new one.
- Folders and custom order stay on your PC, because Spotify does not share its own folders with other apps.
- Your Client ID, folders and settings are in `%LOCALAPPDATA%\lecteur-spotify`. The sign-in token is encrypted by Windows.

| Shortcut | Action |
|---|---|
| `Ctrl` `F` | Search |
| `Space` | Play or pause |
| `←` `→` | Back or forward 5 seconds |
| `Ctrl` `←` `→` | Previous or next song |
| `Ctrl` `↑` `↓` | Volume |
| `Ctrl` `M` | Mini player |
| `Ctrl` `+` `-` | Zoom |

## Build it yourself

With [Rust](https://rustup.rs) installed:

```powershell
git clone https://github.com/slvluca/fate-on
cd fate-on
powershell -ExecutionPolicy Bypass -File construire.ps1
```

The script leaves `Fate On.exe` in the project folder.

## The code

The source comments are in French. `src/ui.rs` is the interface, `src/corde.rs` the string, `src/dessin.rs` the thin layer over Direct2D, `src/soloist.rs` and `src/api.rs` the two links to Spotify. The video is made by the app itself, frame by frame, from `src/ui/film.rs`: its songs, artists and covers are invented.

```powershell
cargo test
```

## Licence

The code is under the [MIT licence](LICENSE). The Abhaya Libre font is under the [SIL Open Font License](assets/OFL.txt), and the libraries it uses are listed in [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt). The disc artwork and the wallpaper in the video belong to their authors and are not covered by the MIT licence.

Fate On is an independent project, not affiliated with or endorsed by Spotify. Soloist is not included and must be downloaded from Spotify.
