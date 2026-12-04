use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct AppData {
    pub focus_mins: u64,
    pub break_mins: u64, // 0 = Sem pausa
    pub muted: bool,
    pub always_on_top: bool,
    pub today_date: String,
    pub daily_minutes: BTreeMap<String, u64>,
}

impl AppData {
    pub fn default_for(today: String) -> Self {
        Self {
            focus_mins: 25,
            break_mins: 5,
            muted: false,
            always_on_top: true,
            today_date: today,
            daily_minutes: BTreeMap::new(),
        }
    }

    pub fn today_minutes(&self) -> u64 {
        self.daily_minutes.get(&self.today_date).copied().unwrap_or(0)
    }

    pub fn add_today_minutes(&mut self, mins: u64) {
        if mins == 0 {
            return;
        }
        *self.daily_minutes.entry(self.today_date.clone()).or_insert(0) += mins;
    }

    pub fn ensure_today(&mut self) -> bool {
        let now_date = current_local_date();
        if now_date != self.today_date {
            self.today_date = now_date;
            true
        } else {
            false
        }
    }
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn current_local_date() -> String {
    Command::new("date")
        .arg("+%Y-%m-%d")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| String::from("1970-01-01"))
}

pub fn current_local_hour() -> u8 {
    Command::new("date")
        .arg("+%H")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<u8>().ok())
        .unwrap_or(12)
}

fn data_dir() -> Option<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        let p = PathBuf::from(xdg);
        if !p.as_os_str().is_empty() {
            return Some(p.join("daijiro-desk"));
        }
    }
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join(".local")
            .join("share")
            .join("daijiro-desk")
    })
}

pub fn load() -> AppData {
    let today = current_local_date();
    let mut data = AppData::default_for(today);

    let Some(dir) = data_dir() else {
        return data;
    };

    if let Ok(txt) = fs::read_to_string(dir.join("prefs.txt")) {
        for line in txt.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "focus_mins" => {
                    if let Ok(n) = v.parse::<u64>() {
                        data.focus_mins = n.clamp(1, 180);
                    }
                }
                "break_mins" => {
                    if let Ok(n) = v.parse::<u64>() {
                        data.break_mins = n.clamp(0, 60);
                    }
                }
                "muted" => data.muted = matches!(v, "1" | "true"),
                "always_on_top" => data.always_on_top = matches!(v, "1" | "true"),
                _ => {}
            }
        }
    }

    if let Ok(txt) = fs::read_to_string(dir.join("daily_totals.csv")) {
        for line in txt.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((date, mins_s)) = line.split_once('|')
                && let Ok(mins) = mins_s.trim().parse::<u64>()
            {
                data.daily_minutes.insert(date.trim().to_string(), mins);
            }
        }
    }

    data
}

pub fn save(data: &AppData) {
    let Some(dir) = data_dir() else {
        return;
    };
    let _ = fs::create_dir_all(&dir);

    let prefs = format!(
        "focus_mins={}\nbreak_mins={}\nmuted={}\nalways_on_top={}\n",
        data.focus_mins,
        data.break_mins,
        if data.muted { "1" } else { "0" },
        if data.always_on_top { "1" } else { "0" }
    );
    let _ = fs::write(dir.join("prefs.txt"), prefs);

    let mut csv = String::from("# YYYY-MM-DD|minutes\n");
    for (date, mins) in &data.daily_minutes {
        csv.push_str(&format!("{date}|{mins}\n"));
    }
    let _ = fs::write(dir.join("daily_totals.csv"), csv);
}

pub fn format_minutes(mins: u64) -> String {
    let h = mins / 60;
    let m = mins % 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else {
        format!("{m}m")
    }
}

pub fn format_mmss(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}
