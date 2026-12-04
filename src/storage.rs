use crate::detector::FocusCategory;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default)]
pub struct PeriodMetrics {
    pub writing_secs: u64,
    pub reading_secs: u64,
    pub study_secs: u64,
    pub other_secs: u64,
}

impl PeriodMetrics {
    pub fn total(&self) -> u64 {
        self.writing_secs + self.reading_secs + self.study_secs + self.other_secs
    }

    pub fn add(&mut self, cat: FocusCategory, secs: u64) {
        match cat {
            FocusCategory::Writing => self.writing_secs += secs,
            FocusCategory::Reading => self.reading_secs += secs,
            FocusCategory::Study => self.study_secs += secs,
            FocusCategory::Other => self.other_secs += secs,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SavedData {
    // Gamificação Gentil (sem punição)
    pub disposition: u8, // 0..=100 (aconchego/energia; <= 20 entra em modo bolinha de pelo)
    pub coins: u32,
    pub sound_muted: bool,

    // Petiscos consumíveis
    pub inv_snack: u32,
    pub inv_fish: u32,
    pub inv_salmon: u32,
    pub inv_coffee: u32,

    // Objetos Permanentes do Cenário 64x36 (possuídos e visíveis)
    pub has_books: bool,
    pub has_plant: bool,
    pub has_cushion: bool,
    pub has_lamp: bool,
    pub show_books: bool,
    pub show_plant: bool,
    pub show_cushion: bool,
    pub show_lamp: bool,

    // Ritual de Despertar (Modo Manhã) + Regra das 3 Âncoras (reset limpo à meia-noite)
    pub morning_habits: [String; 3],
    pub morning_done_mask: u8, // bits 0, 1, 2
    pub morning_card_dismissed: bool,
    pub anchors: [String; 3],
    pub anchors_done: [bool; 3],

    // Encerramento Noturno (padrão 20h + botão manual)
    pub night_hour: u8,
    pub night_ended_today: bool,

    // Metas diárias já resgatadas hoje (bitmask: 1=1h, 2=2h, 4=4h)
    pub claimed_goals_mask: u8,
    pub last_unix_secs: u64,

    // Config Pomodoro
    pub pomo_focus_mins: u64,
    pub pomo_break_mins: u64,
    pub today_date: String,
    pub today_pomos: u32,
    pub total_pomos: u32,

    // Histórico diário: chave (date YYYY-MM-DD, category) -> segundos
    pub history: HashMap<(String, FocusCategory), u64>,
}

impl SavedData {
    pub fn default_for_today(today: String) -> Self {
        Self {
            disposition: 75,
            coins: 30,
            sound_muted: false,
            inv_snack: 1,
            inv_fish: 1,
            inv_salmon: 0,
            inv_coffee: 0,
            has_books: false,
            has_plant: false,
            has_cushion: false,
            has_lamp: false,
            show_books: true,
            show_plant: true,
            show_cushion: true,
            show_lamp: true,
            morning_habits: [
                String::from("Beber agua"),
                String::from("Meditar"),
                String::from("Alongar"),
            ],
            morning_done_mask: 0,
            morning_card_dismissed: false,
            anchors: [String::new(), String::new(), String::new()],
            anchors_done: [false, false, false],
            night_hour: 20,
            night_ended_today: false,
            claimed_goals_mask: 0,
            last_unix_secs: now_unix_secs(),
            pomo_focus_mins: 25,
            pomo_break_mins: 5,
            today_date: today,
            today_pomos: 0,
            total_pomos: 0,
            history: HashMap::new(),
        }
    }

    pub fn is_curled_nap(&self) -> bool {
        self.disposition <= 20
    }

    pub fn boost_disposition(&mut self, amount: u8) {
        self.disposition = self.disposition.saturating_add(amount).min(100);
    }

    pub fn ease_disposition(&mut self, amount: u8) {
        // Nunca pune: desce suavemente até 10 (modo bolinha de pelo)
        self.disposition = self.disposition.saturating_sub(amount).max(10);
    }

    pub fn total_food_items(&self) -> u32 {
        self.inv_snack + self.inv_fish + self.inv_salmon + self.inv_coffee
    }

    pub fn owned_decor_count(&self) -> usize {
        [self.has_books, self.has_plant, self.has_cushion, self.has_lamp]
            .into_iter()
            .filter(|&x| x)
            .count()
    }

    pub fn habit_done(&self, idx: usize) -> bool {
        (self.morning_done_mask & (1 << idx)) != 0
    }

    pub fn toggle_habit(&mut self, idx: usize) -> bool {
        let bit = 1 << idx;
        if (self.morning_done_mask & bit) != 0 {
            self.morning_done_mask &= !bit;
            false
        } else {
            self.morning_done_mask |= bit;
            true
        }
    }

    pub fn reset_for_new_day(&mut self, new_date: String) {
        self.today_date = new_date;
        self.today_pomos = 0;
        self.claimed_goals_mask = 0;
        self.morning_done_mask = 0;
        self.morning_card_dismissed = false;
        self.anchors = [String::new(), String::new(), String::new()];
        self.anchors_done = [false, false, false];
        self.night_ended_today = false;
    }

    pub fn add_focus_second(&mut self, cat: FocusCategory) {
        let key = (self.today_date.clone(), cat);
        *self.history.entry(key).or_insert(0) += 1;
    }

    /// Calcula métricas de Hoje, Semana (últimos 7 dias), Mês atual e Ano atual
    pub fn compute_metrics(&self) -> (PeriodMetrics, PeriodMetrics, PeriodMetrics, PeriodMetrics) {
        let mut day = PeriodMetrics::default();
        let mut week = PeriodMetrics::default();
        let mut month = PeriodMetrics::default();
        let mut year = PeriodMetrics::default();

        let today_ord = parse_ymd_ordinal(&self.today_date).unwrap_or(0);
        let cur_month = self.today_date.get(0..7).unwrap_or("");
        let cur_year = self.today_date.get(0..4).unwrap_or("");

        for ((date, cat), &secs) in &self.history {
            if date == &self.today_date {
                day.add(*cat, secs);
            }
            if let Some(ord) = parse_ymd_ordinal(date) {
                if ord <= today_ord && today_ord.saturating_sub(ord) < 7 {
                    week.add(*cat, secs);
                }
            }
            if date.starts_with(cur_month) {
                month.add(*cat, secs);
            }
            if date.starts_with(cur_year) {
                year.add(*cat, secs);
            }
        }

        (day, week, month, year)
    }

    pub fn today_total_secs(&self) -> u64 {
        let (day, _, _, _) = self.compute_metrics();
        day.total()
    }
}

fn parse_ymd_ordinal(s: &str) -> Option<i64> {
    let mut parts = s.split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: i64 = parts.next()?.parse().ok()?;
    let d: i64 = parts.next()?.parse().ok()?;
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe)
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
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join(".local")
            .join("share")
            .join("daijiro-desk")
    })
}

pub fn migrate_legacy_data_if_needed() {
    let Some(home) = std::env::var_os("HOME") else { return };
    let old_dir = PathBuf::from(&home).join(".local/share/leo-companion");
    let new_dir = PathBuf::from(&home).join(".local/share/daijiro-desk");
    if old_dir.is_dir() && !new_dir.exists() {
        let _ = fs::create_dir_all(&new_dir);
        for file in ["save.txt", "history.csv", "ai_config.txt"] {
            let src = old_dir.join(file);
            let dst = new_dir.join(file);
            if src.is_file() && !dst.exists() {
                let _ = fs::copy(src, dst);
            }
        }
    }
}

fn parse_bool(v: &str) -> bool {
    matches!(v.trim(), "1" | "true" | "yes")
}

fn sanitize_single_line(s: &str) -> String {
    s.replace(['\n', '\r'], " ").trim().to_string()
}

pub fn load() -> SavedData {
    migrate_legacy_data_if_needed();
    let today = current_local_date();
    let mut data = SavedData::default_for_today(today.clone());

    let Some(dir) = data_dir() else {
        return data;
    };

    if let Ok(txt) = fs::read_to_string(dir.join("save.txt")) {
        let mut stored_date = String::new();
        for line in txt.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "disposition" => { if let Ok(n) = v.parse::<u8>() { data.disposition = n.min(100); } }
                "coins" => { if let Ok(n) = v.parse() { data.coins = n; } }
                "sound_muted" => data.sound_muted = parse_bool(v),
                "inv_snack" => { if let Ok(n) = v.parse() { data.inv_snack = n; } }
                "inv_fish" | "fish" => { if let Ok(n) = v.parse() { data.inv_fish = n; } }
                "inv_salmon" => { if let Ok(n) = v.parse() { data.inv_salmon = n; } }
                "inv_coffee" => { if let Ok(n) = v.parse() { data.inv_coffee = n; } }
                "has_books" => data.has_books = parse_bool(v),
                "has_plant" => data.has_plant = parse_bool(v),
                "has_cushion" => data.has_cushion = parse_bool(v),
                "has_lamp" => data.has_lamp = parse_bool(v),
                "show_books" => data.show_books = parse_bool(v),
                "show_plant" => data.show_plant = parse_bool(v),
                "show_cushion" => data.show_cushion = parse_bool(v),
                "show_lamp" => data.show_lamp = parse_bool(v),
                "habit_0" => if !v.is_empty() { data.morning_habits[0] = v.to_string(); },
                "habit_1" => if !v.is_empty() { data.morning_habits[1] = v.to_string(); },
                "habit_2" => if !v.is_empty() { data.morning_habits[2] = v.to_string(); },
                "morning_done_mask" => { if let Ok(n) = v.parse() { data.morning_done_mask = n; } }
                "morning_card_dismissed" => data.morning_card_dismissed = parse_bool(v),
                "anchor_0" => data.anchors[0] = v.to_string(),
                "anchor_1" => data.anchors[1] = v.to_string(),
                "anchor_2" => data.anchors[2] = v.to_string(),
                "anchor_done_0" => data.anchors_done[0] = parse_bool(v),
                "anchor_done_1" => data.anchors_done[1] = parse_bool(v),
                "anchor_done_2" => data.anchors_done[2] = parse_bool(v),
                "night_hour" => { if let Ok(n) = v.parse::<u8>() { data.night_hour = n.clamp(17, 23); } }
                "night_ended_today" => data.night_ended_today = parse_bool(v),
                "last_unix_secs" => { if let Ok(n) = v.parse() { data.last_unix_secs = n; } }
                "claimed_goals_mask" => { if let Ok(n) = v.parse() { data.claimed_goals_mask = n; } }
                "pomo_focus_mins" => { if let Ok(n) = v.parse::<u64>() { data.pomo_focus_mins = n.clamp(5, 90); } }
                "pomo_break_mins" => { if let Ok(n) = v.parse::<u64>() { data.pomo_break_mins = n.clamp(1, 30); } }
                "today_date" => stored_date = v.to_string(),
                "today_pomos" => { if let Ok(n) = v.parse() { data.today_pomos = n; } }
                "total_pomos" => { if let Ok(n) = v.parse() { data.total_pomos = n; } }
                _ => {}
            }
        }

        // Esvaziamento suave de disposição quando ausente (sem punição; 1 pt a cada 30 min)
        let now = now_unix_secs();
        if data.last_unix_secs > 0 && now > data.last_unix_secs {
            let offline_mins = (now - data.last_unix_secs) / 60;
            let drop = (offline_mins / 30).min(80) as u8;
            if drop > 0 {
                data.ease_disposition(drop);
            }
        }
        data.last_unix_secs = now;

        // Reset limpo à meia-noite (âncoras, hábitos matinais, encerramento noturno)
        if stored_date != today {
            data.reset_for_new_day(today);
            // Ao começar um novo dia, Daijiro acorda descansado
            data.disposition = data.disposition.max(60);
        }
    }

    // Carrega history.csv (aceita formato v3 YYYY-MM-DD|cat|proj|secs e v4 YYYY-MM-DD|cat|secs)
    if let Ok(txt) = fs::read_to_string(dir.join("history.csv")) {
        for line in txt.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.split('|').collect();
            if parts.len() == 3 {
                if let (Some(cat), Ok(secs)) = (FocusCategory::from_key(parts[1]), parts[2].trim().parse::<u64>()) {
                    let key = (parts[0].trim().to_string(), cat);
                    *data.history.entry(key).or_insert(0) += secs;
                }
            } else if parts.len() >= 4 {
                if let (Some(cat), Ok(secs)) = (FocusCategory::from_key(parts[1]), parts[3].trim().parse::<u64>()) {
                    let key = (parts[0].trim().to_string(), cat);
                    *data.history.entry(key).or_insert(0) += secs;
                }
            }
        }
    }

    data
}

pub fn save(data: &SavedData) {
    let Some(dir) = data_dir() else {
        return;
    };
    let _ = fs::create_dir_all(&dir);

    let b = |v: bool| if v { "1" } else { "0" };
    let save_txt = format!(
        "disposition={}\n\
         coins={}\n\
         sound_muted={}\n\
         inv_snack={}\n\
         inv_fish={}\n\
         inv_salmon={}\n\
         inv_coffee={}\n\
         has_books={}\n\
         has_plant={}\n\
         has_cushion={}\n\
         has_lamp={}\n\
         show_books={}\n\
         show_plant={}\n\
         show_cushion={}\n\
         show_lamp={}\n\
         habit_0={}\n\
         habit_1={}\n\
         habit_2={}\n\
         morning_done_mask={}\n\
         morning_card_dismissed={}\n\
         anchor_0={}\n\
         anchor_1={}\n\
         anchor_2={}\n\
         anchor_done_0={}\n\
         anchor_done_1={}\n\
         anchor_done_2={}\n\
         night_hour={}\n\
         night_ended_today={}\n\
         last_unix_secs={}\n\
         claimed_goals_mask={}\n\
         pomo_focus_mins={}\n\
         pomo_break_mins={}\n\
         today_date={}\n\
         today_pomos={}\n\
         total_pomos={}\n",
        data.disposition,
        data.coins,
        b(data.sound_muted),
        data.inv_snack,
        data.inv_fish,
        data.inv_salmon,
        data.inv_coffee,
        b(data.has_books),
        b(data.has_plant),
        b(data.has_cushion),
        b(data.has_lamp),
        b(data.show_books),
        b(data.show_plant),
        b(data.show_cushion),
        b(data.show_lamp),
        sanitize_single_line(&data.morning_habits[0]),
        sanitize_single_line(&data.morning_habits[1]),
        sanitize_single_line(&data.morning_habits[2]),
        data.morning_done_mask,
        b(data.morning_card_dismissed),
        sanitize_single_line(&data.anchors[0]),
        sanitize_single_line(&data.anchors[1]),
        sanitize_single_line(&data.anchors[2]),
        b(data.anchors_done[0]),
        b(data.anchors_done[1]),
        b(data.anchors_done[2]),
        data.night_hour,
        b(data.night_ended_today),
        now_unix_secs(),
        data.claimed_goals_mask,
        data.pomo_focus_mins,
        data.pomo_break_mins,
        data.today_date,
        data.today_pomos,
        data.total_pomos,
    );
    let _ = fs::write(dir.join("save.txt"), save_txt);

    let mut hist_lines: Vec<String> = data
        .history
        .iter()
        .map(|((d, c), s)| format!("{d}|{}|{s}", c.key()))
        .collect();
    hist_lines.sort();
    let mut hist_txt = String::from("# YYYY-MM-DD|categoria|segundos\n");
    for l in hist_lines {
        hist_txt.push_str(&l);
        hist_txt.push('\n');
    }
    let _ = fs::write(dir.join("history.csv"), hist_txt);
}

pub fn format_duration(secs: u64) -> String {
    let total_mins = secs / 60;
    let h = total_mins / 60;
    let m = total_mins % 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if total_mins > 0 {
        format!("{m}m")
    } else if secs > 0 {
        format!("{secs}s")
    } else {
        String::from("0m")
    }
}
