use crate::settings::get_default_record_path;
use crate::types::{AppState, ChannelHttpHeaders, Source};
use crate::utils::{find_macos_bin, get_bin};
use crate::{log, sql};
use crate::{media_type, settings::get_settings, types::Channel};
use anyhow::{Context, Result};
use chrono::Local;

use std::sync::LazyLock;
use std::{env::consts::OS, path::Path, process::Stdio};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::Mutex;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    time::timeout,
};
use tokio_util::sync::CancellationToken;

const ARG_SAVE_POSITION_ON_QUIT: &str = "--save-position-on-quit";
const ARG_CACHE: &str = "--cache=";
const ARG_NO: &str = "no";
const ARG_RECORD: &str = "--stream-record=";
const ARG_TITLE: &str = "--title=";
const ARG_MSG_LEVEL: &str = "--msg-level=all=error";
const ARG_YTDLP_PATH: &str = "--script-opts=ytdl_hook-ytdl_path=";
const ARG_VOLUME: &str = "--volume=";
const ARG_HTTP_HEADERS: &str = "--http-header-fields=";
const ARG_USER_AGENT: &str = "--user-agent=";
const ARG_IGNORE_SSL: &str = "--ytdl-raw-options=no-check-certificates=True";
const ARG_PREFETCH_PLAYLIST: &str = "--prefetch-playlist=yes";
const ARG_LOOP_PLAYLIST: &str = "--loop-playlist=inf";
const ARG_HWDEC: &str = "--hwdec=auto";
const ARG_GPU_NEXT: &str = "--vo=gpu-next";
const ARG_GPU_PROFILE_HIGH_QUALITY: &str = "--profile=high-quality";
const ARG_NO_RESUME_PLAYBACK: &str = "--no-resume-playback";
const ARG_START: &str = "--start=";
const ARG_INPUT_IPC_SERVER: &str = "--input-ipc-server=";
const MPV_BIN_NAME: &str = "mpv";
const YTDLP_BIN_NAME: &str = "yt-dlp";
const HTTP_ORIGIN: &str = "origin:";
const HTTP_REFERRER: &str = "referer:";
/// Intervalle entre deux lectures de la progression (phase 4).
const PROGRESS_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);
/// Timeout par requête IPC : un socket bloqué ne doit jamais figer la tâche.
const IPC_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
/// Seuil au delà duquel la lecture est considérée terminée (> 95 %).
pub const FINISHED_RATIO: f64 = 0.95;
/// Compteur de lancements : rend le chemin du socket IPC unique par lecture.
/// Deux lectures du même film ne doivent pas partager (ni supprimer) le même socket.
static IPC_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static MPV_PATH: LazyLock<String> = LazyLock::new(|| get_bin(MPV_BIN_NAME));
static YTDLP_PATH: LazyLock<String> = LazyLock::new(|| find_macos_bin(YTDLP_BIN_NAME));

/// Films et épisodes (stockés comme films) : seuls cas où l'IPC de
/// progression est activé (jamais les livestreams).
fn tracks_progress(channel: &Channel) -> bool {
    channel.media_type == media_type::MOVIE
}

fn is_episode(channel: &Channel) -> bool {
    channel.series_id.is_some()
}

fn now_timestamp() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

/// Chemin du socket IPC mpv, propre au canal (phase 4).
///
/// - Linux/macOS : fichier socket dans le répertoire de données de l'app.
/// - Windows : mpv crée un named pipe (`\\.\pipe\<nom>`), ouvert avec
///   `tokio::net::windows::named_pipe` (voir `connect_ipc`).
///
/// `None` sur les autres plateformes : la progression est alors désactivée.
fn ipc_socket_path(channel_id: i64) -> Option<String> {
    let launch = IPC_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = format!("lm-tv-mpv-{}-{channel_id}-{launch}", std::process::id());
    match OS {
        "linux" | "macos" => {
            let dir = directories::ProjectDirs::from("dev", "fredol", "open-tv")?
                .data_dir()
                .to_owned();
            std::fs::create_dir_all(&dir).ok()?;
            Some(
                dir.join(format!("{name}.sock"))
                    .to_string_lossy()
                    .to_string(),
            )
        }
        "windows" => Some(format!(r"\\.\pipe\{name}")),
        _ => None,
    }
}

/// Supprime le fichier socket d'un canal (no-op sur Windows : named pipe).
fn remove_ipc_socket(socket_path: &str) {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::fs::remove_file(socket_path);
    }
    #[cfg(target_os = "windows")]
    {
        let _ = socket_path;
    }
}

pub async fn play(
    channel: Channel,
    record: bool,
    record_path: Option<String>,
    start_from_sec: Option<f64>,
    state: State<'_, Mutex<AppState>>,
    app: AppHandle,
) -> Result<()> {
    eprintln!(
        "{} playing",
        channel.url.as_ref().context("no channel url")?
    );
    let source = channel
        .source_id
        .and_then(|id| {
            sql::get_source_from_id(id)
                .with_context(|| format!("failed to fetch source with id {}", id))
                .ok()
        })
        .or(None);
    // Phase 4 : socket IPC de progression (films et épisodes).
    let channel_id_for_socket = channel.id;
    let socket_path = if tracks_progress(&channel) {
        channel_id_for_socket.and_then(ipc_socket_path)
    } else {
        None
    };
    // Épisode : les suivants de la saison sont joués à la suite. Leurs ids
    // permettent d'attribuer la progression à l'épisode réellement en cours.
    let following = if channel.episode_num.is_some() {
        sql::find_all_episodes_after(&channel)?
    } else {
        Vec::new()
    };
    let args = get_play_args(
        &channel,
        record,
        record_path,
        &source,
        socket_path.as_deref(),
        start_from_sec,
        &following,
    )?;
    eprintln!("with args: {:?}", args);

    if let Some(source) = source.as_ref() {
        _ = crate::utils::handle_max_streams(source, &state)
            .await
            .map_err(|e| log::log(format!("{:?}", e)));
    }

    let token = CancellationToken::new();
    let channel_id = channel.id.context("no channel id")?;
    let episode = is_episode(&channel);
    if episode {
        _ = sql::mark_episode_started(channel_id, now_timestamp())
            .map_err(|e| log::log(format!("{:?}", e)));
    }
    let playlist: Vec<i64> = std::iter::once(channel_id)
        .chain(following.iter().map(|(id, _)| *id))
        .collect();
    if let Some(source_id) = source.as_ref().and_then(|s| s.id) {
        _ = crate::utils::insert_play_token(
            source_id,
            channel_id.to_string(),
            token.clone(),
            &state,
        )
        .await
        .map_err(|e| log::log(format!("{:?}", e)));
    }
    // Phase 4 : tâche de sondage IPC, avec son propre token. Il est annulé dès
    // que mpv se termine, quelle qu'en soit la raison (fermeture, erreur,
    // `cancel_play`). Sinon, la tâche tournerait indéfiniment et `play()` ne
    // rendrait jamais la main.
    let progress_token = CancellationToken::new();
    let progress_task = socket_path.clone().map(|socket_path| {
        let progress_token = progress_token.clone();
        tokio::spawn(async move {
            poll_watch_progress(&socket_path, &playlist, episode, progress_token).await;
            remove_ipc_socket(&socket_path);
        })
    });
    let result = run_mpv(args, token, &app).await;

    if let Some(source_id) = source.as_ref().and_then(|s| s.id) {
        _ = crate::utils::remove_from_play_stop(state, &source_id, &channel_id.to_string())
            .await
            .map_err(|e| log::log(format!("{:?}", e)));
    }
    // mpv est terminé : on arrête le sondage et on attend la tâche, pour supprimer
    // le socket après sa dernière lecture.
    progress_token.cancel();
    if let Some(task) = progress_task {
        task.await.ok();
    }
    // Filet de sécurité : si mpv n'a jamais créé le socket (échec de lecture),
    // on ne laisse jamais de fichier orphelin.
    if let Some(socket_path) = socket_path {
        remove_ipc_socket(&socket_path);
    }
    result
}

/// Lecture d'une bande-annonce YouTube (phase 5) via mpv + yt-dlp.
///
/// Volontairement déconnectée de `play()` : pas de boucle (`--loop-playlist`),
/// pas de reprise (`--save-position-on-quit`), pas d'en-têtes de canal, pas de
/// socket IPC et aucun historique (`add_last_watched`). Limite connue v1 : la
/// lecture n'est pas annulable par `cancel_play` (aucun token de canal) — on
/// arrête mpv en fermant sa fenêtre.
pub async fn play_trailer(url: String, title: String, app: AppHandle) -> Result<()> {
    eprintln!("playing trailer: {url}");
    let args = get_trailer_args(&url, &title)?;
    eprintln!("with args: {:?}", args);
    run_mpv(args, CancellationToken::new(), &app).await
}

// ---------------------------------------------------------------------------
// Exécution de mpv et surveillance de sa sortie
// ---------------------------------------------------------------------------

/// Évènement envoyé au frontend quand mpv n'a pas de décodeur pour un flux
/// (écouté par `AppComponent`, affiché en toast).
pub const DECODER_ERROR_EVENT: &str = "mpv_decoder_error";

/// Délai maximal d'attente de la fin de lecture de stdout après la sortie de mpv.
const OUTPUT_DRAIN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

const VIDEO_CODECS: &[&str] = &[
    "hevc", "h264", "av1", "vvc", "vp9", "vp8", "mpeg1video", "mpeg2video", "mpeg4", "h263",
    "vc1", "wmv3", "msmpeg4v3", "theora", "prores", "mjpeg",
];
const AUDIO_CODECS: &[&str] = &[
    "aac", "ac3", "eac3", "dts", "truehd", "mlp", "mp3", "mp2", "opus", "flac", "vorbis",
    "alac",
];

#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DecoderKind {
    Video,
    Audio,
    /// Sous-titres ou codec inconnu : journalisé, sans toast.
    Other,
}

/// Charge utile de `DECODER_ERROR_EVENT` (miroir : `src/app/models/decoderError.ts`).
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct DecoderError {
    pub codec: String,
    pub kind: DecoderKind,
    pub message: String,
}

/// Extrait le codec de la ligne mpv
/// `Failed to initialize a decoder for codec 'hevc'.`
fn parse_decoder_failure(line: &str) -> Option<String> {
    let rest = line
        .split("Failed to initialize a decoder for codec '")
        .nth(1)?;
    rest.split('\'').next().filter(|c| !c.is_empty()).map(str::to_string)
}

fn decoder_error(codec: &str) -> DecoderError {
    let kind = if VIDEO_CODECS.contains(&codec) {
        DecoderKind::Video
    } else if AUDIO_CODECS.contains(&codec) || codec.starts_with("pcm_") {
        DecoderKind::Audio
    } else {
        DecoderKind::Other
    };
    let label = match codec {
        "hevc" => "HEVC (H.265)".to_string(),
        "h264" => "H.264".to_string(),
        "eac3" => "E-AC-3".to_string(),
        other => other.to_uppercase(),
    };
    let hint = if OS == "linux" {
        "Install a full FFmpeg build (on Fedora: RPM Fusion's ffmpeg instead of ffmpeg-free)."
    } else {
        "Install an mpv/FFmpeg build that includes this codec."
    };
    let message = match kind {
        DecoderKind::Video => {
            format!("Cannot play this video: your mpv has no {label} decoder. {hint}")
        }
        DecoderKind::Audio => {
            format!("No {label} audio decoder: playing without sound. {hint}")
        }
        DecoderKind::Other => format!("mpv has no decoder for '{codec}'."),
    };
    DecoderError {
        codec: codec.to_string(),
        kind,
        message,
    }
}

/// Lit la sortie de mpv ligne par ligne pendant toute la lecture. Chaque échec
/// de décodeur est signalé immédiatement sur `decoder_tx`. Renvoie toute la sortie,
/// qui sert de message d'erreur si mpv se termine en échec.
async fn collect_mpv_output<R>(
    output: R,
    decoder_tx: tokio::sync::mpsc::UnboundedSender<String>,
) -> String
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut lines = BufReader::new(output).lines();
    let mut collected = Vec::new();
    while let Ok(Some(line)) = lines.next_line().await {
        if let Some(codec) = parse_decoder_failure(&line) {
            let _ = decoder_tx.send(codec);
        }
        collected.push(line);
    }
    collected.join("\n")
}

/// Lance mpv et attend sa fin.
///
/// - `token` annulé (`cancel_play`, max streams) : mpv est tué, `Ok`.
/// - Pas de décodeur vidéo : toast, puis mpv est tué. Sinon il continuerait en
///   audio seul, sans fenêtre, en gardant la connexion au fournisseur. `Ok`,
///   car le toast suffit.
/// - Pas de décodeur audio : toast d'avertissement, la lecture continue.
/// - Sortie en échec : `Err` avec la sortie de mpv.
async fn run_mpv(args: Vec<String>, token: CancellationToken, app: &AppHandle) -> Result<()> {
    let mut cmd = Command::new(MPV_PATH.clone())
        .args(args)
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let (decoder_tx, mut decoder_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let output_task = cmd
        .stdout
        .take()
        .map(|stdout| tokio::spawn(collect_mpv_output(stdout, decoder_tx)));

    // `None` = mpv arrêté par l'app (annulation ou décodeur vidéo manquant).
    let status = loop {
        tokio::select! {
            status = cmd.wait() => break Some(status?),
            _ = token.cancelled() => {
                cmd.kill().await?;
                break None;
            }
            Some(codec) = decoder_rx.recv() => {
                let error = decoder_error(&codec);
                log::log(format!("mpv decoder failure: {}", error.message));
                if error.kind == DecoderKind::Other {
                    continue;
                }
                let _ = app.emit(DECODER_ERROR_EVENT, &error);
                if error.kind == DecoderKind::Video {
                    cmd.kill().await?;
                    break None;
                }
            }
        }
    };

    let output = match output_task {
        Some(task) => timeout(OUTPUT_DRAIN_TIMEOUT, task)
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or_default(),
        None => String::new(),
    };
    match status {
        None => Ok(()),
        Some(status) if status.success() => Ok(()),
        Some(_) if output.trim().is_empty() => {
            Err(anyhow::anyhow!("Mpv encountered an unknown error"))
        }
        Some(_) => Err(anyhow::anyhow!(output.trim_end().to_string())),
    }
}

/// Arguments mpv d'une bande-annonce : uniquement l'URL, le titre, le niveau de
/// logs, le décodage matériel (selon les réglages) et le chemin yt-dlp sur macOS.
fn get_trailer_args(url: &str, title: &str) -> Result<Vec<String>> {
    let settings = get_settings()?;
    let mut args = Vec::new();
    args.push(url.to_string());
    if settings.enable_hwdec.unwrap_or(true) {
        args.push(ARG_HWDEC.to_string());
    }
    if OS == "macos" && *MPV_PATH != MPV_BIN_NAME {
        args.push(format!("{}{}", ARG_YTDLP_PATH, *YTDLP_PATH));
    }
    args.push(format!("{ARG_TITLE}{title}"));
    args.push(ARG_MSG_LEVEL.to_string());
    Ok(args)
}

/// Sonde le socket IPC de mpv toutes les `PROGRESS_POLL_INTERVAL` et upsert la
/// position/duration dans la table `watch_progress`.
///
/// `playlist` : ids des canaux dans l'ordre de la playlist mpv (le premier est
/// celui lancé ; épisodes suivants ensuite). `playlist-pos` désigne le canal en
/// cours. Pour un épisode, chaque nouvel épisode atteint est daté
/// (`mark_episode_started`) : la série sait où en est l'utilisateur.
///
/// S'arrête quand le token est annulé (fin de lecture normale ou `cancel_play`).
/// Chaque lecture est bornée par `IPC_TIMEOUT` : un socket bloqué ne fige jamais
/// la tâche, et l'échec d'une sonde est ignoré (la playback n'est jamais bloquée).
async fn poll_watch_progress(
    socket_path: &str,
    playlist: &[i64],
    episode: bool,
    token: CancellationToken,
) {
    let mut current = playlist.first().copied();
    loop {
        tokio::select! {
            _ = token.cancelled() => break,
            _ = tokio::time::sleep(PROGRESS_POLL_INTERVAL) => {},
        }
        match sample_watch_progress(socket_path, playlist).await {
            Ok(Some(channel_id)) => {
                if episode && current != Some(channel_id) {
                    _ = sql::mark_episode_started(channel_id, now_timestamp())
                        .map_err(|e| log::log(format!("{:?}", e)));
                }
                current = Some(channel_id);
            }
            Ok(None) => {}
            Err(e) => eprintln!("watch progress poll failed: {e:?}"),
        }
    }
}

/// Lecture unique de `playlist-pos`, `time-pos` et `duration` via le socket
/// IPC, puis upsert pour le canal en cours. Renvoie ce canal.
///
/// Tant que mpv ouvre le flux, il peut ne pas répondre (le timeout expire) ou
/// répondre `property unavailable`. Ce n'est pas une erreur : on retente au
/// tick suivant, sans rien écrire dans le log.
async fn sample_watch_progress(socket_path: &str, playlist: &[i64]) -> Result<Option<i64>> {
    let mut stream = connect_ipc(socket_path).await?;

    let channel_id = if playlist.len() > 1 {
        let Some(position) = read_ipc_property(&mut stream, "playlist-pos", 3).await? else {
            return Ok(None);
        };
        match playlist.get(position.max(0.0) as usize) {
            Some(id) => *id,
            None => return Ok(None),
        }
    } else {
        *playlist.first().context("empty playlist")?
    };
    let (Some(position), Some(duration)) = (
        read_ipc_property(&mut stream, "time-pos", 1).await?,
        read_ipc_property(&mut stream, "duration", 2).await?,
    ) else {
        return Ok(Some(channel_id));
    };
    // Fin de lecture atteinte : on fige la position à la fin pour que la page
    // de détail n'affiche pas un « Resume » trompeur.
    let (position, duration) = if duration > 0.0 && position / duration >= FINISHED_RATIO {
        (duration, duration)
    } else {
        (position, duration)
    };
    sql::upsert_watch_progress(channel_id, position, duration, now_timestamp())?;
    Ok(Some(channel_id))
}

/// Connexion au socket IPC de mpv (Unix : socket AF_UNIX).
#[cfg(unix)]
async fn connect_ipc(socket_path: &str) -> Result<tokio::net::UnixStream> {
    timeout(IPC_TIMEOUT, tokio::net::UnixStream::connect(socket_path))
        .await
        .context("IPC connect timeout")?
        .context("IPC connect failed")
}

/// Connexion au socket IPC de mpv (Windows : named pipe). L'ouverture est
/// synchrone. Si le pipe est occupé ou absent, la sonde échoue et le tick
/// suivant réessaie.
#[cfg(windows)]
async fn connect_ipc(
    socket_path: &str,
) -> Result<tokio::net::windows::named_pipe::NamedPipeClient> {
    tokio::net::windows::named_pipe::ClientOptions::new()
        .open(socket_path)
        .context("IPC connect failed")
}

/// Envoie `get_property <name>` avec un `request_id` et lit la réponse.
///
/// mpv peut intercaler des lignes d'évènements : on ignore toute ligne qui ne
/// porte pas notre `request_id`. Renvoie `None` si la propriété n'est pas
/// disponible (flux en cours d'ouverture) ou si mpv ne répond pas à temps.
async fn read_ipc_property<S>(stream: &mut S, name: &str, request_id: u64) -> Result<Option<f64>>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let request = serde_json::json!({"command": ["get_property", name], "request_id": request_id});
    stream.write_all(format!("{}\n", request).as_bytes()).await?;
    let (reader, _writer) = tokio::io::split(&mut *stream);
    let mut reader = BufReader::new(reader);
    loop {
        let mut line = String::new();
        let Ok(read) = timeout(IPC_TIMEOUT, reader.read_line(&mut line)).await else {
            return Ok(None); // mpv occupé (ouverture du flux) : on retentera.
        };
        if read? == 0 {
            anyhow::bail!("IPC socket closed by mpv");
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            continue;
        };
        if value["request_id"].as_u64() != Some(request_id) {
            continue; // évènement ou autre réponse
        }
        return Ok(if value["error"].as_str() == Some("success") {
            value["data"].as_f64()
        } else {
            None
        });
    }
}

pub async fn cancel_play(
    source_id: i64,
    key: String,
    state: State<'_, Mutex<AppState>>,
) -> Result<()> {
    log::log(format!("Cancelling play for channel: {}", key));
    let token = crate::utils::remove_from_play_stop(state, &source_id, &key).await?;
    let token = token.context("no channel found")?;
    token.cancel();
    Ok(())
}

fn get_play_args(
    channel: &Channel,
    record: bool,
    record_path: Option<String>,
    source: &Option<Source>,
    socket_path: Option<&str>,
    start_from_sec: Option<f64>,
    following_episodes: &[(i64, String)],
) -> Result<Vec<String>> {
    let mut args = Vec::new();
    let settings = get_settings()?;
    let headers = sql::get_channel_headers_by_id(channel.id.context("no channel id?")?)?;
    let url = channel.url.clone().context("no url")?;
    if channel.episode_num.is_some() {
        // Reprise d'un épisode : seul le premier fichier démarre à la position
        // (bloc `--{ … --}` local au fichier), les suivants depuis le début.
        match start_from_sec {
            Some(start) => args.extend([
                "--{".to_string(),
                format!("{ARG_START}{start}"),
                url,
                "--}".to_string(),
            ]),
            None => args.push(url),
        }
        for (_, url) in following_episodes {
            args.push(url.clone());
        }
        args.push(ARG_NO_RESUME_PLAYBACK.to_string());
    } else {
        args.push(url);
    }
    if channel.media_type != media_type::LIVESTREAM {
        args.push(ARG_SAVE_POSITION_ON_QUIT.to_string());
        // Reprise forcée depuis une position précise (« depuis le début ») :
        // mpv ne doit pas écraser cette position avec la sienne.
        if let (Some(start), None) = (start_from_sec, channel.episode_num) {
            args.push(format!("{ARG_START}{start}"));
        }
    }
    // Phase 4 : IPC de progression (vrais films uniquement, jamais les livestreams).
    if let Some(socket_path) = socket_path {
        args.push(format!("{ARG_INPUT_IPC_SERVER}{socket_path}"));
    }
    if settings.use_stream_caching == Some(false) {
        let stream_caching_arg = format!("{ARG_CACHE}{ARG_NO}",);
        args.push(stream_caching_arg);
    }
    if settings.enable_hwdec.unwrap_or(true) {
        args.push(ARG_HWDEC.to_string());
    }
    if settings.enable_gpu.unwrap_or(false) {
        args.push(ARG_GPU_NEXT.to_string());
        args.push(ARG_GPU_PROFILE_HIGH_QUALITY.to_string());
    }
    if record {
        let path = if let Some(p) = record_path {
            p
        } else if let Some(p) = settings.recording_path.map(get_path) {
            p
        } else {
            get_path(get_default_record_path()?)
        };
        args.push(format!("{ARG_RECORD}{path}"));
    }
    if OS == "macos" && *MPV_PATH != MPV_BIN_NAME {
        args.push(format!("{}{}", ARG_YTDLP_PATH, *YTDLP_PATH));
    }
    args.push(format!("{}{}", ARG_TITLE, channel.name));
    args.push(ARG_MSG_LEVEL.to_string());
    if channel.media_type == media_type::LIVESTREAM {
        args.push(ARG_PREFETCH_PLAYLIST.to_string());
        args.push(ARG_LOOP_PLAYLIST.to_string());
    }
    if let Some(volume) = settings.volume {
        args.push(format!("{ARG_VOLUME}{volume}"));
    }
    if headers.is_some() || source.is_some() {
        set_headers(headers, &mut args, source);
    }
    if let Some(mpv_params) = settings.mpv_params {
        #[cfg(not(target_os = "windows"))]
        let mut params = shell_words::split(&mpv_params)?;
        #[cfg(target_os = "windows")]
        let mut params = winsplit::split(&mpv_params);
        args.append(&mut params);
    }
    Ok(args)
}

fn set_headers(
    headers: Option<ChannelHttpHeaders>,
    args: &mut Vec<String>,
    source: &Option<Source>,
) {
    let headers = headers.unwrap_or_default();
    let mut headers_vec: Vec<String> = Vec::with_capacity(2);
    if let Some(origin) = headers.http_origin {
        headers_vec.push(format!("{HTTP_ORIGIN}{origin}"));
    }
    if let Some(referrer) = headers.referrer {
        headers_vec.push(format!("{HTTP_REFERRER}{referrer}"));
    }
    if let Some(user_agent) = headers
        .user_agent
        .or_else(|| source.as_ref().and_then(|f| f.stream_user_agent.clone()))
    {
        args.push(format!("{ARG_USER_AGENT}{user_agent}"));
    }
    if let Some(ignore_ssl) = headers.ignore_ssl {
        if ignore_ssl == true {
            args.push(ARG_IGNORE_SSL.to_string());
        }
    }
    if headers_vec.len() > 0 {
        let headers = headers_vec.join(",");
        args.push(format!("{ARG_HTTP_HEADERS}{headers}"));
    }
}

fn get_path(path_str: String) -> String {
    let path = Path::new(&path_str);
    let path = path.join(get_file_name());
    return path.to_string_lossy().to_string();
}

fn get_file_name() -> String {
    let current_time = Local::now();
    let formatted_time = current_time.format("%Y-%m-%d-%H-%M-%S").to_string();
    format!("{formatted_time}.mp4")
}

#[cfg(test)]
mod tests_ipc {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    /// Simule mpv : lit la requête, puis écrit les lignes fournies.
    async fn fake_mpv(replies: &'static [&'static str]) -> Result<Option<f64>> {
        let (mut client, server) = tokio::io::duplex(1024);
        let server_task = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut line = String::new();
            BufReader::new(read).read_line(&mut line).await.unwrap();
            for reply in replies {
                write.write_all(format!("{reply}\n").as_bytes()).await.unwrap();
            }
            // Garder la connexion ouverte pour tester le timeout.
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        });
        let result = read_ipc_property(&mut client, "time-pos", 7).await;
        server_task.abort();
        result
    }

    #[tokio::test]
    async fn skips_events_and_reads_matching_response() {
        let value = fake_mpv(&[
            r#"{"event":"file-loaded"}"#,
            r#"{"data":1.0,"error":"success","request_id":3}"#,
            r#"{"data":42.5,"error":"success","request_id":7}"#,
        ])
        .await
        .unwrap();
        assert_eq!(value, Some(42.5));
    }

    #[tokio::test]
    async fn unavailable_property_returns_none_immediately() {
        let start = std::time::Instant::now();
        let value = fake_mpv(&[r#"{"error":"property unavailable","request_id":7}"#])
            .await
            .unwrap();
        assert_eq!(value, None);
        assert!(start.elapsed() < IPC_TIMEOUT);
    }

    #[tokio::test]
    async fn silent_mpv_returns_none_after_timeout() {
        let value = fake_mpv(&[]).await.unwrap();
        assert_eq!(value, None);
    }

    #[test]
    fn socket_paths_are_unique_per_launch() {
        assert_ne!(ipc_socket_path(1), ipc_socket_path(1));
    }
}

#[cfg(test)]
mod tests_decoder {
    use super::*;

    #[test]
    fn parses_decoder_failure_line() {
        assert_eq!(
            parse_decoder_failure("Failed to initialize a decoder for codec 'hevc'.").as_deref(),
            Some("hevc")
        );
        assert_eq!(
            parse_decoder_failure("[vd] Failed to initialize a decoder for codec 'eac3'.").as_deref(),
            Some("eac3")
        );
        assert_eq!(parse_decoder_failure("[ffmpeg] srt: Invalid color"), None);
    }

    #[test]
    fn classifies_codecs() {
        assert_eq!(decoder_error("hevc").kind, DecoderKind::Video);
        assert!(decoder_error("hevc").message.contains("HEVC (H.265)"));
        assert_eq!(decoder_error("eac3").kind, DecoderKind::Audio);
        assert_eq!(decoder_error("pcm_s16le").kind, DecoderKind::Audio);
        assert_eq!(decoder_error("hdmv_pgs_subtitle").kind, DecoderKind::Other);
    }

    #[tokio::test]
    async fn output_collector_reports_failures_and_keeps_output() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let output: &[u8] =
            b"Failed to initialize a decoder for codec 'hevc'.\n[ffmpeg] srt: Invalid color\n";
        let collected = collect_mpv_output(output, tx).await;
        assert_eq!(rx.recv().await.as_deref(), Some("hevc"));
        assert_eq!(
            collected,
            "Failed to initialize a decoder for codec 'hevc'.\n[ffmpeg] srt: Invalid color"
        );
    }
}
