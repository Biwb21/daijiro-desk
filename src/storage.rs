use crate::detector::FocusCategory;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub name: String,
    pub category: FocusCategory,
}

#[derive(Debug, Clone, Default)]
pub struct PeriodMetrics {
    pub writing_secs: u64,
    pub reading_secs: u64,
    pub study_secs: u64,
}

impl PeriodMetrics {
    pub fn total(&self) -> u64 {
        self.writing_secs + self.reading_secs + self.study_secs
    }

    pub fn add(&mut self, cat: FocusCategory, secs: u64) {
        match cat {
            FocusCategory::Writing => self.writing_secs += secs,
            FocusCategory::Reading => self.reading_secs += secs,
            FocusCategory::Study => self.study_secs += secs,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SavedData {
    // Sobrevivência & Economia do Daijiro
    pub hp: u8,
    pub hunger: u8,
    pub coins: u32,
    pub inv_snack: u32,
    pub inv_fish: u32,
    pub inv_salmon: u32,
    pub inv_coffee: u32,
    pub last_unix_secs: u64,

    // Metas diárias já resgatadas hoje (bitmask: 1=1h, 2=2h, 4=4h)
    pub claimed_goals_mask: u8,

    // Config Pomodoro
    pub pomo_focus_mins: u64,
    pub pomo_break_mins: u64,
    pub today_date: String,
    pub today_pomos: u32,
    pub total_pomos: u32,

    // Projetos e histórico diário: chave (date YYYY-MM-DD, category, project_name) -> segundos
    pub projects: Vec<Project>,
    pub selected_project: usize,
    pub history: HashMap<(String, FocusCategory, String), u64>,
}

impl SavedData {
    pub fn default_for_today(today: String) -> Self {
        Self {
            hp: 100,
            hunger: 80,
            coins: 25,
            inv_snack: 1,
            inv_fish: 1,
            inv_salmon: 0,
            inv_coffee: 0,
            last_unix_secs: now_unix_secs(),
            claimed_goals_mask: 0,
            pomo_focus_mins: 25,
            pomo_break_mins: 5,
            today_date: today,
            today_pomos: 0,
            total_pomos: 0,
            projects: default_projects(),
            selected_project: 0,
            history: HashMap::new(),
        }
    }

    pub fn is_dead(&self) -> bool {
        self.hp == 0
    }

    pub fn active_project(&self) -> Option<&Project> {
        self.projects.get(self.selected_project).or_else(|| self.projects.first())
    }

    pub fn total_food_items(&self) -> u32 {
        self.inv_snack + self.inv_fish + self.inv_salmon + self.inv_coffee
    }

    pub fn add_focus_second(&mut self, cat: FocusCategory, project_name: &str) {
        let key = (self.today_date.clone(), cat, project_name.to_string());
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

        for ((date, cat, _proj), &secs) in &self.history {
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

    /// Tempo por projeto na semana (últimos 7 dias), ordenado do maior para o menor
    pub fn project_breakdown_week(&self) -> Vec<(String, FocusCategory, u64)> {
        let today_ord = parse_ymd_ordinal(&self.today_date).unwrap_or(0);
        let mut map: HashMap<(String, FocusCategory), u64> = HashMap::new();
        for ((date, cat, proj), &secs) in &self.history {
            if let Some(ord) = parse_ymd_ordinal(date) {
                if ord <= today_ord && today_ord.saturating_sub(ord) < 7 {
                    *map.entry((proj.clone(), *cat)).or_insert(0) += secs;
                }
            }
        }
        let mut items: Vec<_> = map.into_iter().map(|((p, c), s)| (p, c, s)).collect();
        items.sort_by(|a, b| b.2.cmp(&a.2));
        items
    }

    pub fn today_total_secs(&self) -> u64 {
        let (day, _, _, _) = self.compute_metrics();
        day.total()
    }
}

fn default_projects() -> Vec<Project> {
    vec![
        Project {
            name: String::from("Escrita Geral"),
            category: FocusCategory::Writing,
        },
        Project {
            name: String::from("Leitura de Física"),
            category: FocusCategory::Reading,
        },
        Project {
            name: String::from("Estudos da Faculdade"),
            category: FocusCategory::Study,
        },
    ]
}

/// Converte YYYY-MM-DD em número ordinal de dias (algoritmo civil de Howard Hinnant, sem crates extras)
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

fn data_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join(".local")
            .join("share")
            .join("daijiro-desk")
    })
}


/// Migra automaticamente dados antigos de `~/.local/share/leo-companion` para `~/.local/share/daijiro-desk`
/// na primeira execução, preservando moedas, projetos, histórico e lembretes.
pub fn migrate_legacy_data_if_needed() {
    let Some(home) = std::env::var_os("HOME") else { return };
    let old_dir = PathBuf::from(&home).join(".local/share/leo-companion");
    let new_dir = PathBuf::from(&home).join(".local/share/daijiro-desk");
    if old_dir.is_dir() && !new_dir.exists() {
        let _ = fs::create_dir_all(&new_dir);
        for file in ["save.txt", "projects.txt", "history.csv", "reminders.txt", "ai_config.txt"] {
            let src = old_dir.join(file);
            let dst = new_dir.join(file);
            if src.is_file() && !dst.exists() {
                let _ = fs::copy(src, dst);
            }
        }
    }
}

pub fn load() -> SavedData {
    migrate_legacy_data_if_needed();
    let today = current_local_date();
    let mut data = SavedData::default_for_today(today.clone());

    let Some(dir) = data_dir() else {
        return data;
    };

    // 1) Carrega save.txt
    if let Ok(txt) = fs::read_to_string(dir.join("save.txt")) {
        let mut stored_date = String::new();
        for line in txt.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "hp" => { if let Ok(n) = v.parse::<u8>() { data.hp = n.min(100); } }
                "hunger" => { if let Ok(n) = v.parse::<u8>() { data.hunger = n.min(100); } }
                "coins" => { if let Ok(n) = v.parse() { data.coins = n; } }
                "inv_snack" => { if let Ok(n) = v.parse() { data.inv_snack = n; } }
                "inv_fish" | "fish" => { if let Ok(n) = v.parse() { data.inv_fish = n; } }
                "inv_salmon" => { if let Ok(n) = v.parse() { data.inv_salmon = n; } }
                "inv_coffee" => { if let Ok(n) = v.parse() { data.inv_coffee = n; } }
                "last_unix_secs" => { if let Ok(n) = v.parse() { data.last_unix_secs = n; } }
                "claimed_goals_mask" => { if let Ok(n) = v.parse() { data.claimed_goals_mask = n; } }
                "pomo_focus_mins" => { if let Ok(n) = v.parse::<u64>() { data.pomo_focus_mins = n.clamp(5, 90); } }
                "pomo_break_mins" => { if let Ok(n) = v.parse::<u64>() { data.pomo_break_mins = n.clamp(1, 30); } }
                "today_date" => stored_date = v.to_string(),
                "today_pomos" => { if let Ok(n) = v.parse() { data.today_pomos = n; } }
                "total_pomos" => { if let Ok(n) = v.parse() { data.total_pomos = n; } }
                "selected_project" => { if let Ok(n) = v.parse() { data.selected_project = n; } }
                _ => {}
            }
        }

        // Decaimento suave de fome offline (1 ponto a cada 25 min)
        let now = now_unix_secs();
        if data.last_unix_secs > 0 && now > data.last_unix_secs && !data.is_dead() {
            let offline_mins = (now - data.last_unix_secs) / 60;
            let hunger_drop = (offline_mins / 25).min(100) as u8;
            if hunger_drop > data.hunger {
                let extra = hunger_drop - data.hunger;
                data.hunger = 0;
                data.hp = data.hp.saturating_sub(extra);
            } else {
                data.hunger = data.hunger.saturating_sub(hunger_drop);
            }
        }
        data.last_unix_secs = now;

        if stored_date != today {
            data.today_date = today;
            data.today_pomos = 0;
            data.claimed_goals_mask = 0;
        }
    }

    // 2) Carrega projects.txt
    if let Ok(txt) = fs::read_to_string(dir.join("projects.txt")) {
        let mut loaded = Vec::new();
        for line in txt.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((cat_s, name_s)) = line.split_once('|') {
                if let Some(cat) = FocusCategory::from_key(cat_s) {
                    let name = name_s.trim().to_string();
                    if !name.is_empty() {
                        loaded.push(Project { name, category: cat });
                    }
                }
            }
        }
        if !loaded.is_empty() {
            data.projects = loaded;
        }
    }
    if data.selected_project >= data.projects.len() {
        data.selected_project = 0;
    }

    // 3) Carrega history.csv (YYYY-MM-DD|categoria|projeto|segundos)
    if let Ok(txt) = fs::read_to_string(dir.join("history.csv")) {
        for line in txt.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut parts = line.splitn(4, '|');
            let Some(date) = parts.next() else { continue };
            let Some(cat_s) = parts.next() else { continue };
            let Some(proj) = parts.next() else { continue };
            let Some(secs_s) = parts.next() else { continue };
            if let (Some(cat), Ok(secs)) = (FocusCategory::from_key(cat_s), secs_s.trim().parse::<u64>()) {
                let key = (date.trim().to_string(), cat, proj.trim().to_string());
                *data.history.entry(key).or_insert(0) += secs;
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

    let save_txt = format!(
        "hp={}\n\
         hunger={}\n\
         coins={}\n\
         inv_snack={}\n\
         inv_fish={}\n\
         inv_salmon={}\n\
         inv_coffee={}\n\
         last_unix_secs={}\n\
         claimed_goals_mask={}\n\
         pomo_focus_mins={}\n\
         pomo_break_mins={}\n\
         today_date={}\n\
         today_pomos={}\n\
         total_pomos={}\n\
         selected_project={}\n",
        data.hp,
        data.hunger,
        data.coins,
        data.inv_snack,
        data.inv_fish,
        data.inv_salmon,
        data.inv_coffee,
        now_unix_secs(),
        data.claimed_goals_mask,
        data.pomo_focus_mins,
        data.pomo_break_mins,
        data.today_date,
        data.today_pomos,
        data.total_pomos,
        data.selected_project,
    );
    let _ = fs::write(dir.join("save.txt"), save_txt);

    let mut proj_txt = String::from("# categoria|nome do projeto\n");
    for p in &data.projects {
        proj_txt.push_str(&format!("{}|{}\n", p.category.key(), p.name));
    }
    let _ = fs::write(dir.join("projects.txt"), proj_txt);

    let mut hist_lines: Vec<String> = data
        .history
        .iter()
        .map(|((d, c, p), s)| format!("{d}|{}|{p}|{s}", c.key()))
        .collect();
    hist_lines.sort();
    let mut hist_txt = String::from("# YYYY-MM-DD|categoria|projeto|segundos\n");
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
