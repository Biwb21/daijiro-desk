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
    Distraction = 4,
    Ignored = 5,
}

impl WindowKind {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => WindowKind::Writing,
            2 => WindowKind::Reading,
            3 => WindowKind::Study,
            4 => WindowKind::Distraction,
            5 => WindowKind::Ignored,
            _ => WindowKind::Neutral,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FocusCategory {
    Writing,
    Reading,
    Study,
}

impl FocusCategory {
    pub fn name(self) -> &'static str {
        match self {
            FocusCategory::Writing => "Escrita",
            FocusCategory::Reading => "Leitura",
            FocusCategory::Study => "Estudo",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            FocusCategory::Writing => "escrita",
            FocusCategory::Reading => "leitura",
            FocusCategory::Study => "estudo",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "escrita" | "writing" => Some(FocusCategory::Writing),
            "leitura" | "reading" => Some(FocusCategory::Reading),
            "estudo" | "study" => Some(FocusCategory::Study),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            FocusCategory::Writing => FocusCategory::Reading,
            FocusCategory::Reading => FocusCategory::Study,
            FocusCategory::Study => FocusCategory::Writing,
        }
    }

    pub fn active_label(self) -> &'static str {
        match self {
            FocusCategory::Writing => "Escrevendo junto!",
            FocusCategory::Reading => "Lendo junto!",
            FocusCategory::Study => "Estudando junto!",
        }
    }

    pub fn nudge_back_quote(self) -> &'static str {
        match self {
            FocusCategory::Writing => "Miau! Bora voltar pra escrita? Tô aqui contigo!",
            FocusCategory::Reading => "Ei! Bora voltar pra leitura? Só mais algumas páginas!",
            FocusCategory::Study => "Os estudos não vão se fazer sozinhos! Bora voltar!",
        }
    }
}

#[derive(Debug, Clone)]
enum Backend {
    Hyprland(PathBuf),
    Sway(PathBuf),
    KdeKdotool(PathBuf),
    X11Xdotool(PathBuf),
    ManualOnly,
}

impl Backend {
    fn label(&self) -> &'static str {
        match self {
            Backend::Hyprland(_) => "Hyprland (hyprctl)",
            Backend::Sway(_) => "Sway (swaymsg)",
            Backend::KdeKdotool(_) => "KDE Plasma (kdotool)",
            Backend::X11Xdotool(_) => "X11 (xdotool)",
            Backend::ManualOnly => "Manual / Pomodoro",
        }
    }
}

fn find_bin(name: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let h = PathBuf::from(home);
        candidates.push(h.join(".cargo/bin").join(name));
        candidates.push(h.join(".local/bin").join(name));
    }
    candidates.push(PathBuf::from("/usr/local/bin").join(name));
    candidates.push(PathBuf::from("/usr/bin").join(name));
    candidates.push(PathBuf::from("/bin").join(name));

    for path in candidates {
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

fn detect_backend() -> Backend {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_lowercase();
    let session = std::env::var("XDG_SESSION_TYPE")
        .unwrap_or_default()
        .to_lowercase();

    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        if let Some(bin) = find_bin("hyprctl") {
            return Backend::Hyprland(bin);
        }
    }

    if std::env::var_os("SWAYSOCK").is_some() {
        if let Some(bin) = find_bin("swaymsg") {
            return Backend::Sway(bin);
        }
    }

    if desktop.contains("kde") {
        if let Some(bin) = find_bin("kdotool") {
            return Backend::KdeKdotool(bin);
        }
    }

    if session == "x11" || (session.is_empty() && std::env::var_os("DISPLAY").is_some()) {
        if let Some(bin) = find_bin("xdotool") {
            return Backend::X11Xdotool(bin);
        }
    }

    // Fallback: tenta kdotool se estiver instalado mesmo sem XDG_CURRENT_DESKTOP
    if let Some(bin) = find_bin("kdotool") {
        return Backend::KdeKdotool(bin);
    }
    if let Some(bin) = find_bin("xdotool") {
        return Backend::X11Xdotool(bin);
    }

    Backend::ManualOnly
}

/// Retorna o `AtomicU8` atualizado em background e o nome do detector ativo para exibir na Central.
pub fn spawn_window_watcher() -> (Arc<AtomicU8>, &'static str) {
    let latest = Arc::new(AtomicU8::new(WindowKind::Neutral as u8));
    let shared = Arc::clone(&latest);
    let backend = detect_backend();
    let label = backend.label();

    if !matches!(backend, Backend::ManualOnly) {
        thread::spawn(move || {
            let debug = std::env::var_os("COMPANION_DEBUG").is_some();
            if debug {
                eprintln!("[daijiro] detector ativo: {}", backend.label());
            }
            let mut last_logged = String::new();
            loop {
                let (class, title) = query_active_window(&backend);
                let kind = classify_window(&class, &title, debug, &mut last_logged);
                shared.store(kind as u8, Ordering::Relaxed);
                thread::sleep(Duration::from_millis(250));
            }
        });
    }

    (latest, label)
}

fn query_active_window(backend: &Backend) -> (String, String) {
    match backend {
        Backend::KdeKdotool(bin) => {
            let class = run_cmd(bin, &["getactivewindow", "getwindowclassname"]);
            let title = run_cmd(bin, &["getactivewindow", "getwindowname"]);
            (class.to_lowercase(), title.to_lowercase())
        }
        Backend::X11Xdotool(bin) => {
            let class = run_cmd(bin, &["getactivewindow", "getwindowclassname"]);
            let title = run_cmd(bin, &["getactivewindow", "getwindowname"]);
            (class.to_lowercase(), title.to_lowercase())
        }
        Backend::Hyprland(bin) => {
            let json = run_cmd(bin, &["activewindow", "-j"]);
            let class = extract_json_field(&json, "class").unwrap_or_default();
            let title = extract_json_field(&json, "title").unwrap_or_default();
            (class.to_lowercase(), title.to_lowercase())
        }
        Backend::Sway(bin) => {
            let json = run_cmd(bin, &["-t", "get_tree"]);
            if let Some(pos) = json.find("\"focused\": true") {
                let start = pos.saturating_sub(400);
                let end = (pos + 400).min(json.len());
                let slice = &json[start..end];
                let class = extract_json_field(slice, "app_id")
                    .or_else(|| extract_json_field(slice, "class"))
                    .unwrap_or_default();
                let title = extract_json_field(slice, "name").unwrap_or_default();
                return (class.to_lowercase(), title.to_lowercase());
            }
            (String::new(), String::new())
        }
        Backend::ManualOnly => (String::new(), String::new()),
    }
}

fn classify_window(class: &str, title: &str, debug: bool, last_logged: &mut String) -> WindowKind {
    if debug {
        let line = format!("[daijiro] class={class:?} | title={title:?}");
        if line != *last_logged {
            eprintln!("{line}");
            *last_logged = line;
        }
    }

    if class.is_empty()
        || class.contains("daijiro-desk")
        || title.contains("daijiro desk") || title.contains("daijiro pop-up")
        || title.contains("daijiro desk")
        || class.contains("spectacle")
        || class.contains("krunner")
        || class.contains("plasmashell")
    {
        return WindowKind::Ignored;
    }

    // 1) Escrita
    if class.contains("apostrophe")
        || title.contains("apostrophe")
        || title.contains("overleaf")
        || class.contains("libreoffice-writer")
    {
        return WindowKind::Writing;
    }

    // 2) Leitura
    if class.contains("blue-pages")
        || class.contains("blue_pages")
        || class.contains("karikari")
        || title.contains("blue pages")
        || class.contains("evince")
        || class.contains("papers")
        || class.contains("okular")
        || title.contains("document viewer")
        || title.contains("visualizador de documentos")
    {
        return WindowKind::Reading;
    }

    // 3) Estudo
    let study_apps = [
        "obsidian",
        "anki",
        "zotero",
        "logseq",
        "libreoffice",
        "moodle",
        "sigaa",
        "classroom",
        "khan academy",
        "coursera",
        "arxiv",
        "wikipedia",
        "wikipédia",
        "scholar.google",
    ];
    if study_apps
        .iter()
        .any(|s| class.contains(s) || title.contains(s))
    {
        return WindowKind::Study;
    }

    // 4) Distrações comuns
    let distractions = [
        "youtube",
        "instagram",
        "tiktok",
        "twitch",
        "reddit",
        "x.com",
        "twitter",
        "netflix",
        "prime video",
        "steam",
        "discord",
        "whatsapp",
    ];
    if distractions
        .iter()
        .any(|d| title.contains(d) || class.contains(d))
    {
        return WindowKind::Distraction;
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

/// No Wayland (xdg-shell), janelas normais não podem forçar AlwaysOnTop sozinhas.
/// Esta função aplica "Manter Acima" (ABOVE) e "Ignorar Barra de Tarefas" (SKIP_TASKBAR)
/// automaticamente no KDE Plasma (via kdotool) e no Hyprland (via hyprctl).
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
