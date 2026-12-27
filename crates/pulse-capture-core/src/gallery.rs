//! Gallery clip scanner, metadata reader, rename, and delete operations.

use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Serialize;

use crate::error::{CaptureError, Result};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipItem {
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: String, // "video" | "screenshot"
    pub size_bytes: u64,
    pub created_ms: u64,
    pub duration_sec: Option<f64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Lists all `.mp4` videos and `.png` screenshots across one or more directories, newest first.
pub fn list_clips_in_dirs(dirs: &[&Path]) -> Result<Vec<ClipItem>> {
    let mut clips = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for dir in dirs {
        if !dir.exists() {
            continue;
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let path_str = path.to_string_lossy().into_owned();
            if !seen.insert(path_str.clone()) {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_default();

            let kind = match ext.as_str() {
                "mp4" => "video",
                "png" => "screenshot",
                _ => continue,
            };

            let meta = entry.metadata()?;
            let size_bytes = meta.len();
            let created_ms = meta
                .modified()
                .or_else(|_| meta.created())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);

            let (duration_sec, width, height) = if kind == "video" {
                read_mp4_meta(&path, size_bytes)
            } else {
                (None, None, None)
            };

            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("clip")
                .to_string();

            clips.push(ClipItem {
                id: path_str.clone(),
                name,
                path: path_str,
                kind: kind.to_string(),
                size_bytes,
                created_ms,
                duration_sec,
                width,
                height,
            });
        }
    }

    clips.sort_by_key(|a| std::cmp::Reverse(a.created_ms));
    Ok(clips)
}

/// Lists all `.mp4` videos and `.png` screenshots in `dir`, newest first.
pub fn list_clips(dir: &Path) -> Result<Vec<ClipItem>> {
    list_clips_in_dirs(&[dir])
}

fn read_mp4_meta(path: &Path, size_bytes: u64) -> (Option<f64>, Option<u32>, Option<u32>) {
    let Ok(f) = File::open(path) else {
        return (None, None, None);
    };
    let reader = BufReader::new(f);
    let Ok(mp4_file) = mp4::Mp4Reader::read_header(reader, size_bytes) else {
        return (None, None, None);
    };
    let dur = mp4_file.duration().as_secs_f64();
    let mut dims = (None, None);
    for track in mp4_file.tracks().values() {
        if let Ok(mp4::TrackType::Video) = track.track_type() {
            dims = (Some(track.width() as u32), Some(track.height() as u32));
            break;
        }
    }
    (Some((dur * 10.0).round() / 10.0), dims.0, dims.1)
}

/// Renames a clip safely within its parent directory, preserving its file extension.
pub fn rename_clip(old_path: &Path, new_stem: &str) -> Result<PathBuf> {
    let raw_clean: String = new_stem
        .trim()
        .chars()
        .filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    let clean = raw_clean.trim_matches(|c| c == '.' || c == ' ');
    if clean.is_empty() {
        return Err(CaptureError::InvalidConfig(
            "New clip name cannot be empty or invalid".into(),
        ));
    }
    let ext = old_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("mp4");
    let parent = old_path
        .parent()
        .ok_or_else(|| CaptureError::InvalidConfig("Invalid clip path".into()))?;
    let dest = parent.join(format!("{clean}.{ext}"));
    if dest.exists() {
        return Err(CaptureError::InvalidConfig(
            "A clip with that name already exists".into(),
        ));
    }
    fs::rename(old_path, &dest)?;
    Ok(dest)
}

/// Deletes a clip from disk.
pub fn delete_clip(path: &Path) -> Result<()> {
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}
