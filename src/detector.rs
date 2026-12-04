use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum WindowKind {
    General = 0,
    Writing = 1,
    Reading = 2,
    Ignored = 3,
}

impl WindowKind {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => WindowKind::Writing,
            2 => WindowKind::Reading,
            3 => WindowKind::Ignored,
            _ => WindowKind::General,
        }
    }
}

/// Trait desacoplada para detecção de janela ativa em compositores Linux (Wayland/X11).
pub trait WindowWatcher: Send + Sync {
    fn active_window(&self) -> Option<(String, String)>;
}

#[derive(Debug, Clone)]
pub enum Backend {
    KdeKdotool(PathBuf),
    Hyprland(PathBuf),
    Sway(PathBuf),
    Cosmic(Option<PathBuf>),
    X11Xdotool(PathBuf),
    Manual,
}

impl WindowWatcher for Backend {
    fn active_window(&self) -> Option<(String, String)> {
        match self {
            Backend::KdeKdotool(bin) => {
                let id = run_cmd(bin, &["getactivewindow"]);
                if id.is_empty() {
                    return None;
                }
                let title = run_cmd(bin, &["getwindowname", &id]);
                let class = run_cmd(bin, &["getwindowclassname", &id]);
                Some((title, class))
            }
            Backend::Hyprland(bin) => {
                let json = run_cmd(bin, &["activewindow", "-j"]);
                if json.is_empty() {
                    return None;
                }
                let title = extract_json_field(&json, "title").unwrap_or_default();
                let class = extract_json_field(&json, "class").unwrap_or_default();
                Some((title, class))
            }
            Backend::Sway(bin) => {
                let out = run_cmd(bin, &["-t", "get_tree"]);
                if let Some(pos) = out.find("\"focused\": true") {
                    let start = pos.saturating_sub(400);
                    let slice = &out[start..pos];
                    let title = extract_json_field(slice, "name").unwrap_or_default();
                    let class = extract_json_field(slice, "app_id").unwrap_or_default();
                    return Some((title, class));
                }
                None
            }
            Backend::Cosmic(Some(bin)) => {
                let id = run_cmd(bin, &["getactivewindow"]);
                if id.is_empty() {
                    return None;
                }
                let title = run_cmd(bin, &["getwindowname", &id]);
                let class = run_cmd(bin, &["getwindowclassname", &id]);
                Some((title, class))
            }
            Backend::Cosmic(None) | Backend::Manual => None,
            Backend::X11Xdotool(bin) => {
                let id = run_cmd(bin, &["getactivewindow"]);
                if id.is_empty() {
                    return None;
                }
                let title = run_cmd(bin, &["getwindowname", &id]);
                let class = run_cmd(bin, &["getwindowclassname", &id]);
                Some((title, class))
            }
        }
    }
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        for sub in [".cargo/bin", ".local/bin"] {
            let candidate = PathBuf::from(&home).join(sub).join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn detect_backend() -> Backend {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_lowercase();
    let session = std::env::var("XDG_SESSION_TYPE")
        .unwrap_or_default()
        .to_lowercase();

    if desktop.contains("cosmic") {
        return Backend::Cosmic(find_in_path("xdotool"));
    }
    if (desktop.contains("kde") || desktop.contains("plasma"))
        && let Some(bin) = find_in_path("kdotool")
    {
        return Backend::KdeKdotool(bin);
    }
    if std::env::var("HYPRLAND_INSTANCE_SIGNATURE").is_ok()
        && let Some(bin) = find_in_path("hyprctl")
    {
        return Backend::Hyprland(bin);
    }
    if std::env::var("SWAYSOCK").is_ok()
        && let Some(bin) = find_in_path("swaymsg")
    {
        return Backend::Sway(bin);
    }
    if session == "x11"
        && let Some(bin) = find_in_path("xdotool")
    {
        return Backend::X11Xdotool(bin);
    }
    if let Some(bin) = find_in_path("kdotool") {
        return Backend::KdeKdotool(bin);
    }
    if let Some(bin) = find_in_path("xdotool") {
        return Backend::X11Xdotool(bin);
    }
    Backend::Manual
}

pub fn spawn_detector_thread(shared_kind: Arc<AtomicU8>, running: Arc<AtomicBool>) {
    let backend = detect_backend();
    thread::spawn(move || {
        while running.load(Ordering::Relaxed) {
            let kind = match backend.active_window() {
                Some((title, class)) => classify(&title, &class),
                None => WindowKind::General,
            };
            shared_kind.store(kind as u8, Ordering::Relaxed);
            for _ in 0..6 {
                if !running.load(Ordering::Relaxed) {
                    return;
                }
                thread::sleep(Duration::from_millis(200));
            }
        }
    });
}

fn classify(title: &str, class: &str) -> WindowKind {
    let t = title.to_lowercase();
    let c = class.to_lowercase();

    if t.is_empty() && c.is_empty() {
        return WindowKind::General;
    }

    let ignored = [
        "daijiro",
        "plasmashell",
        "krunner",
        "latte-dock",
        "waybar",
        "cosmic-panel",
        "gnome-shell",
    ];
    if ignored.iter().any(|k| t.contains(k) || c.contains(k)) {
        return WindowKind::Ignored;
    }

    let writing = [
        "apostrophe",
        "somas.apostrophe",
        "libreoffice",
        "soffice",
        "writer",
        "overleaf",
        "typora",
        "marktext",
        "ghostwriter",
        "google docs",
        "documentos google",
        "notion",
        ".md",
        ".tex",
    ];
    if writing.iter().any(|k| t.contains(k) || c.contains(k)) {
        return WindowKind::Writing;
    }

    let reading = [
        "blue pages",
        "blue-pages",
        "blue_pages",
        "bluepages",
        "evince",
        "papers",
        "okular",
        "zathura",
        "foliate",
        "calibre",
        "document viewer",
        "visualizador de documentos",
        "obsidian",
        "anki",
        "zotero",
        "moodle",
        "sigaa",
        "arxiv",
        "wikipedia",
        ".pdf",
        ".epub",
    ];
    if reading.iter().any(|k| t.contains(k) || c.contains(k)) {
        return WindowKind::Reading;
    }

    WindowKind::General
}

fn run_cmd(bin: &PathBuf, args: &[&str]) -> String {
    Command::new(bin)
        .args(args)
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn extract_json_field(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let idx = json.find(&needle)?;
    let rest = &json[idx + needle.len()..];
    let colon = rest.find(':')?;
    let after = rest[colon + 1..].trim_start();
    if !after.starts_with('"') {
        return None;
    }
    let mut out = String::new();
    let mut chars = after[1..].chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else if c == '"' {
            return Some(out);
        } else {
            out.push(c);
        }
    }
    None
}

/// Reforça "Sempre Acima" (AlwaysOnTop) no compositor/gerenciador de janelas:
/// KDE Plasma (kdotool), Hyprland (hyprctl) e Ubuntu/GNOME/X11 (wmctrl).
pub fn set_always_on_top(window_title: &str, enabled: bool) {
    let title = window_title.to_string();
    let backend = detect_backend();
    let wmctrl = find_in_path("wmctrl");
    thread::spawn(move || {
        for delay_ms in [180u64, 550] {
            thread::sleep(Duration::from_millis(delay_ms));
            match &backend {
                Backend::KdeKdotool(bin) => {
                    let flag = if enabled { "--add" } else { "--remove" };
                    let ids = run_cmd(bin, &["search", "--name", &title]);
                    let mut applied = false;
                    for id in ids.lines().map(str::trim).filter(|s| !s.is_empty()) {
                        let _ = Command::new(bin)
                            .args(["windowstate", flag, "ABOVE", id])
                            .status();
                        applied = true;
                    }
                    if applied {
                        return;
                    }
                }
                Backend::Hyprland(bin) => {
                    let selector = format!("title:^{title}$");
                    let _ = Command::new(bin)
                        .args(["dispatch", "pin", &selector])
                        .status();
                    return;
                }
                _ => {
                    if let Some(wm) = &wmctrl {
                        let action = if enabled { "add,above" } else { "remove,above" };
                        if let Ok(st) = Command::new(wm)
                            .args(["-r", &title, "-b", action])
                            .status()
                            && st.success()
                        {
                            return;
                        }
                    } else {
                        return;
                    }
                }
            }
        }
    });
}

/// Retorna true quando rodando no GNOME sob Wayland (onde o Mutter bloqueia AlwaysOnTop automático).
pub fn is_gnome_wayland() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_lowercase();
    let session = std::env::var("XDG_SESSION_TYPE")
        .unwrap_or_default()
        .to_lowercase();
    desktop.contains("gnome") && session == "wayland"
}
