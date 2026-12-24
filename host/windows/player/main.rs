#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

use exact_plan::{Plan, Value};
use exact_windows::{Answer, AudioFile, Calls, MediaFiles, PlaylistNames, Sources};
use std::{collections::HashMap, path::PathBuf};

#[cfg(test)]
#[path = "../tests/player/app.rs"]
mod player_tests;

const MAX_TRACKS: usize = 32;
const MAX_BYTES: u64 = 64 << 20;

fn plan() -> Result<Plan, String> {
    Plan::decode(include_bytes!(concat!(env!("OUT_DIR"), "/player.plan")))
        .map_err(|e| format!("Cannot load Player: {e:?}"))
}

struct Playlist {
    files: MediaFiles,
    names: Option<PlaylistNames>,
    seed: u32,
    rows: Vec<(String, String, &'static str)>,
}

impl Playlist {
    fn select(
        paths: &[PathBuf],
        review: impl FnOnce(PlaylistNames) -> Result<Vec<PathBuf>, String>,
        confirm: impl FnOnce() -> bool,
    ) -> Result<Option<Self>, String> {
        let selected = selected_tracks(paths, review)?;
        if selected.is_empty() {
            return Ok(None);
        }
        let paths: Vec<_> = selected.iter().map(PathBuf::as_path).collect();
        let prefix = getrandom::u64().map_err(|e| e.to_string())?;
        let mut rows = Vec::new();
        let mut tracks = Vec::new();
        for (i, path) in paths.iter().enumerate() {
            let ext = path.extension().unwrap_or_default();
            let (format, mime) = if ext.eq_ignore_ascii_case("wav") {
                ("WAV", "audio/wav")
            } else if ext.eq_ignore_ascii_case("mp3") {
                ("MP3", "audio/mpeg")
            } else if ext.eq_ignore_ascii_case("mp4") {
                ("MP4", "video/mp4")
            } else {
                return Err("Choose WAV, MP3 or MP4 files.".into());
            };
            let title = path.file_stem().unwrap_or_default().to_string_lossy();
            let id = format!("{prefix:x}-{i}");
            tracks.push((id.clone(), *path, mime));
            rows.push((id, title.into_owned(), format));
        }
        let files = if let Some(files) = snapshots(&tracks)? {
            files
        } else if confirm() {
            selected_files(&tracks)?
        } else {
            return Ok(None);
        };
        Ok(Some(Self {
            files,
            names: PlaylistNames::new(&paths),
            seed: getrandom::u32().map_err(|e| e.to_string())?,
            rows,
        }))
    }
}

type Track<'a> = (String, &'a std::path::Path, &'static str);

fn snapshots(tracks: &[Track]) -> Result<Option<MediaFiles>, String> {
    let mut remaining = MAX_BYTES;
    let mut files = HashMap::new();
    for &(ref id, path, mime) in tracks {
        let Some(bytes) = exact_windows::bounded_snapshot(path, remaining)? else {
            return Ok(None);
        };
        remaining -= bytes.len() as u64;
        files.insert(
            id.clone(),
            AudioFile {
                mime,
                bytes: bytes.into(),
            },
        );
    }
    Ok(Some(MediaFiles::Snapshots(files.into())))
}

#[cfg(windows)]
fn selected_files(tracks: &[Track]) -> Result<MediaFiles, String> {
    let mut remaining = 64u64 << 30;
    let mut files = HashMap::new();
    for &(ref id, path, mime) in tracks {
        let track = exact_windows::LocalTrack::open(path, mime).map_err(|e| {
            format!(
                "Cannot hold {} for reading. Close any writer and choose a local file. {e}",
                path.display()
            )
        })?;
        remaining = remaining
            .checked_sub(track.size())
            .ok_or("Choose at most 64 GiB of media.")?;
        files.insert(id.clone(), track);
    }
    Ok(MediaFiles::Selected(files.into()))
}

#[cfg(not(windows))]
fn selected_files(_: &[Track]) -> Result<MediaFiles, String> {
    Err("Local media streams require Windows.".into())
}

// Playlist text can reorder a grant. It never becomes a path.
fn selected_tracks(
    paths: &[PathBuf],
    review: impl FnOnce(PlaylistNames) -> Result<Vec<PathBuf>, String>,
) -> Result<Vec<PathBuf>, String> {
    if paths.is_empty() {
        return Err("Choose media files or a playlist.".into());
    }
    let mut media = Vec::new();
    let mut list = None;
    for path in paths {
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("m3u8"))
        {
            if list.replace(path).is_some() {
                return Err("Choose only one .m3u8 playlist with its media files.".into());
            }
        } else {
            if media.len() == MAX_TRACKS {
                return Err("Choose at most 32 media files.".into());
            }
            media.push(path.clone());
        }
    }
    let Some(list) = list else { return Ok(media) };
    let bytes = exact_windows::snapshot(list, 65536, "Choose a playlist up to 64 KiB.")?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "Save the playlist in UTF-8.")?;
    if media.is_empty() {
        let shown = PlaylistNames::parse(text)
            .ok_or("List 1 to 32 unique WAV, MP3 or MP4 filenames, one per line, without paths.")?;
        media = review(shown)?;
        if media.is_empty() {
            return Ok(media);
        }
    }
    let paths: Vec<_> = media.iter().map(PathBuf::as_path).collect();
    let names = PlaylistNames::new(&paths).ok_or("Choose unique, plain media filenames.")?;
    let order = names
        .order(text)
        .ok_or("Use one exact filename per line and select all and only the listed tracks.")?;
    Ok(order.into_iter().map(|i| media[i].clone()).collect())
}

struct Review(PlaylistNames);

impl Sources for Review {
    const NAMES: &'static [&'static str] = &["playlistNames"];
    const PICKER_SHORTCUT: Option<&'static (char, &'static str)> = Some(&('o', "choose"));
}

impl Calls for Review {
    fn call(&mut self, _: &str, _: &[Value], answer: Answer) {
        let names = self.0.names().iter().map(|name| Value::str(name)).collect();
        answer.give(Ok(Value::list(names)));
    }
}

fn review_plan() -> Result<Plan, String> {
    Plan::decode(include_bytes!(concat!(env!("OUT_DIR"), "/review.plan")))
        .map_err(|e| format!("Cannot load playlist review: {e:?}"))
}

#[cfg(windows)]
fn review(names: PlaylistNames) -> Result<Vec<PathBuf>, String> {
    let choice = exact_windows::run_picker(review_plan()?, Review(names), "accepted")?;
    if choice.as_deref() != Some("choose") {
        return Ok(Vec::new());
    }
    exact_windows::choose(
        "Choose the tracks listed in your playlist",
        Some(("Tracks", "*.wav;*.mp3;*.mp4")),
    )
    .map_err(|e| e.to_string())
}

impl Sources for Playlist {
    const COMMAND_BUTTONS: bool = true;
    const SCROLL_BUTTONS: bool = true;
    const RANGE_CONTROLS: bool = true;
    const NAMES: &'static [&'static str] = &["playlist"];
    const TEXT_EXPORT: bool = true;
    const MANIFEST: Option<&'static str> = Some(include_str!("../../../apps/player/app.json"));
    const ROOT_HORIZONTAL: bool = true;
    const BUTTON_KEYS: bool = true;
    const MEDIA_KEYS: bool = true;
    const FULL_SCREEN: bool = true;
    const VIDEO: bool = true;
    const MEDIA_TIME: bool = true;
    const MEDIA_SEEK: bool = true;
    const MEDIA_VOLUME: bool = true;
    const MEDIA_RATE: bool = true;
    const SYSTEM_PLAYBACK: bool = true;
    const SYSTEM_TRACKS: bool = true;

    fn playlist_names(&self) -> Option<&PlaylistNames> {
        self.names.as_ref()
    }

    fn media(&self) -> Option<MediaFiles> {
        Some(self.files.clone())
    }
}

impl Calls for Playlist {
    fn call(&mut self, _: &str, _: &[Value], answer: Answer) {
        let tracks = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, (id, title, format))| {
                let name = self
                    .names
                    .as_ref()
                    .map_or("", |names| names.names()[i].as_str());
                Value::record(vec![
                    Value::str(id),
                    Value::str(title),
                    Value::str(format),
                    Value::str(name),
                ])
            })
            .collect();
        answer.give(Ok(Value::record(vec![
            Value::list(tracks),
            Value::Number(self.seed.into()),
        ])));
    }
}

#[cfg(not(windows))]
fn main() -> Result<(), String> {
    Err("Run Player on Windows.".into())
}

#[cfg(windows)]
fn launch() -> Result<(), String> {
    let mut paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if paths.is_empty() {
        paths = exact_windows::choose(
            "Select media files and an optional playlist",
            Some(("Tracks and playlists", "*.wav;*.mp3;*.mp4;*.m3u8")),
        )
        .map_err(|e| e.to_string())?;
        if paths.is_empty() {
            return Ok(());
        }
    }
    let selection = Playlist::select(&paths, review, || {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::*;
        unsafe {
            MessageBoxW(None,
                w!("This selection exceeds 64 MiB. Play directly from the local files?\n\nOther apps may be unable to edit these files until you close Player. Choose up to 64 GiB in total."),
                w!("Play from disk"), MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION) == IDYES
        }
    })?;
    if let Some(queue) = selection {
        exact_windows::run_with_calls(plan()?, queue)?;
    }
    Ok(())
}

#[cfg(windows)]
fn main() -> Result<(), String> {
    exact_windows::run_desktop("Player", launch)
}
