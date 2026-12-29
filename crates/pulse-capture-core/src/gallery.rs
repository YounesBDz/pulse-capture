//! Gallery clip scanner, per-game folder naming, highlight bookmarks, storage auto-cap,
//! rename, and delete operations.

use std::collections::HashSet;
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
    pub game_folder: Option<String>,
    pub marker_count: usize,
}

/// Sanitizes a game/window title into a clean, safe Windows/Linux directory or filename segment.
pub fn sanitize_filename_segment(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(|c| c == '.' || c == ' ' || c == '_');
    let capped: String = trimmed.chars().take(42).collect();
    capped.trim().to_string()
}

/// Formats a clean local timestamp (`YYYY-MM-DD_HH-MM-SS_mmm`) without external crates.
pub fn format_local_timestamp_ms() -> String {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::SYSTEMTIME;
        use windows::Win32::System::SystemInformation::GetLocalTime;
        let st: SYSTEMTIME = unsafe { GetLocalTime() };
        format!(
            "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}_{:03}",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond, st.wMilliseconds
        )
    }
    #[cfg(not(windows))]
    {
        let ms = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        format!("{ms}")
    }
}

/// Builds a readable output path, optionally nested inside `<base_dir>/<GameName>/`.
pub fn build_clip_output_path(
    base_dir: &Path,
    game_title: Option<&str>,
    per_game_subfolders: bool,
    fallback_prefix: &str,
    ext: &str,
) -> Result<PathBuf> {
    let ts = format_local_timestamp_ms();
    let game_clean = game_title
        .map(sanitize_filename_segment)
        .filter(|s| !s.is_empty());

    let (target_dir, file_prefix) = match (game_clean, per_game_subfolders) {
        (Some(game), true) => (base_dir.join(&game), game),
        (Some(game), false) => (base_dir.to_path_buf(), game),
        (None, true) => (base_dir.join("Desktop"), fallback_prefix.to_string()),
        (None, false) => (base_dir.to_path_buf(), fallback_prefix.to_string()),
    };

    fs::create_dir_all(&target_dir)?;
    Ok(ensure_unique_path(
        &target_dir,
        &format!("{file_prefix}_{ts}"),
        ext,
    ))
}

/// Returns `<dir>/<stem>.<ext>` if unused, or `<dir>/<stem>_2.<ext>`, `_3`, etc. so
/// existing recordings, replays, screenshots, or trims are NEVER silently overwritten.
pub fn ensure_unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    for n in 2..=9999u32 {
        let candidate = dir.join(format!("{stem}_{n}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    first
}

/// Sidecar path for highlight bookmark timestamps (`<clip>.markers.json`).
pub fn markers_path_for(clip_path: &Path) -> PathBuf {
    let mut os = clip_path.as_os_str().to_os_string();
    os.push(".markers.json");
    PathBuf::from(os)
}

/// Saves sorted highlight bookmark timestamps (in seconds) next to a clip.
pub fn save_markers(clip_path: &Path, markers: &[f64]) -> Result<()> {
    if markers.is_empty() {
        return Ok(());
    }
    let mut sorted: Vec<f64> = markers
        .iter()
        .copied()
        .filter(|m| m.is_finite() && *m >= 0.0)
        .map(|m| (m * 100.0).round() / 100.0)
        .collect();
    sorted.sort_by(|a, b| a.total_cmp(b));
    sorted.dedup();
    if sorted.is_empty() {
        return Ok(());
    }
    let json =
        serde_json::to_string(&sorted).map_err(|e| CaptureError::InvalidConfig(e.to_string()))?;
    fs::write(markers_path_for(clip_path), json)?;
    Ok(())
}

/// Loads highlight bookmark timestamps (in seconds) for a clip if a sidecar exists.
pub fn load_markers(clip_path: &Path) -> Vec<f64> {
    let p = markers_path_for(clip_path);
    let Ok(raw) = fs::read_to_string(p) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<f64>>(&raw).unwrap_or_default()
}

/// Lists all `.mp4` videos and `.png` screenshots across one or more directories (and 1 level of
/// per-game subfolders), newest first.
pub fn list_clips_in_dirs(dirs: &[&Path]) -> Result<Vec<ClipItem>> {
    let mut clips = Vec::new();
    let mut seen = HashSet::new();

    for dir in dirs {
        if !dir.exists() {
            continue;
        }
        scan_dir_level(dir, None, 0, &mut seen, &mut clips)?;
    }

    clips.sort_by_key(|a| std::cmp::Reverse(a.created_ms));
    Ok(clips)
}

fn scan_dir_level(
    dir: &Path,
    game_folder: Option<&str>,
    depth: u8,
    seen: &mut HashSet<String>,
    clips: &mut Vec<ClipItem>,
) -> Result<()> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth == 0
                && let Some(folder_name) = path.file_name().and_then(|n| n.to_str())
                && !folder_name.eq_ignore_ascii_case("Replays")
                && !folder_name.starts_with('.')
            {
                let _ = scan_dir_level(&path, Some(folder_name), depth + 1, seen, clips);
            }
            continue;
        }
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

        let Ok(meta) = entry.metadata() else {
            continue;
        };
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

        let marker_count = if kind == "video" {
            load_markers(&path).len()
        } else {
            0
        };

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
            game_folder: game_folder.map(String::from),
            marker_count,
        });
    }
    Ok(())
}

/// Lists all `.mp4` videos and `.png` screenshots in `dir`, newest first.
pub fn list_clips(dir: &Path) -> Result<Vec<ClipItem>> {
    list_clips_in_dirs(&[dir])
}

/// Enforces `max_storage_gb` across `dirs` by deleting oldest non-favorited clips until total size
/// fits within the limit. Returns the number of clips removed.
pub fn enforce_storage_cap(dirs: &[&Path], max_storage_gb: u32, favorites: &[String]) -> usize {
    if max_storage_gb == 0 {
        return 0;
    }
    let max_bytes = (max_storage_gb as u64) * 1024 * 1024 * 1024;
    enforce_storage_cap_bytes(dirs, max_bytes, favorites)
}

/// Byte-level storage cap helper (used directly by unit tests).
pub fn enforce_storage_cap_bytes(dirs: &[&Path], max_bytes: u64, favorites: &[String]) -> usize {
    let Ok(mut clips) = list_clips_in_dirs(dirs) else {
        return 0;
    };
    let mut total: u64 = clips.iter().map(|c| c.size_bytes).sum();
    if total <= max_bytes {
        return 0;
    }
    let fav_set: HashSet<String> = favorites.iter().map(|s| s.to_ascii_lowercase()).collect();
    // Oldest first so newest clips are always kept.
    clips.sort_by_key(|c| c.created_ms);
    let mut deleted = 0usize;
    for clip in clips {
        if total <= max_bytes {
            break;
        }
        if fav_set.contains(&clip.path.to_ascii_lowercase()) {
            continue;
        }
        if delete_clip(Path::new(&clip.path)).is_ok() {
            total = total.saturating_sub(clip.size_bytes);
            deleted += 1;
        }
    }
    deleted
}

fn read_mp4_meta(path: &Path, size_bytes: u64) -> (Option<f64>, Option<u32>, Option<u32>) {
    let Ok(f) = File::open(path) else {
        return (None, None, None);
    };
    let reader = BufReader::new(f);
    let Ok(mp4_file) = mp4::Mp4Reader::read_header(reader, size_bytes) else {
        return (None, None, None);
    };
    let mut dur = mp4_file.duration().as_secs_f64();
    let mut dims = (None, None);
    let mut video_timescale: u32 = 90_000;
    for track in mp4_file.tracks().values() {
        if let Ok(mp4::TrackType::Video) = track.track_type() {
            dims = (Some(track.width() as u32), Some(track.height() as u32));
            if track.timescale() > 0 {
                video_timescale = track.timescale();
            }
            break;
        }
    }
    // Crash-safe fragmented MP4 (fMP4) stores duration in `moof` fragments rather than `mvhd`.
    if dur <= 0.0
        && let Some(fmp4_dur) = scan_fmp4_duration_sec(path, video_timescale)
    {
        dur = fmp4_dur;
    }
    (
        if dur > 0.0 {
            Some((dur * 10.0).round() / 10.0)
        } else {
            None
        },
        dims.0,
        dims.1,
    )
}

/// Fast pure-Rust ISO BMFF `moof` duration scanner for crash-safe fragmented MP4 files.
/// Scans top-level boxes (seeking over `mdat` payloads) and sums Track 1 `trun` durations.
pub fn scan_fmp4_duration_sec(path: &Path, video_timescale: u32) -> Option<f64> {
    use std::io::{Read, Seek, SeekFrom};

    let mut f = File::open(path).ok()?;
    let file_len = f.metadata().ok()?.len();
    let mut pos: u64 = 0;
    let mut max_end_ticks: u64 = 0;
    let mut total_ticks: u64 = 0;

    while pos + 8 <= file_len {
        f.seek(SeekFrom::Start(pos)).ok()?;
        let mut hdr = [0u8; 8];
        if f.read_exact(&mut hdr).is_err() {
            break;
        }
        let mut box_size = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as u64;
        let box_type = [hdr[4], hdr[5], hdr[6], hdr[7]];
        let mut hdr_len = 8u64;
        if box_size == 1 {
            let mut ext = [0u8; 8];
            if f.read_exact(&mut ext).is_err() {
                break;
            }
            box_size = u64::from_be_bytes(ext);
            hdr_len = 16;
        } else if box_size == 0 {
            box_size = file_len - pos;
        }
        if box_size < hdr_len || pos + box_size > file_len {
            break;
        }

        if &box_type == b"moof" && box_size <= 8 * 1024 * 1024 {
            let body_len = (box_size - hdr_len) as usize;
            let mut body = vec![0u8; body_len];
            if f.read_exact(&mut body).is_ok()
                && let Some((base_dts, dur_sum)) = parse_moof_track1_timing(&body)
            {
                total_ticks = total_ticks.saturating_add(dur_sum);
                max_end_ticks = max_end_ticks.max(base_dts.saturating_add(dur_sum));
            }
        }
        pos += box_size;
    }

    let ticks = max_end_ticks.max(total_ticks);
    if ticks == 0 {
        return None;
    }
    Some(ticks as f64 / video_timescale.max(1) as f64)
}

fn parse_moof_track1_timing(moof_body: &[u8]) -> Option<(u64, u64)> {
    let mut off = 0usize;
    while off + 8 <= moof_body.len() {
        let sz = u32::from_be_bytes(moof_body[off..off + 4].try_into().ok()?) as usize;
        let ty = &moof_body[off + 4..off + 8];
        if sz < 8 || off + sz > moof_body.len() {
            break;
        }
        if ty == b"traf" {
            let traf = &moof_body[off + 8..off + sz];
            if let Some((tid, base_dts, dur_sum)) = parse_traf_timing(traf)
                && tid == 1
            {
                return Some((base_dts, dur_sum));
            }
        }
        off += sz;
    }
    None
}

fn parse_traf_timing(traf: &[u8]) -> Option<(u32, u64, u64)> {
    let mut off = 0usize;
    let mut track_id = 0u32;
    let mut base_dts = 0u64;
    let mut dur_sum = 0u64;
    let mut default_dur = 0u32;

    while off + 8 <= traf.len() {
        let sz = u32::from_be_bytes(traf[off..off + 4].try_into().ok()?) as usize;
        let ty = &traf[off + 4..off + 8];
        if sz < 8 || off + sz > traf.len() {
            break;
        }
        let body = &traf[off + 8..off + sz];
        match ty {
            b"tfhd" if body.len() >= 8 => {
                let flags = u32::from_be_bytes(body[0..4].try_into().ok()?) & 0x00FF_FFFF;
                track_id = u32::from_be_bytes(body[4..8].try_into().ok()?);
                let mut cur = 8usize;
                if (flags & 0x01) != 0 {
                    cur += 8; // base_data_offset
                }
                if (flags & 0x02) != 0 {
                    cur += 4; // sample_description_index
                }
                if (flags & 0x08) != 0 && cur + 4 <= body.len() {
                    default_dur = u32::from_be_bytes(body[cur..cur + 4].try_into().ok()?);
                }
            }
            b"tfdt" if body.len() >= 8 => {
                let version = body[0];
                if version == 1 && body.len() >= 12 {
                    base_dts = u64::from_be_bytes(body[4..12].try_into().ok()?);
                } else {
                    base_dts = u32::from_be_bytes(body[4..8].try_into().ok()?) as u64;
                }
            }
            b"trun" if body.len() >= 8 => {
                let flags = u32::from_be_bytes(body[0..4].try_into().ok()?) & 0x00FF_FFFF;
                let count = u32::from_be_bytes(body[4..8].try_into().ok()?);
                let mut cur = 8usize;
                if (flags & 0x001) != 0 {
                    cur += 4; // data_offset
                }
                if (flags & 0x004) != 0 {
                    cur += 4; // first_sample_flags
                }
                let has_dur = (flags & 0x100) != 0;
                let has_size = (flags & 0x200) != 0;
                let has_flags = (flags & 0x400) != 0;
                let has_cto = (flags & 0x800) != 0;
                let per_sample =
                    (has_dur as usize + has_size as usize + has_flags as usize + has_cto as usize)
                        * 4;
                for _ in 0..count {
                    if cur + per_sample > body.len() {
                        break;
                    }
                    if has_dur {
                        let d = u32::from_be_bytes(body[cur..cur + 4].try_into().ok()?);
                        dur_sum = dur_sum.saturating_add(d as u64);
                    } else {
                        dur_sum = dur_sum.saturating_add(default_dur as u64);
                    }
                    cur += per_sample;
                }
            }
            _ => {}
        }
        off += sz;
    }

    if track_id == 0 {
        None
    } else {
        Some((track_id, base_dts, dur_sum))
    }
}

/// Renames a clip safely within its parent directory, preserving its extension and bookmark sidecar.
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
    let old_m = markers_path_for(old_path);
    if old_m.exists() {
        let _ = fs::rename(old_m, markers_path_for(&dest));
    }
    Ok(dest)
}

/// Deletes a clip and its optional bookmark sidecar from disk.
pub fn delete_clip(path: &Path) -> Result<()> {
    if path.exists() {
        fs::remove_file(path)?;
    }
    let m = markers_path_for(path);
    if m.exists() {
        let _ = fs::remove_file(m);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_game_names_and_enforces_storage_cap_preserving_favorites() {
        assert_eq!(
            sanitize_filename_segment("Counter-Strike 2: Live!"),
            "Counter-Strike 2_ Live!"
        );
        assert_eq!(sanitize_filename_segment("  <>:  "), "");

        let dir = std::env::temp_dir().join("pulse_storage_cap_test");
        let _ = fs::remove_dir_all(&dir);
        let game_dir = dir.join("Valorant");
        fs::create_dir_all(&game_dir).unwrap();

        let fav_clip = game_dir.join("clip_fav.mp4");
        let old_clip = game_dir.join("clip_old.mp4");
        let new_clip = game_dir.join("clip_new.mp4");

        fs::write(&fav_clip, vec![1u8; 600]).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(25));
        fs::write(&old_clip, vec![2u8; 600]).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(25));
        fs::write(&new_clip, vec![3u8; 600]).unwrap();

        save_markers(&fav_clip, &[12.4, 3.2, 12.4]).unwrap();
        assert_eq!(load_markers(&fav_clip), vec![3.2, 12.4]);

        let favs = vec![fav_clip.to_string_lossy().into_owned()];
        let removed = enforce_storage_cap_bytes(&[dir.as_path()], 1300, &favs);
        assert_eq!(removed, 1);
        assert!(fav_clip.exists(), "favorite clip must never be deleted");
        assert!(
            !old_clip.exists(),
            "oldest non-favorite clip must be deleted"
        );
        assert!(new_clip.exists(), "newest clip must remain");

        let _ = fs::remove_dir_all(&dir);
    }
}
