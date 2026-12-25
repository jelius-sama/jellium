/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::env;
use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

#[derive(Debug)]
pub enum HyprlandError {
    NotRunning,
    Io(io::Error),
    ParseError(String),
}

impl fmt::Display for HyprlandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HyprlandError::NotRunning => {
                return write!(f, "Hyprland environment variables not set");
            }
            HyprlandError::Io(err) => {
                return write!(f, "Hyprland IPC I/O error: {}", err);
            }
            HyprlandError::ParseError(raw) => {
                return write!(f, "Failed to parse Hyprland response: {}", raw);
            }
        }
    }
}

fn socket_path(name: &str) -> Result<PathBuf, HyprlandError> {
    let runtime_dir = match env::var("XDG_RUNTIME_DIR") {
        Ok(val) => val,
        Err(_) => return Err(HyprlandError::NotRunning),
    };

    let sig = match env::var("HYPRLAND_INSTANCE_SIGNATURE") {
        Ok(val) => val,
        Err(_) => return Err(HyprlandError::NotRunning),
    };

    return Ok(PathBuf::from(runtime_dir).join("hypr").join(sig).join(name));
}

pub fn active_opacity() -> Result<f32, HyprlandError> {
    let sock_path = match socket_path(".socket.sock") {
        Ok(path) => path,
        Err(err) => return Err(err),
    };

    let mut stream = match UnixStream::connect(sock_path) {
        Ok(s) => s,
        Err(err) => return Err(HyprlandError::Io(err)),
    };

    if let Err(err) = stream.write_all(b"getoption decoration:active_opacity") {
        return Err(HyprlandError::Io(err));
    }

    let mut response = String::new();
    if let Err(err) = stream.read_to_string(&mut response) {
        return Err(HyprlandError::Io(err));
    }

    for line in response.lines() {
        if let Some(raw_val) = line.strip_prefix("float:") {
            match raw_val.trim().parse::<f32>() {
                Ok(val) => return Ok(val),
                Err(_) => return Err(HyprlandError::ParseError(raw_val.to_string())),
            }
        }
    }

    return Err(HyprlandError::ParseError(response));
}

pub fn compensated_app_alpha(target_opacity: f32) -> f32 {
    let hypr_opacity = match active_opacity() {
        Ok(val) => val,
        Err(HyprlandError::NotRunning) => 1.0,
        Err(err) => {
            eprintln!("[hyprland] {}", err);
            1.0
        }
    };

    if hypr_opacity <= 0.0 {
        return 1.0;
    }

    return (target_opacity / hypr_opacity).clamp(0.0, 1.0);
}

pub fn spawn_reload_watcher(target_opacity: f32) -> mpsc::Receiver<f32> {
    let (tx, rx) = mpsc::channel();

    thread::spawn(move || {
        let sock_path = match socket_path(".socket2.sock") {
            Ok(path) => path,
            Err(HyprlandError::NotRunning) => return,
            Err(err) => {
                eprintln!("[hyprland] watcher disabled: {}", err);
                return;
            }
        };

        let stream = match UnixStream::connect(sock_path) {
            Ok(s) => s,
            Err(err) => {
                eprintln!("[hyprland] failed to connect to socket2: {}", err);
                return;
            }
        };

        let reader = BufReader::new(stream);
        for line_result in reader.lines() {
            let line = match line_result {
                Ok(l) => l,
                Err(err) => {
                    eprintln!("[hyprland] socket2 read error: {}", err);
                    break;
                }
            };

            if line.starts_with("configreloaded>>") {
                let updated_alpha = compensated_app_alpha(target_opacity);
                if tx.send(updated_alpha).is_err() {
                    break;
                }
            }
        }
    });

    return rx;
}
