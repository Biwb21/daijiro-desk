use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;

#[derive(Debug, Clone)]
pub struct HabitReminder {
    pub hour: u8,
    pub minute: u8,
    pub title: String,
    pub last_triggered_date: String,
}

impl HabitReminder {
    pub fn time_str(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }
}

#[derive(Debug, Clone)]
pub struct ActiveAlert {
    pub title: String,
    pub time_label: String,
    pub elapsed_secs: u64,
    pub snooze_until_secs: Option<u64>,
}

impl ActiveAlert {
    /// 0 = aviso educado (0..45s), 1 = impaciente (45..105s), 2 = bravinho! (105s+)
    pub fn anger_level(&self) -> u8 {
        if self.elapsed_secs >= 105 {
            2
        } else if self.elapsed_secs >= 45 {
            1
        } else {
            0
        }
    }

    pub fn message(&self) -> String {
        match self.anger_level() {
            0 => format!("Lembrete ({}): {}! Miau~", self.time_label, self.title),
            1 => format!("Ei! Ainda não fez: {}! Olha pra mim!", self.title),
            _ => format!("MIAU!! Tá me ignorando?! Faz logo: {}!!", self.title),
        }
    }
}

pub fn parse_hhmm(raw: &str) -> Option<(u8, u8)> {
    let cleaned = raw.trim().replace('h', ":").replace('H', ":");
    let (h_s, m_s) = cleaned.split_once(':')?;
    let h: u8 = h_s.trim().parse().ok()?;
    let m: u8 = m_s.trim().parse().ok()?;
    if h <= 23 && m <= 59 {
        Some((h, m))
    } else {
        None
    }
}

pub fn current_local_hm() -> Option<(u8, u8, String)> {
    let out = Command::new("date").arg("+%Y-%m-%d %H %M").output().ok()?;
    let s = String::from_utf8(out.stdout).ok()?;
    let mut parts = s.split_whitespace();
    let date = parts.next()?.to_string();
    let h: u8 = parts.next()?.parse().ok()?;
    let m: u8 = parts.next()?.parse().ok()?;
    Some((h, m, date))
}

pub fn send_desktop_notification(title: &str, body: &str) {
    let title = title.to_string();
    let body = body.to_string();
    thread::spawn(move || {
        let _ = Command::new("notify-send")
            .args(["-a", "Léo Companion", &title, &body])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

fn reminders_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join(".local")
            .join("share")
            .join("leo-companion")
            .join("reminders.txt")
    })
}

pub fn load_reminders() -> Vec<HabitReminder> {
    let Some(path) = reminders_path() else {
        return default_reminders();
    };
    let Ok(txt) = fs::read_to_string(&path) else {
        let defs = default_reminders();
        save_reminders(&defs);
        return defs;
    };

    let mut list = Vec::new();
    for line in txt.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(3, '|');
        let Some(time_s) = parts.next() else { continue };
        let Some(title) = parts.next() else { continue };
        let last_date = parts.next().unwrap_or("").trim().to_string();
        if let Some((hour, minute)) = parse_hhmm(time_s) {
            let title = title.trim().to_string();
            if !title.is_empty() {
                list.push(HabitReminder {
                    hour,
                    minute,
                    title,
                    last_triggered_date: last_date,
                });
            }
        }
    }
    list.sort_by_key(|r| (r.hour, r.minute));
    list
}

pub fn save_reminders(list: &[HabitReminder]) {
    let Some(path) = reminders_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut out = String::from("# Formato: HH:MM|Hábito|YYYY-MM-DD\n");
    for r in list {
        out.push_str(&format!(
            "{:02}:{:02}|{}|{}\n",
            r.hour, r.minute, r.title, r.last_triggered_date
        ));
    }
    let _ = fs::write(path, out);
}

fn default_reminders() -> Vec<HabitReminder> {
    vec![
        HabitReminder {
            hour: 10,
            minute: 0,
            title: String::from("Beber água e alongar"),
            last_triggered_date: String::new(),
        },
        HabitReminder {
            hour: 15,
            minute: 0,
            title: String::from("Revisar Física"),
            last_triggered_date: String::new(),
        },
        HabitReminder {
            hour: 19,
            minute: 0,
            title: String::from("Escrever no Apostrophe"),
            last_triggered_date: String::new(),
        },
    ]
}
