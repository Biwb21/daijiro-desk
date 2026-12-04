use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::thread;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum WindowKind {
    Neutral = 0,
    Writing = 1,
    Reading = 2,
    Study = 3,
    Ignored = 4,
}

impl WindowKind {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => WindowKind::Writing,
            2 => WindowKind::Reading,
            3 => WindowKind::Study,
            4 => WindowKind::Ignored,
            _ => WindowKind::Neutral,
        }
    }

    pub fn focus_category(self) -> Option<FocusCategory> {
        match self {
            WindowKind::Writing => Some(FocusCategory::Writing),
            WindowKind::Reading => Some(FocusCategory::Reading),
            WindowKind::Study => Some(FocusCategory::Study),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FocusCategory {
    Writing,
    Reading,
    Study,
    Other,
}

impl FocusCategory {
    pub fn name(self) -> &'static str {
        match self {
            FocusCategory::Writing => "Escrita",
            FocusCategory::Reading => "Leitura",
            FocusCategory::Study => "Estudo / Física",
            FocusCategory::Other => "Outros",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            FocusCategory::Writing => "writing",
            FocusCategory::Reading => "reading",
            FocusCategory::Study => "study",
            FocusCategory::Other => "other",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "writing" | "escrita" => Some(FocusCategory::Writing),
            "reading" | "leitura" => Some(FocusCategory::Reading),
            "study" | "estudo" | "physics" => Some(FocusCategory::Study),
            "other" | "outros" => Some(FocusCategory::Other),
            _ => None,
        }
    }
}

/// Trait desacoplada para backends de detecção de janela ativa em Linux (Wayland/X11).
pub trait WindowWatcher: Send + Sync {
    fn backend_label(&self) -> &'static str;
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
    fn backend_label(&self) -> &'static str {
        match self {
            Backend::KdeKdotool(_) => "KDE Plasma (kdotool)",
            Backend::Hyprland(_) => "Hyprland (hyprctl)",
            Backend::Sway(_) => "Sway (swaymsg)",
            Backend::Cosmic(Some(_)) => "COSMIC (IPC/X11)",
            Backend::Cosmic(None) => "COSMIC (Modo Manual)",
            Backend::X11Xdotool(_) => "X11 (xdotool)",
            Backend::Manual => "Manual / Pomodoro",
        }
    }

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
            Backend::Cosmic(None) => None,
            Backend::X11Xdotool(bin) => {
                let id = run_cmd(bin, &["getactivewindow"]);
                if id.is_empty() {
                    return None;
                }
                let title = run_cmd(bin, &["getwindowname", &id]);
                let class = run_cmd(bin, &["getwindowclassname", &id]);
                Some((title, class))
            }
            Backend::Manual => None,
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
        let cargo_bin = PathBuf::from(&home).join(".cargo/bin").join(name);
        if cargo_bin.is_file() {
            return Some(cargo_bin);
        }
        let local_bin = PathBuf::from(&home).join(".local/bin").join(name);
        if local_bin.is_file() {
            return Some(local_bin);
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

pub fn backend_name() -> &'static str {
    detect_backend().backend_label()
}

pub fn spawn_detector_thread(shared_kind: Arc<AtomicU8>) {
    let backend = detect_backend();
    thread::spawn(move || loop {
        let kind = match backend.active_window() {
            Some((title, class)) => classify(&title, &class),
            None => WindowKind::Neutral,
        };
        shared_kind.store(kind as u8, Ordering::Relaxed);
        thread::sleep(Duration::from_millis(1200));
    });
}

fn classify(title: &str, class: &str) -> WindowKind {
    let t = title.to_lowercase();
    let c = class.to_lowercase();

    if t.is_empty() && c.is_empty() {
        return WindowKind::Neutral;
    }

    // Ignorar o próprio Daijiro Desk e elementos do painel do sistema
    let ignored = [
        "daijiro",
        "plasmashell",
        "krunner",
        "latte-dock",
        "waybar",
        "cosmic-panel",
    ];
    if ignored.iter().any(|k| t.contains(k) || c.contains(k)) {
        return WindowKind::Ignored;
    }

    // 1) Escrita (Apostrophe, Markdown, LibreOffice, Overleaf, etc.)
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

    // 2) Leitura (Blue Pages, Evince, Papers, Okular, Zathura, PDF/EPUB)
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
        ".pdf",
        ".epub",
    ];
    if reading.iter().any(|k| t.contains(k) || c.contains(k)) {
        return WindowKind::Reading;
    }

    // 3) Estudo / Física (Obsidian, Anki, Zotero, Moodle, SIGAA, arXiv, código/pesquisa)
    let study = [
        "obsidian",
        "anki",
        "zotero",
        "moodle",
        "sigaa",
        "classroom",
        "arxiv",
        "wikipedia",
        "wolfram",
        "desmos",
        "geogebra",
        "jupyter",
        "physic",
        "física",
        "fisica",
        "cálculo",
        "calculo",
        "mecânica",
        "mecanica",
        "termodin",
        "eletromag",
        "quântica",
        "quantica",
        "code",
        "zed",
        "neovim",
        "helix",
    ];
    if study.iter().any(|k| t.contains(k) || c.contains(k)) {
        return WindowKind::Study;
    }

    WindowKind::Neutral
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

/// Aplica "Manter Acima" (ABOVE) e "Ignorar Barra de Tarefas" (SKIP_TASKBAR)
/// no KDE Plasma (via kdotool) e pin no Hyprland (via hyprctl).
pub fn pin_popup_on_top(window_title: &str) {
    let title = window_title.to_string();
    let backend = detect_backend();
    thread::spawn(move || {
        for delay_ms in [250u64, 700] {
            thread::sleep(Duration::from_millis(delay_ms));
            match &backend {
                Backend::KdeKdotool(bin) => {
                    let ids = run_cmd(bin, &["search", "--name", &title]);
                    let mut pinned = false;
                    for id in ids.lines().map(str::trim).filter(|s| !s.is_empty()) {
                        let _ = Command::new(bin)
                            .args(["windowstate", "--add", "ABOVE", id])
                            .status();
                        let _ = Command::new(bin)
                            .args(["windowstate", "--add", "SKIP_TASKBAR", id])
                            .status();
                        pinned = true;
                    }
                    if pinned {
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
                _ => return,
            }
        }
    });
}
