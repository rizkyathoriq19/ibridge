use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    io::{BufReader, Read},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const UXPLAY: &str = "/usr/bin/uxplay";
const STDBUF: &str = "/usr/bin/stdbuf";
const INSPECT: &str = "/usr/bin/gst-inspect-1.0";
const PORT: &str = "35000";
type Logs = Arc<Mutex<VecDeque<String>>>;

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Decoder {
    Auto,
    Vaapi,
    Software,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Renderer {
    Wayland,
    Opengl,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Quality {
    Hd,
    FullHd,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum FrameRate {
    Fps30,
    Fps60,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MirrorOptions {
    decoder: Decoder,
    renderer: Renderer,
    quality: Quality,
    frame_rate: FrameRate,
    sync: bool,
}
impl MirrorOptions {
    fn decoder(self) -> &'static str {
        match self.decoder {
            Decoder::Auto => "decodebin",
            Decoder::Vaapi => "vah264dec",
            Decoder::Software => "avdec_h264",
        }
    }
    fn renderer(self) -> &'static str {
        match self.renderer {
            Renderer::Wayland => "waylandsink",
            Renderer::Opengl => "glimagesink",
        }
    }
    fn args(self) -> Vec<&'static str> {
        let size = match self.quality {
            Quality::Hd => "1280x720",
            Quality::FullHd => "1920x1080",
        };
        let fps = match self.frame_rate {
            FrameRate::Fps30 => "30",
            FrameRate::Fps60 => "60",
        };
        let mut args = vec![
            "-rc",
            "/dev/null",
            "-n",
            "iBridge",
            "-nh",
            "-pw",
            "-p",
            PORT,
            "-s",
            size,
            "-fps",
            fps,
            "-vd",
            self.decoder(),
            "-vs",
            self.renderer(),
            "-vsync",
        ];
        if !self.sync {
            args.push("no");
        }
        args.extend(["-FPSdata", "-a"]);
        args
    }
}

struct Session {
    child: Child,
    logs: Logs,
}
struct Manager {
    session: Option<Session>,
    last_exit: Option<String>,
    closing: bool,
}
static OPERATION: Mutex<()> = Mutex::new(());
static MANAGER: Mutex<Manager> = Mutex::new(Manager {
    session: None,
    last_exit: None,
    closing: false,
});

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MirrorStatus {
    available: bool,
    running: bool,
    last_exit: Option<String>,
    logs: Vec<String>,
}

fn installed() -> bool {
    Path::new(UXPLAY).is_file() && Path::new(STDBUF).is_file() && Path::new(INSPECT).is_file()
}

// Bound memory even when a subprocess prints an extremely long line.
fn capture(reader: impl Read + Send + 'static, logs: Logs) {
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut buf = [0_u8; 1024];
        let mut line = Vec::with_capacity(512);
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            for &byte in &buf[..n] {
                if byte == b'\n' {
                    if !line.is_empty() {
                        let text: String = String::from_utf8_lossy(&line)
                            .chars()
                            .filter(|c| !c.is_control())
                            .collect();
                        if let Ok(mut ring) = logs.lock() {
                            if ring.len() == 40 {
                                ring.pop_front();
                            }
                            ring.push_back(text);
                        }
                    }
                    line.clear();
                } else if line.len() < 512 {
                    line.push(byte);
                }
            }
        }
    });
}

fn refresh(manager: &mut Manager) -> Result<(), String> {
    if let Some(session) = manager.session.as_mut() {
        if let Some(exit) = session.child.try_wait().map_err(|e| e.to_string())? {
            manager.last_exit = Some(format!("Receiver exited: {exit}"));
            manager.session = None; // Discard session logs, including PIN.
        }
    }
    Ok(())
}
fn status(manager: &mut Manager) -> Result<MirrorStatus, String> {
    refresh(manager)?;
    let logs = match &manager.session {
        Some(session) => session
            .logs
            .lock()
            .map_err(|_| "Receiver log unavailable")?
            .iter()
            .cloned()
            .collect(),
        None => Vec::new(),
    };
    Ok(MirrorStatus {
        available: installed(),
        running: manager.session.is_some(),
        last_exit: manager.last_exit.clone(),
        logs,
    })
}
fn inspect(element: &str) -> Result<(), String> {
    let mut child = Command::new(INSPECT)
        .arg(element)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Cannot run GStreamer inspection: {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(exit)) if exit.success() => return Ok(()),
            Ok(Some(_)) => return Err(format!("GStreamer element not available: {element}")),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("GStreamer inspection failed: {element}"));
            }
        }
    }
}
fn start(options: MirrorOptions) -> Result<MirrorStatus, String> {
    let _operation = OPERATION
        .lock()
        .map_err(|_| "Receiver operation unavailable")?;
    // Run dependency probes without holding the state mutex.
    if !installed() {
        return Err("Install UxPlay, coreutils and GStreamer first".into());
    }
    inspect(options.decoder())?;
    inspect(options.renderer())?;
    let mut manager = MANAGER.lock().map_err(|_| "Receiver state unavailable")?;
    refresh(&mut manager)?;
    if manager.closing {
        return Err("Application is exiting".into());
    }
    if manager.session.is_some() {
        return Err("Receiver is already running".into());
    }
    // stdbuf execs UxPlay; fixed executable and enum-derived arguments only.
    let mut child = Command::new(STDBUF)
        .args(["-oL", "-eL", UXPLAY])
        .args(options.args())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot start UxPlay: {e}"))?;
    let logs = Arc::new(Mutex::new(VecDeque::new()));
    if let Some(out) = child.stdout.take() {
        capture(out, Arc::clone(&logs));
    }
    if let Some(err) = child.stderr.take() {
        capture(err, Arc::clone(&logs));
    }
    manager.last_exit = None;
    manager.session = Some(Session { child, logs });
    status(&mut manager)
}
fn stop(manager: &mut Manager) -> Result<MirrorStatus, String> {
    refresh(manager)?;
    if let Some(session) = manager.session.as_mut() {
        // Only terminate the Child owned by this GUI, never kill by process name.
        if let Err(error) = session.child.kill() {
            if session
                .child
                .try_wait()
                .map_err(|e| e.to_string())?
                .is_none()
            {
                return Err(format!("Cannot stop receiver: {error}"));
            }
        }
        session
            .child
            .wait()
            .map_err(|e| format!("Cannot reap receiver: {e}"))?;
        manager.session = None;
        manager.last_exit = None;
    }
    status(manager)
}
#[tauri::command]
pub async fn get_mirroring_status() -> Result<MirrorStatus, String> {
    let mut manager = MANAGER.lock().map_err(|_| "Receiver state unavailable")?;
    status(&mut manager)
}
#[tauri::command]
pub async fn start_mirroring(options: MirrorOptions) -> Result<MirrorStatus, String> {
    tauri::async_runtime::spawn_blocking(move || start(options))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn stop_mirroring() -> Result<MirrorStatus, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let _operation = OPERATION
            .lock()
            .map_err(|_| "Receiver operation unavailable")?;
        let mut manager = MANAGER.lock().map_err(|_| "Receiver state unavailable")?;
        stop(&mut manager)
    })
    .await
    .map_err(|e| e.to_string())?
}
pub fn shutdown() {
    if let Ok(mut manager) = MANAGER.lock() {
        manager.closing = true;
        if let Err(error) = stop(&mut manager) {
            eprintln!("[Mirroring] Cleanup failed: {error}");
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receiver_always_requires_auth_and_uses_fixed_ports() {
        let opts = MirrorOptions {
            decoder: Decoder::Vaapi,
            renderer: Renderer::Wayland,
            quality: Quality::Hd,
            frame_rate: FrameRate::Fps60,
            sync: false,
        };
        let args = opts.args();
        assert!(args.windows(2).any(|p| p == ["-pw", "-p"]));
        assert!(args.windows(2).any(|p| p == ["-p", "35000"]));
        assert!(args.windows(2).any(|p| p == ["-vsync", "no"]));
        assert!(args.contains(&"vah264dec"));
        assert!(args.contains(&"-a"));
    }
}
