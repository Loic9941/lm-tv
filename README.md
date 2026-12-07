<div align="center">

# 📺 LM TV

**A fast, good-looking IPTV player for your desktop.**

Live TV, movies and series from your M3U or Xtream provider, presented like a streaming service and played with mpv.

![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)
![Angular 17](https://img.shields.io/badge/Angular-17-DD0031?logo=angular&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-2024-000000?logo=rust&logoColor=white)
![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20Linux%20%7C%20macOS-555)
![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)

![LM TV home screen](screenshots/demo1.png)

</div>

---

## ✨ Highlights

### A home page that feels like a streaming service
- **Suggestions carousel**: movies picked for you with backdrop, poster, year, rating, genres and synopsis, plus one-click **Play** and **More info** buttons.
- **Rows**: *Continue Watching*, *Recommended for You*, *Favorites* and *History* above the full catalogue.
- **Clean poster cards**: provider clutter like `FR|`, `[4K]` or `MULTI-SUB` is stripped from titles.
- **One card per movie**: when your provider lists the same film in several languages or qualities, LM TV groups them and lets you pick the version.

### Movie details
- Synopsis, rating, genres, runtime and cast, taken from your Xtream provider or from [TMDB](https://www.themoviedb.org/).
- **Resume playback** where you left off, with a progress bar on each card.
- **Trailers** played straight from the details page.

### Find things fast
- **Language** and **Category** filters in the top bar. Type to filter categories, then press Enter.
- Instant search across all your sources.
- Toggle live TV, movies and series on or off.

### All the IPTV essentials
- Import from an **M3U file**, an **M3U link** or **Xtream Codes**. You can add several sources and refresh them whenever you want.
- **Record** while watching.
- Favorites, history and hidden channels or groups.
- Create **custom channels** and share them with friends.
- **Re-stream** a channel to your phone, TV or other devices on your network.
- EPG program notifications.
- Full **keyboard and TV-remote** navigation.
- Very low RAM use: the UI is a lightweight webview and mpv handles playback.

---

## 📥 Installation

### Windows
Install the **`.msi`**. **mpv, ffmpeg and yt-dlp are included**, so there's nothing else to install.

Builds are made by GitHub Actions on every push. Open the latest run under **Actions**, then download the `open-tv-windows` artifact.

### Linux
`.deb` and `.rpm` packages are built by the same workflow (`open-tv-debian` and `open-tv-redhat` artifacts). Install the runtime dependencies first:

```bash
sudo dnf install mpv ffmpeg yt-dlp      # Fedora (enable RPM Fusion first)
sudo apt install mpv ffmpeg yt-dlp      # Debian / Ubuntu (a backport of yt-dlp is recommended)
sudo pacman -Syu mpv ffmpeg yt-dlp      # Arch
sudo zypper install mpv ffmpeg yt-dlp   # openSUSE
```

### macOS
```bash
brew install mpv ffmpeg yt-dlp          # or MacPorts
```

> 💡 Even on Windows you can install mpv yourself (`scoop install mpv ffmpeg yt-dlp` or `choco install mpv ffmpeg yt-dlp`) to always have the latest version.

<details>
<summary><b>🐳 Docker (Linux, X11)</b></summary>

Docker isn't the recommended way to run LM TV, but it works. Replace `<owner>` with the GitHub account that publishes the image to GHCR.

**NVIDIA GPUs**
```bash
docker run --rm -it \
  --net=host \
  --env="DISPLAY" \
  --volume="/tmp/.X11-unix:/tmp/.X11-unix:rw" \
  --volume="$HOME/.Xauthority:/root/.Xauthority:rw" \
  --volume="$HOME/.local/share/open-tv:/root/.local/share/open-tv" \
  --gpus all \
  ghcr.io/<owner>/lm-tv:latest
```

**Intel / AMD**
```bash
docker run --rm -it \
  --net=host \
  --env="DISPLAY" \
  --volume="/tmp/.X11-unix:/tmp/.X11-unix:rw" \
  --volume="$HOME/.Xauthority:/root/.Xauthority:rw" \
  --volume="$HOME/.local/share/open-tv:/root/.local/share/open-tv" \
  --device /dev/dri \
  ghcr.io/<owner>/lm-tv:latest
```
</details>

---

## 🚀 Getting started

1. Launch LM TV and **add a source**: an M3U file, an M3U URL, or your Xtream server, username and password.
2. Wait for the import to finish. Large catalogues take a few seconds.
3. *(Optional)* Open **Settings** and add a free **TMDB API key** to get posters, backdrops and details for M3U movies too.
4. Pick something from the carousel, or browse with the Language and Category filters.

---

## ⌨️ Keyboard shortcuts

| Keys | Action |
|---|---|
| <kbd>Ctrl</kbd> + <kbd>F</kbd> | Search |
| <kbd>Ctrl</kbd> + <kbd>A</kbd> | Show everything (home) |
| <kbd>Ctrl</kbd> + <kbd>S</kbd> | Open the category filter (type to search) |
| <kbd>Ctrl</kbd> + <kbd>D</kbd> | Jump to the History row |
| <kbd>Ctrl</kbd> + <kbd>R</kbd> | Jump to the Favorites row |
| <kbd>Ctrl</kbd> + <kbd>Q</kbd> / <kbd>W</kbd> / <kbd>E</kbd> | Toggle live TV / movies / series |
| <kbd>Esc</kbd> / <kbd>Backspace</kbd> | Go back |
| Arrow keys, <kbd>Tab</kbd>, <kbd>Shift</kbd> + <kbd>Tab</kbd> | Navigate |

On macOS, use <kbd>Cmd</kbd> instead of <kbd>Ctrl</kbd>.

📺 **TV remotes and air mice**: if yours sends slightly different keys for back or the arrows, open an issue. In the meantime you can remap them with `hwdb`.

---

## ⚙️ Settings explained

**TMDB API key**: optional. Without it, only Xtream sources provide movie details. With a free TMDB v3 key, M3U movies get details too, and you can choose the language they're shown in.

**Stream caching**
| Turn it **on** if… | Turn it **off** if… |
|---|---|
| your connection or provider is slow and streams keep pausing | streams drop completely and jump too far ahead or behind |
| | you have a good connection and want lower latency |
| | you see odd slowdowns or glitches |

**Show livestreams / Show movies**: hides that whole media type everywhere, which is handy if you only use LM TV for VOD.

---

## 🛠️ Development

**Stack:** Tauri 2 (Rust) · Angular 17 · SQLite · mpv as an external player.

```bash
pnpm install                  # or npm install
npm run tauri dev             # run the app with hot reload
npm run build                 # production bundles (msi / deb / rpm / dmg)

cd src-tauri && cargo test    # Rust tests
npm test                      # Angular tests (Karma/Jasmine)
```

Requires Node 20+, a recent Rust toolchain (≥ 1.91) and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS.
The Windows `.msi` is built on Windows only (WiX). See `.github/workflows/buildAndUpload.yml`.

Developer documentation covering architecture, features and known issues lives in [`docs/`](docs/README.md) (in French).

---

## 💬 Feedback

Bug reports, ideas and questions are all welcome. Just [open an issue](../../issues).

## 📄 License

LM TV is derived from [Open TV / Fred TV](https://github.com/Fredolx/open-tv), originally created by Frédéric Lachapelle, and is distributed under the same **GPL-3.0** license. See [LICENSE](LICENSE).
