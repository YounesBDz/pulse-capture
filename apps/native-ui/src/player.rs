//! Pure-Rust in-app MP4 video player streaming decoded RGBA frames into an `egui::TextureHandle`.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use egui::{ColorImage, TextureHandle, TextureOptions};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const PLAYER_FPS: f64 = 30.0;
const PLAYER_WIDTH: usize = 960;
const PLAYER_HEIGHT: usize = 540;

struct VideoFrameMsg {
    rgba: Vec<u8>,
    pts_sec: f64,
}

/// Real-time in-app video player for `.mp4` clips in `egui`.
pub struct InAppVideoPlayer {
    pub clip_path: String,
    pub duration_sec: f64,
    pub current_sec: f64,
    pub playing: bool,
    texture: Option<TextureHandle>,
    frame_rx: Option<Receiver<VideoFrameMsg>>,
    stop_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl InAppVideoPlayer {
    pub fn open(clip_path: String, duration_sec: f64) -> Self {
        let mut player = Self {
            clip_path,
            duration_sec: duration_sec.max(0.1),
            current_sec: 0.0,
            playing: true,
            texture: None,
            frame_rx: None,
            stop_flag: Arc::new(AtomicBool::new(false)),
            pause_flag: Arc::new(AtomicBool::new(false)),
            worker: None,
        };
        player.start_from(0.0);
        player
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.pause_flag.store(!self.playing, Ordering::Relaxed);
        if self.playing && self.current_sec >= self.duration_sec - 0.15 {
            self.seek(0.0);
        }
    }

    pub fn seek(&mut self, sec: f64) {
        let target = sec.clamp(0.0, self.duration_sec);
        self.current_sec = target;
        self.start_from(target);
    }

    /// Pulls the latest decoded frame into the GPU texture (non-blocking).
    pub fn update_texture(&mut self, ctx: &egui::Context) -> Option<&TextureHandle> {
        let mut latest: Option<VideoFrameMsg> = None;
        if let Some(ref rx) = self.frame_rx {
            while let Ok(msg) = rx.try_recv() {
                latest = Some(msg);
            }
        }
        if let Some(msg) = latest {
            self.current_sec = msg.pts_sec.min(self.duration_sec);
            let img = ColorImage::from_rgba_unmultiplied([PLAYER_WIDTH, PLAYER_HEIGHT], &msg.rgba);
            if let Some(ref mut tex) = self.texture {
                tex.set(img, TextureOptions::LINEAR);
            } else {
                self.texture = Some(ctx.load_texture(
                    "in_app_video_frame",
                    img,
                    TextureOptions::LINEAR,
                ));
            }
        }
        self.texture.as_ref()
    }

    fn stop_worker(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
        self.frame_rx = None;
    }

    fn start_from(&mut self, start_sec: f64) {
        self.stop_worker();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let pause_flag = Arc::new(AtomicBool::new(!self.playing));
        self.stop_flag = Arc::clone(&stop_flag);
        self.pause_flag = Arc::clone(&pause_flag);

        let (tx, rx): (Sender<VideoFrameMsg>, Receiver<VideoFrameMsg>) =
            crossbeam_channel::bounded(2);
        self.frame_rx = Some(rx);

        let path = self.clip_path.clone();
        self.worker = thread::Builder::new()
            .name("pulse-video-player".into())
            .spawn(move || {
                stream_video_frames(&path, start_sec, stop_flag, pause_flag, tx);
            })
            .ok();
    }
}

impl Drop for InAppVideoPlayer {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

fn stream_video_frames(
    path: &str,
    start_sec: f64,
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    tx: Sender<VideoFrameMsg>,
) {
    let mut child = match Command::new("ffmpeg")
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-loglevel",
            "quiet",
            "-ss",
            &format!("{start_sec:.3}"),
            "-i",
            path,
            "-vf",
            &format!(
                "scale={PLAYER_WIDTH}:{PLAYER_HEIGHT}:force_original_aspect_ratio=decrease,pad={PLAYER_WIDTH}:{PLAYER_HEIGHT}:(ow-iw)/2:(oh-ih)/2:color=#0B0D14"
            ),
            "-r",
            "30",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return,
    };

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        return;
    };

    let frame_bytes = PLAYER_WIDTH * PLAYER_HEIGHT * 4;
    let frame_dur = Duration::from_secs_f64(1.0 / PLAYER_FPS);
    let mut frame_idx = 0u64;
    let mut next_tick = Instant::now();

    while !stop.load(Ordering::Relaxed) {
        if pause.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(20));
            next_tick = Instant::now();
            continue;
        }

        let mut buf = vec![0u8; frame_bytes];
        if stdout.read_exact(&mut buf).is_err() {
            break;
        }

        let pts_sec = start_sec + (frame_idx as f64 / PLAYER_FPS);
        frame_idx += 1;

        let _ = tx.try_send(VideoFrameMsg { rgba: buf, pts_sec });

        next_tick += frame_dur;
        let now = Instant::now();
        if next_tick > now {
            thread::sleep(next_tick - now);
        } else {
            next_tick = now;
        }
    }

    let _ = child.kill();
    let _ = child.wait();
}
