# LM TV

LM TV is a fast and powerful IPTV player for your desktop, carefully crafted to deliver the best IPTV experience.

![Image of the app](screenshots/demo1.png)

## Features:
- Import your IPTV channels from any source (M3U File, M3U link, Xtream) 🗃️
- Record while watching 🎥
- Multi IPTV sources 🎊
- Control the UI from a TV remote 📺
- Super low RAM usage, crazy speeds, and instant search 🚅
- Refresh your sources when you need it 🔄
- Add channels to favorites 🌟
- Make your own custom channels
- Share your custom channels with friends
- Re-stream channels to friends or other devices (phone, tv)
- Movie details page (synopsis, rating, cast, trailer, resume) from your Xtream provider or TMDB 🎬

## Prerequisites
If you are on Windows or use the flatpak on Linux; SKIP THIS PART. 

The app depends on mpv, ffmpeg and yt-dlp. 
If you are on MacOS, you must use Brew or MacPorts to install those dependencies. 

On Fedora, you must add rpmfusion to install those packages.

On Debian or LTS distro, I would strongly suggest using a backport for yt-dlp.

The Windows build **comes with mpv included** (.msi), but you can still install mpv from a package manager of your choice to always have the latest version installed

```
brew install mpv ffmpeg yt-dlp #MacOS
sudo dnf install mpv ffmpeg yt-dlp #Fedora
sudo zypper install mpv ffmpeg yt-dlp #OpenSUSE
sudo pacman -Syu mpv ffmpeg yt-dlp #Arch
sudo apt install mpv ffmpeg yt-dlp #Debian/Ubuntu
scoop install mpv ffmpeg yt-dlp # Windows
choco install mpv ffmpeg yt-dlp # Windows alternative
```

## Docker
You can install LM TV using Docker. It wouldn't necessarily be the recommended way to install it, but it's now possible.
The Docker image is published to GHCR from this repository; replace `<your-username>` below with your registry namespace.

For Nvidia GPUs:
```
docker run --rm -it \
  --net=host \
  --env="DISPLAY" \
  --volume="/tmp/.X11-unix:/tmp/.X11-unix:rw" \
  --volume="$HOME/.Xauthority:/root/.Xauthority:rw" \
  --volume="$HOME/.local/share/open-tv:/root/.local/share/open-tv" \
  --gpus all \
  ghcr.io/<your-username>/lm-tv:latest
```
For everyone else (Intel, AMD):
```
docker run --rm -it \
  --net=host \
  --env="DISPLAY" \
  --volume="/tmp/.X11-unix:/tmp/.X11-unix:rw" \
  --volume="$HOME/.Xauthority:/root/.Xauthority:rw" \
  --volume="$HOME/.local/share/open-tv:/root/.local/share/open-tv" \
  --device /dev/dri \
  ghcr.io/<your-username>/lm-tv:latest
```


## Feedback
Feel free to submit any kind of feedback by creating a new issue.

## Hotkeys
* F1: Help
* Ctrl + a: Show all channels
* Ctrl + s: Show categories
* Ctrl + d: Show favorites
* Ctrl + f: Search
* Ctrl + q: Enable/Disable livestreams
* Ctrl + w: Enable/Disable movies
* Ctrl + e: Enable/Disable series
* Backspace/Esc: Go back
* Arrow keys/Tab/Shift+Tab: Navigation

If you have a tv remote or air mouse that has slightly different bindings for general nav (back, up, down, left, right),
please open an issue and I will add them if it's feasible. Otherwise, you can still use hwdb to make them match LM TV's bindings.

## Settings explained

**Stream Caching**

Why enabling:
  - If you have a slow internet connection/IPTV provider causing the stream to pause often

Why disabling: 
  - If the stream often drops completely. It will prevent the stream from jumping too far ahead/behind
  - If you have a good internet/provider and want lower latency
  - Can prevent some weird bugs/slowdowns

**TMDB API key**

Optional. Without a key, only Xtream sources provide movie details (synopsis, rating, cast).
Add a free TMDB API key (v3) in Settings to get details for M3U movies too.

## Development
Developer documentation (architecture, features, known issues) lives in [`docs/`](docs/README.md).

## License

LM TV is an open-source project derived from [Open TV / Fred TV](https://github.com/Fredolx/open-tv), originally created by Frédéric Lachapelle. It is distributed under the same GPL-3.0 license (see [LICENSE](LICENSE)).
