mod backup;
mod brain;
mod detector;
mod reminders;
mod sound;
mod sprites;
mod storage;

use detector::{FocusCategory, WindowKind, spawn_window_watcher};
use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry};
use iced::widget::{Space, button, column, container, mouse_area, row, text, text_input};
use iced::{
    Alignment, Border, Color, Element, Length, Point, Rectangle, Renderer, Size, Subscription, Task,
    Theme, time,
};
use iced::window;
use reminders::{ActiveAlert, HabitReminder, current_local_hm, parse_hhmm, send_desktop_notification};
use sound::Sfx;
use std::fs;
use std::path::Path;
use brain::{AiBackend, AiConfig, ChatReply};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;
use storage::{Project, SavedData, format_duration};

const LOCK_PATH: &str = "/tmp/daijiro-desk.lock";
const POPUP_W: f32 = 276.0;
const POPUP_H: f32 = 360.0;
const HIDDEN_W: f32 = 76.0;
const HIDDEN_H: f32 = 68.0;

const HUNGER_TICK_SECS: u64 = 240;
const STARVE_HP_TICK_SECS: u64 = 90;

const LEO_SLUMP_QUOTES: &[&str] = &[
    "Miau... só 5 minutinhos de cochilo...",
    "Zzz... minha pata cansou...",
    "E se a gente fizesse uma soneca?",
    "Tô olhando pro nada... me cutuca!",
];

const LEO_WOKE_QUOTES: &[&str] = &[
    "Miau! Valeu, voltei pro foco!",
    "Opa! Obrigado pelo empurrão!",
    "Acordei! Bora produzir juntos!",
];

const LEO_PET_QUOTES: &[&str] = &[
    "Prrr... ♥",
    "Miau~ gostei do carinho!",
    "Ronron... agora tô inspirado!",
    "Prrr... bora focar juntos!",
];

const WRITING_QUOTES: &[&str] = &[
    "Um parágrafo de cada vez. Você consegue! Miau~",
    "Rascunho imperfeito ganha de página em branco!",
    "Se travar, escreve sem julgar e revisa depois.",
    "Tô escrevendo aqui na minha mesinha com você!",
];

const READING_QUOTES: &[&str] = &[
    "Ler devagar e anotar as ideias fixa muito mais! Miau~",
    "Gatos caem de pé por conservação de momento angular!",
    "No vácuo, uma pena e uma bigorna caem juntas!",
    "Só mais um capítulo! Tô lendo contigo!",
];

const STUDY_QUOTES: &[&str] = &[
    "A luz leva ~8 min e 20 s do Sol até a Terra.",
    "Entropia explica por que minha mesa bagunça sozinha.",
    "Revisão ativa + pausa curta = combo imbatível!",
    "F = ma — constância vence a inércia dos estudos!",
];

const IDLE_QUOTES: &[&str] = &[
    "Escolha um projeto no Pomodoro e clique em Iniciar!",
    "Ative o Pop-up quando quiser que eu fique no canto da tela!",
    "Complete Pomodoros e metas pra ganhar moedas e me alimentar!",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FoodItem {
    Snack,
    Fish,
    Salmon,
    Coffee,
}

impl FoodItem {
    fn name(self) -> &'static str {
        match self {
            FoodItem::Snack => "Petisco Simples",
            FoodItem::Fish => "Peixinho Fresco",
            FoodItem::Salmon => "Salmão Especial",
            FoodItem::Coffee => "Café Mágico",
        }
    }

    fn price(self) -> u32 {
        match self {
            FoodItem::Snack => 10,
            FoodItem::Fish => 25,
            FoodItem::Salmon => 50,
            FoodItem::Coffee => 35,
        }
    }

    fn effect_desc(self) -> &'static str {
        match self {
            FoodItem::Snack => "+20 Fome, +5 Vida",
            FoodItem::Fish => "+45 Fome, +15 Vida",
            FoodItem::Salmon => "+100 Fome, +35 Vida",
            FoodItem::Coffee => "+25 Vida, +10m foco",
        }
    }
}


fn daijiro_window_icon() -> Option<window::Icon> {
    window::icon::from_rgba(sprites::app_icon_rgba(), 64, 64).ok()
}

fn acquire_single_instance_lock() -> bool {
    if let Ok(contents) = fs::read_to_string(LOCK_PATH) {
        if let Ok(pid) = contents.trim().parse::<u32>() {
            let cmdline_path = format!("/proc/{pid}/cmdline");
            if let Ok(cmd) = fs::read_to_string(&cmdline_path) {
                if cmd.contains("daijiro-desk") {
                    eprintln!("Daijiro Desk já está aberta (PID {pid}).");
                    return false;
                }
            }
        }
    }
    let _ = fs::write(LOCK_PATH, std::process::id().to_string());
    true
}

fn release_lock() {
    if Path::new(LOCK_PATH).exists() {
        let _ = fs::remove_file(LOCK_PATH);
    }
}

pub fn main() -> iced::Result {
    if !acquire_single_instance_lock() {
        return Ok(());
    }

    backup::run_daily_auto_backup();
    sound::init_sfx();

    let result = iced::daemon(
        LeoCompanion::new,
        LeoCompanion::update,
        LeoCompanion::view,
    )
    .title(LeoCompanion::title)
    .subscription(LeoCompanion::subscription)
    .style(LeoCompanion::style)
    .run();

    release_lock();
    result
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HubTab {
    Home,
    Pomodoro,
    Metrics,
    Shop,
    Reminders,
    Config,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PomodoroState {
    Off,
    Focus { remaining: u64, paused: bool },
    Break { remaining: u64, paused: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LeoMood {
    Idle,
    Focusing(FocusCategory),
    LeoProcrastinating(FocusCategory),
    UserProcrastinating(FocusCategory),
}

struct SpriteCanvas {
    grid: &'static [&'static str; 32],
}

impl<Message> canvas::Program<Message> for SpriteCanvas {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), sprites::STAGE_BG);

        let px = bounds.width.min(bounds.height) / 32.0;
        let ox = (bounds.width - px * 32.0) * 0.5;
        let oy = (bounds.height - px * 32.0) * 0.5;

        for (y, row) in self.grid.iter().enumerate() {
            for (x, ch) in row.bytes().enumerate() {
                if let Some(color) = sprites::palette(ch) {
                    frame.fill_rectangle(
                        Point::new(ox + x as f32 * px, oy + y as f32 * px),
                        Size::new(px + 0.3, px + 0.3),
                        color,
                    );
                }
            }
        }

        vec![frame.into_geometry()]
    }
}

struct LeoCompanion {
    watcher: Arc<AtomicU8>,
    detector_label: &'static str,
    saved: SavedData,
    reminders: Vec<HabitReminder>,
    active_alert: Option<ActiveAlert>,
    snoozed_alert: Option<(String, String, u64)>,

    // Inputs da Central
    input_time: String,
    input_title: String,
    reminder_err: Option<String>,
    input_project_name: String,
    input_project_cat: FocusCategory,
    show_month_year: bool,
    ai_config: AiConfig,
    chat_input: String,
    chat_history: Vec<(String, String)>,
    chat_pending: Arc<Mutex<Option<ChatReply>>>,
    chat_waiting: bool,
    chat_last_source: String,
    chat_error: Option<String>,
    backup_status: Option<String>,

    // Controle de janelas: inicia APENAS com a Central; pop-up é sob demanda!
    hub_window_id: Option<iced::window::Id>,
    popup_window_id: Option<iced::window::Id>,
    popup_wanted: bool,
    popup_recreate_secs: Option<u8>,
    last_tick_unix: u64,
    hub_tab: HubTab,
    popup_hidden: bool,

    mood: LeoMood,
    pomodoro: PomodoroState,
    app_paused: bool,
    manual_override: Option<FocusCategory>,
    last_focus_cat: Option<FocusCategory>,
    anim_tick: usize,
    pet_ticks_left: usize,
    eat_ticks_left: usize,
    appear_step: Option<usize>,
    hiding_step: Option<(usize, iced::window::Id)>,
    pet_count: usize,
    quote_index: usize,
    muted: bool,
    seconds_since_hunger_drop: u64,
    seconds_since_starve_dmg: u64,
    seconds_since_tip: u64,
    seconds_since_save: u64,
    seconds_since_clock_check: u64,
    away_seconds: u64,
    seconds_since_slump: u64,
    next_slump_threshold: u64,
    slump_count: usize,
    speech_bubble: Option<(String, u64)>,
}

#[derive(Debug, Clone)]
enum Message {
    PollFast,
    TickSecond,
    TickAnim,
    WindowClosed(iced::window::Id),
    OpenHub,
    TogglePopup,
    ClosePopup,
    SelectHubTab(HubTab),
    ToggleMonthYear,
    ChatInputChanged(String),
    SendChat,
    QuickChat(&'static str),
    ExportBackup,
    RestoreBackup,
    CycleAiBackend,
    OllamaUrlChanged(String),
    OllamaModelChanged(String),
    GeminiKeyChanged(String),
    GeminiModelChanged(String),
    PasteGeminiKey,
    SaveAiConfig,
    SelectProject(usize),
    InputProjectNameChanged(String),
    CycleNewProjectCategory,
    AddProject,
    DeleteProject(usize),
    PetLeo,
    BuyFood(FoodItem),
    FeedFood(FoodItem),
    QuickFeed,
    ReviveLeo,
    ToggleMute,
    ToggleAppPause,
    StartHide(iced::window::Id),
    PopBack(iced::window::Id),
    PomodoroPlayPause,
    PomodoroReset,
    AdjustFocusMins(i64),
    AdjustBreakMins(i64),
    ApplyPreset(u64, u64),
    InputTimeChanged(String),
    InputTitleChanged(String),
    AddReminder,
    DeleteReminder(usize),
    TestReminderNow(usize),
    CompleteAlert,
    SnoozeAlert,
    SayThematicQuote,
    DragPopup(iced::window::Id),
    CycleManualMode,
    NudgeLeo,
    UserReturned,
    Quit,
}

impl LeoCompanion {
    fn new() -> (Self, Task<Message>) {
        let saved = storage::load();
        let reminders = reminders::load_reminders();
        let (watcher, detector_label) = spawn_window_watcher();
        let (hub_id, open_hub) = window::open(window::Settings {
            size: Size::new(660.0, 560.0),
            icon: daijiro_window_icon(),
            ..window::Settings::default()
        });
        let greeting = if saved.is_dead() {
            "Daijiro morreu de fome... Clique em Reviver na Central!"
        } else if saved.hunger <= 25 {
            "Miau... tô com fome! Conclua metas pra comprar comida!"
        } else {
            "Miau! Bem-vindo à Daijiro Desk ♥"
        };

        let app = Self {
            watcher,
            detector_label,
            saved,
            reminders,
            active_alert: None,
            snoozed_alert: None,
            input_time: String::from("16:00"),
            input_title: String::new(),
            reminder_err: None,
            input_project_name: String::new(),
            input_project_cat: FocusCategory::Study,
            show_month_year: false,
            ai_config: brain::load_ai_config(),
            chat_input: String::new(),
            chat_history: vec![(
                String::from("Daijiro"),
                String::from("Miau! Pode conversar comigo aqui ou perguntar 'como fui hoje?' ♥"),
            )],
            chat_pending: Arc::new(Mutex::new(None)),
            chat_waiting: false,
            chat_last_source: String::from("Local"),
            chat_error: None,
            backup_status: None,
            hub_window_id: Some(hub_id),
            popup_window_id: None,
            popup_wanted: false,
            popup_recreate_secs: None,
            last_tick_unix: storage::now_unix_secs(),
            hub_tab: HubTab::Home,
            popup_hidden: false,
            mood: LeoMood::Idle,
            pomodoro: PomodoroState::Off,
            app_paused: false,
            manual_override: None,
            last_focus_cat: None,
            anim_tick: 0,
            pet_ticks_left: 0,
            eat_ticks_left: 0,
            appear_step: None,
            hiding_step: None,
            pet_count: 0,
            quote_index: 0,
            muted: false,
            seconds_since_hunger_drop: 0,
            seconds_since_starve_dmg: 0,
            seconds_since_tip: 0,
            seconds_since_save: 0,
            seconds_since_clock_check: 9,
            away_seconds: 0,
            seconds_since_slump: 0,
            next_slump_threshold: 180,
            slump_count: 0,
            speech_bubble: Some((greeting.into(), 9)),
        };
        (app, open_hub.discard())
    }

    fn title(&self, id: iced::window::Id) -> String {
        if self.hub_window_id == Some(id) {
            String::from("Daijiro Desk")
        } else {
            String::from("Daijiro Pop-up")
        }
    }

    fn popup_size(&self) -> Size {
        if self.popup_hidden {
            Size::new(HIDDEN_W, HIDDEN_H)
        } else {
            Size::new(POPUP_W, POPUP_H)
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch(vec![
            window::close_events().map(Message::WindowClosed),
            time::every(Duration::from_millis(200)).map(|_| Message::PollFast),
            time::every(Duration::from_millis(160)).map(|_| Message::TickAnim),
            time::every(Duration::from_secs(1)).map(|_| Message::TickSecond),
        ])
    }

    fn style(&self, theme: &Theme) -> iced::theme::Style {
        iced::theme::Style {
            background_color: Color::TRANSPARENT,
            text_color: theme.palette().text,
        }
    }

    fn say(&mut self, msg: impl Into<String>, secs: u64) {
        self.speech_bubble = Some((msg.into(), secs));
    }

    fn open_hub_window(&mut self) -> Task<Message> {
        if let Some(id) = self.hub_window_id {
            return window::gain_focus(id);
        }
        let (id, task) = window::open(window::Settings {
            size: Size::new(660.0, 560.0),
            icon: daijiro_window_icon(),
            ..window::Settings::default()
        });
        self.hub_window_id = Some(id);
        task.discard()
    }

    fn open_popup_window(&mut self) -> Task<Message> {
        if let Some(id) = self.popup_window_id {
            return window::gain_focus(id);
        }
        self.popup_wanted = true;
        self.popup_recreate_secs = None;
        self.appear_step = Some(0);
        self.hiding_step = None;
        sound::play(Sfx::PopIn, self.muted);
        let (id, task) = window::open(window::Settings {
            size: self.popup_size(),
            decorations: false,
            transparent: true,
            resizable: false,
            level: window::Level::AlwaysOnTop,
            icon: daijiro_window_icon(),
            ..window::Settings::default()
        });
        self.popup_window_id = Some(id);
        detector::pin_popup_on_top("Daijiro Pop-up");
        task.discard()
    }

    fn check_daily_coin_goals(&mut self) {
        let mins = self.saved.today_total_secs() / 60;
        let goals: &[(u8, u64, u32, &str)] = &[
            (1, 60, 30, "Meta 1h concluída! +30 moedas!"),
            (2, 120, 75, "Meta 2h concluída! +75 moedas!"),
            (4, 240, 160, "Meta 4h concluída! +160 moedas!"),
        ];

        for &(bit, target_m, reward, msg) in goals {
            if mins >= target_m && (self.saved.claimed_goals_mask & bit) == 0 {
                self.saved.claimed_goals_mask |= bit;
                self.saved.coins = self.saved.coins.saturating_add(reward);
                storage::save(&self.saved);
                self.pet_ticks_left = 22;
                self.say(msg, 10);
                sound::play(Sfx::Celebrate, self.muted);
                send_desktop_notification("Daijiro Desk • Meta batida!", msg);
            }
        }
    }

    fn tick_survival(&mut self) {
        if self.saved.is_dead() {
            return;
        }

        self.seconds_since_hunger_drop += 1;
        if self.seconds_since_hunger_drop >= HUNGER_TICK_SECS {
            self.seconds_since_hunger_drop = 0;
            if self.saved.hunger > 0 {
                self.saved.hunger -= 1;
                storage::save(&self.saved);
                if self.saved.hunger == 20 {
                    self.say("Miau... minha barriguinha tá roncando! (Fome 20%)", 10);
                    sound::play(Sfx::Slump, self.muted);
                }
            }
        }

        if self.saved.hunger == 0 {
            self.seconds_since_starve_dmg += 1;
            if self.seconds_since_starve_dmg >= STARVE_HP_TICK_SECS {
                self.seconds_since_starve_dmg = 0;
                self.saved.hp = self.saved.hp.saturating_sub(2);
                storage::save(&self.saved);
                if self.saved.hp == 0 {
                    self.say("Daijiro morreu de fome... Reviva ele na Central!", 999);
                    sound::play(Sfx::Angry, self.muted);
                    send_desktop_notification(
                        "Daijiro morreu de fome...",
                        "Conclua metas de foco para ganhar moedas e alimentar o Daijiro!",
                    );
                } else if self.saved.hp <= 30 && self.speech_bubble.is_none() {
                    self.say(format!("Socorro! Tô com fome! Vida: {}%", self.saved.hp), 8);
                    sound::play(Sfx::Angry, self.muted);
                }
            }
        } else {
            self.seconds_since_starve_dmg = 0;
        }
    }

    fn fire_alert(&mut self, title: String, time_label: String) -> Task<Message> {
        send_desktop_notification(
            &format!("Daijiro • Lembrete ({time_label})"),
            &format!("Hora de: {title}!"),
        );
        let alert = ActiveAlert {
            title,
            time_label,
            elapsed_secs: 0,
            snooze_until_secs: None,
        };
        self.say(alert.message(), 999);
        self.active_alert = Some(alert);
        sound::play(Sfx::Nudge, self.muted);

        if self.popup_hidden {
            self.popup_hidden = false;
            self.appear_step = Some(0);
            self.hiding_step = None;
            if let Some(id) = self.popup_window_id {
                return window::resize(id, self.popup_size());
            }
        }
        Task::none()
    }

    fn check_reminders(&mut self) -> Task<Message> {
        if let Some((title, time_label, rem)) = self.snoozed_alert.clone() {
            if rem <= 1 {
                self.snoozed_alert = None;
                return self.fire_alert(title, time_label);
            } else {
                self.snoozed_alert = Some((title, time_label, rem - 1));
            }
        }

        if let Some(alert) = &mut self.active_alert {
            let prev_level = alert.anger_level();
            alert.elapsed_secs += 1;
            let new_level = alert.anger_level();

            if new_level != prev_level {
                let msg = alert.message();
                let title_copy = alert.title.clone();
                self.say(msg, 999);
                sound::play(Sfx::Angry, self.muted);
                if new_level == 2 {
                    send_desktop_notification(
                        "Daijiro está ficando bravo! 💢",
                        &format!("Você ainda não marcou como feito: {title_copy}!"),
                    );
                }
            } else if new_level == 2 && alert.elapsed_secs % 45 == 0 {
                sound::play(Sfx::Angry, self.muted);
            }
            return Task::none();
        }

        self.seconds_since_clock_check += 1;
        if self.seconds_since_clock_check < 10 {
            return Task::none();
        }
        self.seconds_since_clock_check = 0;

        if let Some((h, m, today)) = current_local_hm() {
            let mut triggered: Option<(String, String)> = None;
            for r in &mut self.reminders {
                if r.hour == h && r.minute == m && r.last_triggered_date != today {
                    r.last_triggered_date = today.clone();
                    triggered = Some((r.title.clone(), r.time_str()));
                    break;
                }
            }
            if let Some((title, time_label)) = triggered {
                reminders::save_reminders(&self.reminders);
                return self.fire_alert(title, time_label);
            }
        }
        Task::none()
    }

    fn record_focus_second(&mut self, cat: FocusCategory) {
        let project_name = if matches!(self.pomodoro, PomodoroState::Focus { paused: false, .. }) {
            self.saved
                .active_project()
                .map(|p| p.name.clone())
                .unwrap_or_else(|| cat.name().to_string())
        } else if let Some(p) = self.saved.active_project() {
            if p.category == cat {
                p.name.clone()
            } else {
                format!("{} (Auto)", cat.name())
            }
        } else {
            format!("{} (Auto)", cat.name())
        };

        self.saved.add_focus_second(cat, &project_name);
        self.check_daily_coin_goals();
        self.seconds_since_save += 1;
        if self.seconds_since_save >= 30 {
            self.seconds_since_save = 0;
            storage::save(&self.saved);
        }
    }

    fn trigger_thematic_quote(&mut self) {
        let pool = match self.mood {
            LeoMood::Focusing(FocusCategory::Writing)
            | LeoMood::UserProcrastinating(FocusCategory::Writing) => WRITING_QUOTES,
            LeoMood::Focusing(FocusCategory::Reading)
            | LeoMood::UserProcrastinating(FocusCategory::Reading) => READING_QUOTES,
            LeoMood::Focusing(FocusCategory::Study)
            | LeoMood::UserProcrastinating(FocusCategory::Study) => STUDY_QUOTES,
            _ => match self.last_focus_cat {
                Some(FocusCategory::Writing) => WRITING_QUOTES,
                Some(FocusCategory::Reading) => READING_QUOTES,
                Some(FocusCategory::Study) => STUDY_QUOTES,
                None => IDLE_QUOTES,
            },
        };
        let quote = pool[self.quote_index % pool.len()];
        self.quote_index = self.quote_index.wrapping_add(1);
        self.seconds_since_tip = 0;
        self.say(quote, 9);
    }

    fn tick_pomodoro(&mut self) {
        match self.pomodoro {
            PomodoroState::Off => {}
            PomodoroState::Focus { remaining, paused } => {
                if paused {
                    return;
                }
                if remaining > 1 {
                    self.pomodoro = PomodoroState::Focus {
                        remaining: remaining - 1,
                        paused: false,
                    };
                } else {
                    self.pomodoro = PomodoroState::Break {
                        remaining: self.saved.pomo_break_mins * 60,
                        paused: false,
                    };
                    self.away_seconds = 0;
                    self.mood = LeoMood::Idle;
                    self.pet_ticks_left = 26;
                    self.saved.today_pomos += 1;
                    self.saved.total_pomos += 1;
                    let reward = if self.saved.pomo_focus_mins >= 45 { 20 } else { 10 };
                    self.saved.coins = self.saved.coins.saturating_add(reward);
                    storage::save(&self.saved);
                    let f = self.saved.pomo_focus_mins;
                    let b = self.saved.pomo_break_mins;
                    self.say(
                        format!("{f}m concluídos! +{reward} moedas! Descansa {b}m ♥"),
                        14,
                    );
                    sound::play(Sfx::Celebrate, self.muted);
                }
            }
            PomodoroState::Break { remaining, paused } => {
                if paused {
                    return;
                }
                if remaining > 1 {
                    self.pomodoro = PomodoroState::Break {
                        remaining: remaining - 1,
                        paused: false,
                    };
                } else {
                    self.pomodoro = PomodoroState::Off;
                    let f = self.saved.pomo_focus_mins;
                    self.say(format!("Pausa acabou! Bora pro próximo bloco de {f}m?"), 12);
                    sound::play(Sfx::Wake, self.muted);
                }
            }
        }
    }

    fn current_detected_category(&self) -> Option<(FocusCategory, WindowKind)> {
        // Se um Pomodoro de foco está rodando, usa a categoria do projeto escolhido!
        if matches!(self.pomodoro, PomodoroState::Focus { paused: false, .. }) {
            let kind = WindowKind::from_u8(self.watcher.load(Ordering::Relaxed));
            if kind == WindowKind::Distraction {
                return None;
            }
            if let Some(proj) = self.saved.active_project() {
                return Some((proj.category, kind));
            }
        }

        if let Some(forced) = self.manual_override {
            return Some((forced, WindowKind::Writing));
        }

        let kind = WindowKind::from_u8(self.watcher.load(Ordering::Relaxed));
        match kind {
            WindowKind::Writing => Some((FocusCategory::Writing, kind)),
            WindowKind::Reading => Some((FocusCategory::Reading, kind)),
            WindowKind::Study => Some((FocusCategory::Study, kind)),
            WindowKind::Ignored => match self.mood {
                LeoMood::Focusing(c) | LeoMood::LeoProcrastinating(c) => Some((c, kind)),
                _ => None,
            },
            _ => None,
        }
    }

    fn wake_leo_up(&mut self, cat: FocusCategory) {
        self.mood = LeoMood::Focusing(cat);
        self.seconds_since_slump = 0;
        self.next_slump_threshold = match self.slump_count % 3 {
            0 => 180,
            1 => 240,
            _ => 300,
        };
        let quote = LEO_WOKE_QUOTES[self.slump_count % LEO_WOKE_QUOTES.len()];
        self.say(quote, 6);
        sound::play(Sfx::Wake, self.muted);
    }

    fn feed_item(&mut self, item: FoodItem) {
        if self.saved.is_dead() {
            self.say("Reviva o Daijiro na aba principal antes de alimentar!", 6);
            return;
        }
        let stock = match item {
            FoodItem::Snack => &mut self.saved.inv_snack,
            FoodItem::Fish => &mut self.saved.inv_fish,
            FoodItem::Salmon => &mut self.saved.inv_salmon,
            FoodItem::Coffee => &mut self.saved.inv_coffee,
        };
        if *stock == 0 {
            self.say(format!("Sem {} na mochila! Compre na Lojinha.", item.name()), 6);
            sound::play(Sfx::Slump, self.muted);
            return;
        }
        *stock -= 1;

        match item {
            FoodItem::Snack => {
                self.saved.hunger = (self.saved.hunger + 20).min(100);
                self.saved.hp = (self.saved.hp + 5).min(100);
            }
            FoodItem::Fish => {
                self.saved.hunger = (self.saved.hunger + 45).min(100);
                self.saved.hp = (self.saved.hp + 15).min(100);
            }
            FoodItem::Salmon => {
                self.saved.hunger = 100;
                self.saved.hp = (self.saved.hp + 35).min(100);
            }
            FoodItem::Coffee => {
                self.saved.hp = (self.saved.hp + 25).min(100);
                self.seconds_since_slump = 0;
                self.next_slump_threshold = 600;
            }
        }
        storage::save(&self.saved);

        self.eat_ticks_left = 18;
        self.seconds_since_slump = 0;
        if let LeoMood::LeoProcrastinating(cat) = self.mood {
            self.mood = LeoMood::Focusing(cat);
        }
        self.say(format!("Nhac nhac! {} ({}) ♥", item.name(), item.effect_desc()), 6);
        sound::play(Sfx::Eat, self.muted);
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WindowClosed(id) => {
                if self.hub_window_id == Some(id) {
                    self.hub_window_id = None;
                }
                if self.popup_window_id == Some(id) {
                    self.popup_window_id = None;
                    // Se o compositor destruiu o layer-shell (ex: hibernação/suspensão/monitor desligado),
                    // reagenda a recriação automática em 2s!
                    if self.popup_wanted {
                        self.popup_recreate_secs = Some(2);
                        return Task::none();
                    }
                    self.popup_hidden = false;
                }
                // Encerra apenas se não houver Central, nem pop-up ativo, nem pop-up aguardando recriação
                if self.hub_window_id.is_none()
                    && self.popup_window_id.is_none()
                    && !self.popup_wanted
                {
                    storage::save(&self.saved);
                    reminders::save_reminders(&self.reminders);
                    release_lock();
                    std::process::exit(0);
                }
            }

            Message::OpenHub => {
                return self.open_hub_window();
            }

            Message::TogglePopup => {
                if self.popup_wanted || self.popup_window_id.is_some() {
                    self.popup_wanted = false;
                    self.popup_recreate_secs = None;
                    self.popup_hidden = false;
                    sound::play(Sfx::PopOut, self.muted);
                    if let Some(pid) = self.popup_window_id.take() {
                        return window::close(pid);
                    }
                } else {
                    return self.open_popup_window();
                }
            }

            Message::ClosePopup => {
                self.popup_wanted = false;
                self.popup_recreate_secs = None;
                self.popup_hidden = false;
                if let Some(pid) = self.popup_window_id.take() {
                    return window::close(pid);
                }
            }

            Message::SelectHubTab(tab) => {
                self.hub_tab = tab;
            }

            Message::ToggleMonthYear => {
                self.show_month_year = !self.show_month_year;
            }

            Message::ChatInputChanged(v) => {
                self.chat_input = v;
            }

            Message::SendChat => {
                let msg = self.chat_input.trim().to_string();
                if !msg.is_empty() && !self.chat_waiting {
                    self.chat_input.clear();
                    self.chat_history.push((String::from("Você"), msg.clone()));
                    if self.chat_history.len() > 6 {
                        self.chat_history.remove(0);
                    }
                    self.chat_waiting = true;
                    let seed = self.anim_tick + self.chat_history.len();
                    brain::spawn_chat_reply(
                        msg,
                        self.chat_history.clone(),
                        self.saved.clone(),
                        self.ai_config.clone(),
                        seed,
                        Arc::clone(&self.chat_pending),
                    );
                }
            }

            Message::QuickChat(prompt) => {
                if !self.chat_waiting {
                    let msg = prompt.to_string();
                    self.chat_history.push((String::from("Você"), msg.clone()));
                    if self.chat_history.len() > 6 {
                        self.chat_history.remove(0);
                    }
                    self.chat_waiting = true;
                    let seed = self.anim_tick + self.chat_history.len();
                    brain::spawn_chat_reply(
                        msg,
                        self.chat_history.clone(),
                        self.saved.clone(),
                        self.ai_config.clone(),
                        seed,
                        Arc::clone(&self.chat_pending),
                    );
                }
            }

            Message::ExportBackup => {
                storage::save(&self.saved);
                reminders::save_reminders(&self.reminders);
                match backup::export_manual_backup() {
                    Ok(path) => {
                        self.backup_status = Some(format!("Backup salvo em: {path}"));
                        sound::play(Sfx::Celebrate, self.muted);
                    }
                    Err(e) => {
                        self.backup_status = Some(e);
                        sound::play(Sfx::Slump, self.muted);
                    }
                }
            }

            Message::RestoreBackup => match backup::restore_latest_backup() {
                Ok(msg) => {
                    self.saved = storage::load();
                    self.reminders = reminders::load_reminders();
                    self.backup_status = Some(msg);
                    sound::play(Sfx::PopIn, self.muted);
                }
                Err(e) => {
                    self.backup_status = Some(e);
                    sound::play(Sfx::Slump, self.muted);
                }
            },

            Message::CycleAiBackend => {
                self.ai_config.backend = self.ai_config.backend.next();
            }

            Message::OllamaUrlChanged(v) => {
                self.ai_config.ollama_url = v;
            }

            Message::OllamaModelChanged(v) => {
                self.ai_config.ollama_model = v;
            }

            Message::GeminiKeyChanged(v) => {
                self.ai_config.gemini_api_key = v;
            }

            Message::GeminiModelChanged(v) => {
                self.ai_config.gemini_model = v;
            }

            Message::PasteGeminiKey => {
                if let Ok(out) = std::process::Command::new("wl-paste").arg("--no-newline").output() {
                    if let Ok(text) = String::from_utf8(out.stdout) {
                        let cleaned = text.trim().to_string();
                        if !cleaned.is_empty() {
                            self.ai_config.gemini_api_key = cleaned;
                            self.backup_status = Some(String::from("Chave colada! Clique em Salvar Configuração."));
                        }
                    }
                }
            }

            Message::SaveAiConfig => {
                brain::save_ai_config(&self.ai_config);
                self.backup_status = Some(format!(
                    "Cérebro salvo: {}!",
                    self.ai_config.backend.name()
                ));
                sound::play(Sfx::Pet, self.muted);
            }

            Message::SelectProject(idx) => {
                if idx < self.saved.projects.len() {
                    self.saved.selected_project = idx;
                    storage::save(&self.saved);
                    sound::play(Sfx::Pet, self.muted);
                }
            }

            Message::InputProjectNameChanged(v) => {
                self.input_project_name = v;
            }

            Message::CycleNewProjectCategory => {
                self.input_project_cat = self.input_project_cat.next();
            }

            Message::AddProject => {
                let name = self.input_project_name.trim().to_string();
                if !name.is_empty() {
                    self.saved.projects.push(Project {
                        name,
                        category: self.input_project_cat,
                    });
                    self.saved.selected_project = self.saved.projects.len() - 1;
                    self.input_project_name.clear();
                    storage::save(&self.saved);
                    sound::play(Sfx::Pet, self.muted);
                }
            }

            Message::DeleteProject(idx) => {
                if self.saved.projects.len() > 1 && idx < self.saved.projects.len() {
                    self.saved.projects.remove(idx);
                    if self.saved.selected_project >= self.saved.projects.len() {
                        self.saved.selected_project = 0;
                    }
                    storage::save(&self.saved);
                }
            }

            Message::BuyFood(item) => {
                let price = item.price();
                if self.saved.coins >= price {
                    self.saved.coins -= price;
                    match item {
                        FoodItem::Snack => self.saved.inv_snack += 1,
                        FoodItem::Fish => self.saved.inv_fish += 1,
                        FoodItem::Salmon => self.saved.inv_salmon += 1,
                        FoodItem::Coffee => self.saved.inv_coffee += 1,
                    }
                    storage::save(&self.saved);
                    self.say(format!("Comprou {}! Já está na mochila ♥", item.name()), 5);
                    sound::play(Sfx::Pet, self.muted);
                } else {
                    self.say(
                        format!("Faltam {} moedas! Conclua metas de foco.", price - self.saved.coins),
                        6,
                    );
                    sound::play(Sfx::Slump, self.muted);
                }
            }

            Message::FeedFood(item) => {
                self.feed_item(item);
            }

            Message::QuickFeed => {
                if self.saved.inv_snack > 0 {
                    self.feed_item(FoodItem::Snack);
                } else if self.saved.inv_fish > 0 {
                    self.feed_item(FoodItem::Fish);
                } else if self.saved.inv_salmon > 0 {
                    self.feed_item(FoodItem::Salmon);
                } else if self.saved.inv_coffee > 0 {
                    self.feed_item(FoodItem::Coffee);
                } else {
                    self.say("Mochila vazia! Abra a Central -> Lojinha!", 6);
                    sound::play(Sfx::Slump, self.muted);
                }
            }

            Message::ReviveLeo => {
                if self.saved.is_dead() {
                    self.saved.coins = 0;
                    self.saved.hp = 60;
                    self.saved.hunger = 60;
                    self.saved.inv_snack = self.saved.inv_snack.max(1);
                    storage::save(&self.saved);
                    self.appear_step = Some(0);
                    self.say("Miau... voltei! Não me deixa passar fome de novo! ♥", 8);
                    sound::play(Sfx::PopIn, self.muted);
                }
            }

            Message::PollFast => {
                if self.chat_waiting {
                    let pending_reply = self.chat_pending.lock().ok().and_then(|mut g| g.take());
                    if let Some(reply) = pending_reply {
                        self.chat_waiting = false;
                        self.chat_last_source = reply.source_tag.to_string();
                        self.chat_error = reply.error_note;
                        self.say(reply.text.clone(), 9);
                        self.chat_history.push((
                            format!("Daijiro [{}]", reply.source_tag),
                            reply.text,
                        ));
                        if self.chat_history.len() > 6 {
                            self.chat_history.remove(0);
                        }
                        sound::play(Sfx::Pet, self.muted);
                    }
                }
                if self.saved.is_dead()
                    || self.app_paused
                    || matches!(self.pomodoro, PomodoroState::Break { .. })
                {
                    return Task::none();
                }

                if let Some((cat, _)) = self.current_detected_category() {
                    self.away_seconds = 0;
                    self.last_focus_cat = Some(cat);
                    match self.mood {
                        LeoMood::UserProcrastinating(_) => {
                            self.mood = LeoMood::Focusing(cat);
                            if self.active_alert.is_none() {
                                self.say("Miau! Voltamos com tudo!", 6);
                            }
                            sound::play(Sfx::Wake, self.muted);
                        }
                        LeoMood::LeoProcrastinating(_) => {
                            self.mood = LeoMood::LeoProcrastinating(cat);
                        }
                        _ => {
                            self.mood = LeoMood::Focusing(cat);
                        }
                    }
                }
            }

            Message::TickAnim => {
                self.anim_tick = self.anim_tick.wrapping_add(1);
                if self.eat_ticks_left > 0 {
                    self.eat_ticks_left -= 1;
                }
                if self.pet_ticks_left > 0 {
                    self.pet_ticks_left -= 1;
                }

                if let Some(step) = self.appear_step {
                    if step + 1 < sprites::APPEARING.len() {
                        self.appear_step = Some(step + 1);
                    } else {
                        self.appear_step = None;
                    }
                }

                if let Some((step, id)) = self.hiding_step {
                    if step + 1 < sprites::HIDING.len() {
                        self.hiding_step = Some((step + 1, id));
                    } else {
                        self.hiding_step = None;
                        self.popup_hidden = true;
                        return window::resize(id, self.popup_size());
                    }
                }
            }

            Message::TickSecond => {
                // Detecta retorno de hibernação/suspensão (salto > 15s no relógio)
                let now_unix = storage::now_unix_secs();
                if now_unix > self.last_tick_unix + 15 {
                    self.last_tick_unix = now_unix;
                    if self.popup_wanted {
                        // Fecha eventual superfície órfã do compositor e recria em 2s no monitor ativo
                        let close_stale = self.popup_window_id.take().map(window::close);
                        self.popup_recreate_secs = Some(2);
                        if let Some(t) = close_stale {
                            return t;
                        }
                    }
                } else {
                    self.last_tick_unix = now_unix;
                }

                // Recria o pop-up automaticamente após retorno de hibernação ou queda de output Wayland
                if let Some(secs) = self.popup_recreate_secs {
                    if secs <= 1 {
                        self.popup_recreate_secs = None;
                        if self.popup_wanted && self.popup_window_id.is_none() {
                            return self.open_popup_window();
                        }
                    } else {
                        self.popup_recreate_secs = Some(secs - 1);
                    }
                }

                if self.active_alert.is_none() {
                    if let Some((_, rem)) = &mut self.speech_bubble {
                        if *rem > 1 {
                            *rem -= 1;
                        } else {
                            self.speech_bubble = None;
                        }
                    }
                }

                let alert_task = self.check_reminders();

                if self.app_paused {
                    self.mood = LeoMood::Idle;
                    return alert_task;
                }

                self.tick_survival();
                if self.saved.is_dead() {
                    return alert_task;
                }

                self.tick_pomodoro();

                if matches!(self.pomodoro, PomodoroState::Break { .. }) {
                    self.mood = LeoMood::Idle;
                    self.away_seconds = 0;
                    return alert_task;
                }

                if let Some((cat, _)) = self.current_detected_category() {
                    self.away_seconds = 0;
                    self.last_focus_cat = Some(cat);
                    self.record_focus_second(cat);
                    self.seconds_since_tip += 1;

                    if !matches!(self.mood, LeoMood::LeoProcrastinating(_)) {
                        self.mood = LeoMood::Focusing(cat);
                        self.seconds_since_slump += 1;

                        if self.active_alert.is_none()
                            && self.seconds_since_slump >= self.next_slump_threshold
                        {
                            self.mood = LeoMood::LeoProcrastinating(cat);
                            let quote = LEO_SLUMP_QUOTES[self.slump_count % LEO_SLUMP_QUOTES.len()];
                            self.slump_count += 1;
                            self.say(quote, 999);
                            sound::play(Sfx::Slump, self.muted);
                        } else if self.active_alert.is_none()
                            && self.seconds_since_tip >= 270
                            && self.speech_bubble.is_none()
                        {
                            self.trigger_thematic_quote();
                        }
                    }
                } else {
                    let kind = WindowKind::from_u8(self.watcher.load(Ordering::Relaxed));
                    match kind {
                        WindowKind::Distraction => self.away_seconds += 3,
                        WindowKind::Neutral => self.away_seconds += 1,
                        _ => {}
                    }

                    let active_pomo =
                        matches!(self.pomodoro, PomodoroState::Focus { paused: false, .. });
                    let effective_cat = self.last_focus_cat.or(if active_pomo {
                        self.saved.active_project().map(|p| p.category)
                    } else {
                        None
                    });

                    if let Some(last_cat) = effective_cat {
                        if self.active_alert.is_none() && self.away_seconds >= 30 {
                            if !matches!(self.mood, LeoMood::UserProcrastinating(_)) {
                                self.mood = LeoMood::UserProcrastinating(last_cat);
                                self.say(last_cat.nudge_back_quote(), 999);
                                sound::play(Sfx::Nudge, self.muted);
                            }
                        } else if self.away_seconds >= 4
                            && matches!(
                                self.mood,
                                LeoMood::Focusing(_) | LeoMood::LeoProcrastinating(_)
                            )
                        {
                            self.mood = LeoMood::Idle;
                        }
                    } else {
                        self.mood = LeoMood::Idle;
                    }
                }
                return alert_task;
            }

            Message::InputTimeChanged(v) => {
                self.input_time = v;
                self.reminder_err = None;
            }

            Message::InputTitleChanged(v) => {
                self.input_title = v;
                self.reminder_err = None;
            }

            Message::AddReminder => {
                let title = self.input_title.trim().to_string();
                if title.is_empty() {
                    self.reminder_err = Some(String::from("Digite o nome do hábito."));
                } else if let Some((hour, minute)) = parse_hhmm(&self.input_time) {
                    self.reminders.push(HabitReminder {
                        hour,
                        minute,
                        title,
                        last_triggered_date: String::new(),
                    });
                    self.reminders.sort_by_key(|r| (r.hour, r.minute));
                    reminders::save_reminders(&self.reminders);
                    self.input_title.clear();
                    self.reminder_err = None;
                    sound::play(Sfx::Pet, self.muted);
                } else {
                    self.reminder_err = Some(String::from("Use horário HH:MM (ex: 14:30)."));
                }
            }

            Message::DeleteReminder(idx) => {
                if idx < self.reminders.len() {
                    self.reminders.remove(idx);
                    reminders::save_reminders(&self.reminders);
                }
            }

            Message::TestReminderNow(idx) => {
                if let Some(r) = self.reminders.get(idx).cloned() {
                    let time_label = r.time_str();
                    return self.fire_alert(r.title, time_label);
                }
            }

            Message::CompleteAlert => {
                if let Some(alert) = self.active_alert.take() {
                    self.pet_ticks_left = 18;
                    self.say(format!("Aí sim! \"{}\" feito! ♥", alert.title), 7);
                    sound::play(Sfx::Celebrate, self.muted);
                }
            }

            Message::SnoozeAlert => {
                if let Some(alert) = self.active_alert.take() {
                    self.snoozed_alert = Some((alert.title, alert.time_label, 5 * 60));
                    self.say("Beleza, te lembro de novo em 5 min! Miau~", 6);
                    sound::play(Sfx::Slump, self.muted);
                }
            }

            Message::StartHide(id) => {
                if self.hiding_step.is_none() && !self.popup_hidden {
                    self.hiding_step = Some((0, id));
                    self.say("Tô aqui no cantinho se precisar! Miau~", 3);
                    sound::play(Sfx::PopOut, self.muted);
                }
            }

            Message::PopBack(id) => {
                self.popup_hidden = false;
                self.appear_step = Some(0);
                self.hiding_step = None;
                self.say("Miau! Voltei pra te acompanhar! ♥", 5);
                sound::play(Sfx::PopIn, self.muted);
                return window::resize(id, self.popup_size());
            }

            Message::ToggleAppPause => {
                self.app_paused = !self.app_paused;
                self.away_seconds = 0;
                if self.app_paused {
                    self.mood = LeoMood::Idle;
                    self.say("App pausado! Descansa tranquilo.", 7);
                    sound::play(Sfx::Slump, self.muted);
                } else {
                    self.say("Voltamos! Tô de olho no foco contigo ♥", 6);
                    sound::play(Sfx::Wake, self.muted);
                }
            }

            Message::PomodoroPlayPause => match self.pomodoro {
                PomodoroState::Off => {
                    let f = self.saved.pomo_focus_mins;
                    self.app_paused = false;
                    self.pomodoro = PomodoroState::Focus {
                        remaining: f * 60,
                        paused: false,
                    };
                    self.away_seconds = 0;
                    let proj = self
                        .saved
                        .active_project()
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| String::from("Foco"));
                    self.say(format!("Bloco de {f}m em \"{proj}\" iniciado!"), 7);
                    sound::play(Sfx::Wake, self.muted);
                }
                PomodoroState::Focus { remaining, paused } => {
                    let next_paused = !paused;
                    self.pomodoro = PomodoroState::Focus {
                        remaining,
                        paused: next_paused,
                    };
                    if next_paused {
                        self.away_seconds = 0;
                        self.say("Pomodoro pausado! O tempo ficou guardado.", 6);
                        sound::play(Sfx::Slump, self.muted);
                    } else {
                        self.app_paused = false;
                        self.say("Pomodoro retomado! Bora continuar!", 6);
                        sound::play(Sfx::Wake, self.muted);
                    }
                }
                PomodoroState::Break { remaining, paused } => {
                    let next_paused = !paused;
                    self.pomodoro = PomodoroState::Break {
                        remaining,
                        paused: next_paused,
                    };
                    self.say(
                        if next_paused {
                            "Pausa congelada!"
                        } else {
                            "Pausa retomada!"
                        },
                        5,
                    );
                }
            },

            Message::PomodoroReset => {
                self.pomodoro = PomodoroState::Off;
                self.say("Pomodoro zerado!", 5);
            }

            Message::AdjustFocusMins(delta) => {
                let next = (self.saved.pomo_focus_mins as i64 + delta).clamp(5, 90) as u64;
                self.saved.pomo_focus_mins = next;
                storage::save(&self.saved);
            }

            Message::AdjustBreakMins(delta) => {
                let next = (self.saved.pomo_break_mins as i64 + delta).clamp(1, 30) as u64;
                self.saved.pomo_break_mins = next;
                storage::save(&self.saved);
            }

            Message::ApplyPreset(focus_m, break_m) => {
                self.saved.pomo_focus_mins = focus_m;
                self.saved.pomo_break_mins = break_m;
                storage::save(&self.saved);
                sound::play(Sfx::Pet, self.muted);
            }

            Message::SayThematicQuote => {
                self.trigger_thematic_quote();
                sound::play(Sfx::Pet, self.muted);
            }

            Message::PetLeo => {
                if self.saved.is_dead() {
                    self.say("Daijiro morreu de fome... Clique em Reviver na Central!", 6);
                    return Task::none();
                }
                if let Some(alert) = &self.active_alert {
                    if alert.anger_level() >= 1 {
                        self.say(format!("Não adianta carinho agora! Faz: {}!!", alert.title), 6);
                        sound::play(Sfx::Angry, self.muted);
                        return Task::none();
                    }
                }
                if let LeoMood::LeoProcrastinating(cat) = self.mood {
                    self.wake_leo_up(cat);
                } else {
                    self.pet_ticks_left = 16;
                    self.seconds_since_slump = self.seconds_since_slump.saturating_sub(30);
                    let quote = LEO_PET_QUOTES[self.pet_count % LEO_PET_QUOTES.len()];
                    self.pet_count += 1;
                    self.say(quote, 4);
                    sound::play(Sfx::Pet, self.muted);
                }
            }

            Message::ToggleMute => {
                self.muted = !self.muted;
                if !self.muted {
                    sound::play(Sfx::Pet, false);
                }
            }

            Message::DragPopup(id) => {
                return window::drag(id);
            }

            Message::NudgeLeo => {
                if let LeoMood::LeoProcrastinating(cat) = self.mood {
                    self.wake_leo_up(cat);
                }
            }

            Message::UserReturned => {
                self.away_seconds = 0;
                self.last_focus_cat = None;
                self.mood = LeoMood::Idle;
                self.say("Beleza! Me avisa quando voltar.", 5);
            }

            Message::CycleManualMode => {
                self.manual_override = match self.manual_override {
                    None => Some(FocusCategory::Writing),
                    Some(FocusCategory::Writing) => Some(FocusCategory::Reading),
                    Some(FocusCategory::Reading) => Some(FocusCategory::Study),
                    Some(FocusCategory::Study) => None,
                };
                self.away_seconds = 0;
                self.seconds_since_slump = 0;
                match self.manual_override {
                    Some(cat) => {
                        self.last_focus_cat = Some(cat);
                        self.mood = LeoMood::Focusing(cat);
                        self.say(format!("Modo manual: {}", cat.active_label()), 5);
                    }
                    None => {
                        self.mood = LeoMood::Idle;
                        self.say("Voltando pro modo automático!", 5);
                    }
                }
            }

            Message::Quit => {
                storage::save(&self.saved);
                reminders::save_reminders(&self.reminders);
                release_lock();
                std::process::exit(0);
            }

        }
        Task::none()
    }

    fn current_grid(&self, for_popup: bool) -> &'static [&'static str; 32] {
        if self.saved.is_dead() {
            return &sprites::GHOST[self.anim_tick % sprites::GHOST.len()];
        }
        if for_popup {
            if let Some((step, _)) = self.hiding_step {
                return &sprites::HIDING[step.min(sprites::HIDING.len() - 1)];
            }
            if let Some(step) = self.appear_step {
                return &sprites::APPEARING[step.min(sprites::APPEARING.len() - 1)];
            }
            if self.popup_hidden {
                return &sprites::PEEKING[self.anim_tick % sprites::PEEKING.len()];
            }
        }
        if let Some(alert) = &self.active_alert {
            if alert.anger_level() >= 1 {
                return &sprites::ANGRY[self.anim_tick % sprites::ANGRY.len()];
            }
        }
        if self.eat_ticks_left > 0 {
            return &sprites::EATING[self.anim_tick % sprites::EATING.len()];
        }
        if self.pet_ticks_left > 0 {
            return &sprites::PETTING[self.anim_tick % sprites::PETTING.len()];
        }
        let frames = match self.mood {
            LeoMood::Idle => sprites::IDLE,
            LeoMood::Focusing(FocusCategory::Writing)
            | LeoMood::UserProcrastinating(FocusCategory::Writing) => sprites::WRITING,
            LeoMood::Focusing(FocusCategory::Reading)
            | LeoMood::UserProcrastinating(FocusCategory::Reading) => sprites::PHYSICS,
            LeoMood::Focusing(FocusCategory::Study)
            | LeoMood::UserProcrastinating(FocusCategory::Study) => sprites::OTHER_STUDY,
            LeoMood::LeoProcrastinating(_) => sprites::PROCRASTINATING,
        };
        &frames[self.anim_tick % frames.len()]
    }

    fn view(&self, id: iced::window::Id) -> Element<'_, Message> {
        if self.hub_window_id == Some(id) {
            self.view_hub()
        } else if self.popup_window_id == Some(id) {
            self.view_popup(id)
        } else {
            Space::new().into()
        }
    }

    fn view_hub(&self) -> Element<'_, Message> {
        let ink_light = Color::from_rgb(0.91, 0.90, 0.87);
        let ink_muted = Color::from_rgb(0.68, 0.67, 0.64);
        let bg = Color::from_rgb(0.11, 0.12, 0.14);

        let popup_on = self.popup_wanted || self.popup_window_id.is_some();
        let top_bar = row![
            text("Daijiro Desk").size(16).color(ink_light),
            Space::new().width(Length::Fill),
            container(
                text(format!("{} $", self.saved.coins))
                    .size(12)
                    .color(ink_light)
            )
            .padding([4, 9])
            .style(panel_box_style),
            button(
                text(if popup_on {
                    "Desativar Pop-up"
                } else {
                    "Ativar Pop-up"
                })
                .size(11)
            )
            .padding([5, 10])
            .style(if popup_on {
                mono_accent_button_style
            } else {
                mono_button_style
            })
            .on_press(Message::TogglePopup),
            button(text(if self.muted { "×♪" } else { "♪" }).size(11))
                .padding([5, 7])
                .style(mono_button_style)
                .on_press(Message::ToggleMute),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .width(Length::Fill);

        let nav_btn = |label: &'static str, tab: HubTab| {
            button(text(label).size(12))
                .padding([5, 10])
                .style(if self.hub_tab == tab {
                    mono_accent_button_style
                } else {
                    mono_button_style
                })
                .on_press(Message::SelectHubTab(tab))
        };

        let nav = row![
            nav_btn("Daijiro", HubTab::Home),
            nav_btn("Pomodoro", HubTab::Pomodoro),
            nav_btn("Métricas", HubTab::Metrics),
            nav_btn("Lojinha", HubTab::Shop),
            nav_btn("Lembretes", HubTab::Reminders),
            nav_btn("Config & Backup", HubTab::Config),
        ]
        .spacing(5);

        let body: Element<'_, Message> = match self.hub_tab {
            HubTab::Home => {
                let sprite = container(
                    canvas::Canvas::new(SpriteCanvas {
                        grid: self.current_grid(false),
                    })
                    .width(156)
                    .height(156),
                )
                .padding(4)
                .style(|_theme| container::Style {
                    background: Some(sprites::STAGE_BG.into()),
                    border: Border {
                        radius: 12.0.into(),
                        width: 1.5,
                        color: Color::from_rgb(0.22, 0.23, 0.26),
                    },
                    ..Default::default()
                });

                let hp_bar = status_bar("Vida (HP)", self.saved.hp, ink_light, ink_muted);
                let hunger_bar = status_bar("Fome", self.saved.hunger, ink_light, ink_muted);

                let right_col: Element<'_, Message> = if self.saved.is_dead() {
                    column![
                        text("Daijiro morreu de fome...").size(15).color(ink_light),
                        text("Como punição, as moedas guardadas são zeradas ao reviver. Conclua Pomodoros e metas diárias para comprar comida!")
                            .size(11)
                            .color(ink_muted),
                        button(text("Reviver Daijiro (zerar moedas)").size(12))
                            .padding([7, 12])
                            .style(mono_accent_button_style)
                            .on_press(Message::ReviveLeo),
                    ]
                    .spacing(10)
                    .into()
                } else {
                    let bag_row = |item: FoodItem, count: u32| {
                        row![
                            text(format!("{} (x{count})", item.name()))
                                .size(11)
                                .color(ink_light)
                                .width(Length::Fill),
                            button(text("Dar").size(11))
                                .padding([2, 10])
                                .style(if count > 0 {
                                    mono_accent_button_style
                                } else {
                                    mono_button_style
                                })
                                .on_press(Message::FeedFood(item)),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center)
                    };

                    column![
                        hp_bar,
                        hunger_bar,
                        container(
                            column![
                                text("Mochila de Comidas").size(11).color(ink_muted),
                                bag_row(FoodItem::Snack, self.saved.inv_snack),
                                bag_row(FoodItem::Fish, self.saved.inv_fish),
                                bag_row(FoodItem::Salmon, self.saved.inv_salmon),
                                bag_row(FoodItem::Coffee, self.saved.inv_coffee),
                            ]
                            .spacing(5)
                        )
                        .padding(10)
                        .width(Length::Fill)
                        .style(panel_box_style),
                    ]
                    .spacing(10)
                    .into()
                };

                let hero = row![
                    mouse_area(sprite)
                        .on_press(Message::PetLeo)
                        .interaction(mouse::Interaction::Pointer),
                    container(right_col).width(Length::Fill),
                ]
                .spacing(16)
                .align_y(Alignment::Center);

                let mut chat_col = column![
                    row![
                        text(format!("Conversar com o Daijiro  ({})", self.ai_config.backend.name()))
                            .size(11)
                            .color(ink_muted),
                        Space::new().width(Length::Fill),
                        button(text("Como fui hoje?").size(10))
                            .padding([2, 7])
                            .style(mono_button_style)
                            .on_press(Message::QuickChat("como fui hoje?")),
                        button(text("Me motiva!").size(10))
                            .padding([2, 7])
                            .style(mono_button_style)
                            .on_press(Message::QuickChat("me motiva")),
                        button(text("Física").size(10))
                            .padding([2, 7])
                            .style(mono_button_style)
                            .on_press(Message::QuickChat("curiosidade de física")),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .width(Length::Fill),
                ]
                .spacing(5);

                for (who, msg) in self.chat_history.iter().rev().take(3).rev() {
                    let color = if who == "Daijiro" { ink_light } else { ink_muted };
                    chat_col = chat_col.push(text(format!("{who}: {msg}")).size(11).color(color));
                }

                if self.chat_waiting {
                    chat_col = chat_col.push(text("Daijiro está pensando...").size(11).color(ink_muted));
                } else if let Some(err) = &self.chat_error {
                    chat_col = chat_col.push(
                        text(format!("Aviso API: {err}")).size(10).color(ink_muted),
                    );
                }

                chat_col = chat_col.push(
                    row![
                        text_input("Fale algo pro Daijiro...", &self.chat_input)
                            .on_input(Message::ChatInputChanged)
                            .on_submit(Message::SendChat)
                            .size(11)
                            .padding(5)
                            .width(Length::Fill),
                        button(text("Enviar").size(11))
                            .padding([5, 10])
                            .style(mono_accent_button_style)
                            .on_press(Message::SendChat),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                );

                let chat_box = container(chat_col)
                    .padding(10)
                    .width(Length::Fill)
                    .style(panel_box_style);

                column![hero, chat_box].spacing(12).into()
            }

            HubTab::Pomodoro => {
                let active_proj = self
                    .saved
                    .active_project()
                    .map(|p| format!("{} [{}]", p.name, p.category.name()))
                    .unwrap_or_else(|| String::from("Sem projeto"));

                let timer_str = match self.pomodoro {
                    PomodoroState::Off => format!("{:02}:00", self.saved.pomo_focus_mins),
                    PomodoroState::Focus { remaining, paused } => {
                        let tag = if paused { " (Pausado)" } else { "" };
                        format!("Foco {:02}:{:02}{tag}", remaining / 60, remaining % 60)
                    }
                    PomodoroState::Break { remaining, paused } => {
                        let tag = if paused { " (Pausado)" } else { "" };
                        format!("Pausa {:02}:{:02}{tag}", remaining / 60, remaining % 60)
                    }
                };

                let (play_label, is_active) = match self.pomodoro {
                    PomodoroState::Off => ("Iniciar Pomodoro", false),
                    PomodoroState::Focus { paused: false, .. }
                    | PomodoroState::Break { paused: false, .. } => ("Pausar", true),
                    PomodoroState::Focus { paused: true, .. }
                    | PomodoroState::Break { paused: true, .. } => ("Retomar", true),
                };

                let timer_card = container(
                    column![
                        text(format!("Projeto atual: {active_proj}"))
                            .size(12)
                            .color(ink_muted),
                        text(timer_str).size(26).color(ink_light),
                        row![
                            button(text(play_label).size(12))
                                .padding([6, 14])
                                .style(mono_accent_button_style)
                                .on_press(Message::PomodoroPlayPause),
                            button(text("Zerar ↺").size(12))
                                .padding([6, 10])
                                .style(mono_button_style)
                                .on_press(Message::PomodoroReset),
                            Space::new().width(Length::Fill),
                            text("Foco:").size(11).color(ink_muted),
                            button(text("-").size(11))
                                .padding([2, 7])
                                .style(mono_button_style)
                                .on_press(Message::AdjustFocusMins(-5)),
                            text(format!("{}m", self.saved.pomo_focus_mins))
                                .size(11)
                                .color(ink_light),
                            button(text("+").size(11))
                                .padding([2, 7])
                                .style(mono_button_style)
                                .on_press(Message::AdjustFocusMins(5)),
                            text("Pausa:").size(11).color(ink_muted),
                            button(text("-").size(11))
                                .padding([2, 7])
                                .style(mono_button_style)
                                .on_press(Message::AdjustBreakMins(-1)),
                            text(format!("{}m", self.saved.pomo_break_mins))
                                .size(11)
                                .color(ink_light),
                            button(text("+").size(11))
                                .padding([2, 7])
                                .style(mono_button_style)
                                .on_press(Message::AdjustBreakMins(1)),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                        row![
                            text("Presets:").size(10).color(ink_muted),
                            button(text("25/5").size(10))
                                .padding([2, 7])
                                .style(mono_button_style)
                                .on_press(Message::ApplyPreset(25, 5)),
                            button(text("50/10").size(10))
                                .padding([2, 7])
                                .style(mono_button_style)
                                .on_press(Message::ApplyPreset(50, 10)),
                            button(text("15/3").size(10))
                                .padding([2, 7])
                                .style(mono_button_style)
                                .on_press(Message::ApplyPreset(15, 3)),
                            Space::new().width(Length::Fill),
                            text(if is_active {
                                "Contando no projeto selecionado"
                            } else {
                                "1 bloco = +10$ (ou +20$ se ≥45m)"
                            })
                            .size(10)
                            .color(ink_muted),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    ]
                    .spacing(8),
                )
                .padding(12)
                .width(Length::Fill)
                .style(panel_box_style);

                // Seletor + criador de projetos
                let mut proj_list = column![
                    text("Projetos (clique para escolher no Pomodoro)")
                        .size(11)
                        .color(ink_muted),
                    row![
                        button(text(self.input_project_cat.name()).size(11))
                            .padding([5, 9])
                            .style(mono_button_style)
                            .on_press(Message::CycleNewProjectCategory),
                        text_input("Novo projeto (ex: Artigo de Física)", &self.input_project_name)
                            .on_input(Message::InputProjectNameChanged)
                            .on_submit(Message::AddProject)
                            .size(11)
                            .padding(5)
                            .width(Length::Fill),
                        button(text("+ Adicionar").size(11))
                            .padding([5, 10])
                            .style(mono_accent_button_style)
                            .on_press(Message::AddProject),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                ]
                .spacing(6);

                for (idx, p) in self.saved.projects.iter().take(6).enumerate() {
                    let selected = idx == self.saved.selected_project;
                    proj_list = proj_list.push(
                        row![
                            button(
                                text(format!(
                                    "{} {}  [{}]",
                                    if selected { "●" } else { "○" },
                                    p.name,
                                    p.category.name()
                                ))
                                .size(11)
                            )
                            .padding([4, 9])
                            .width(Length::Fill)
                            .style(if selected {
                                mono_accent_button_style
                            } else {
                                mono_button_style
                            })
                            .on_press(Message::SelectProject(idx)),
                            button(text("×").size(11))
                                .padding([4, 8])
                                .style(mono_button_style)
                                .on_press(Message::DeleteProject(idx)),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    );
                }

                let proj_box = container(proj_list)
                    .padding(10)
                    .width(Length::Fill)
                    .style(panel_box_style);

                column![timer_card, proj_box].spacing(10).into()
            }

            HubTab::Metrics => {
                let (day, week, month, year) = self.saved.compute_metrics();
                let today_mins = day.total() / 60;

                let metrics_header = row![
                    text("Foco (Escrita, Leitura e Estudo)")
                        .size(12)
                        .color(ink_muted),
                    Space::new().width(Length::Fill),
                    button(
                        text(if self.show_month_year {
                            "Mostrar só Dia/Semana"
                        } else {
                            "Ver Mês e Ano"
                        })
                        .size(10)
                    )
                    .padding([3, 8])
                    .style(mono_button_style)
                    .on_press(Message::ToggleMonthYear),
                ]
                .align_y(Alignment::Center)
                .width(Length::Fill);

                let table_row = |label: &'static str, d: u64, w: u64, m: u64, y: u64| {
                    let mut r = row![
                        text(label).size(12).color(ink_light).width(Length::FillPortion(3)),
                        text(format_duration(d))
                            .size(11)
                            .color(ink_light)
                            .width(Length::FillPortion(2)),
                        text(format_duration(w))
                            .size(11)
                            .color(ink_muted)
                            .width(Length::FillPortion(2)),
                    ]
                    .spacing(6);
                    if self.show_month_year {
                        r = r
                            .push(
                                text(format_duration(m))
                                    .size(11)
                                    .color(ink_muted)
                                    .width(Length::FillPortion(2)),
                            )
                            .push(
                                text(format_duration(y))
                                    .size(11)
                                    .color(ink_muted)
                                    .width(Length::FillPortion(2)),
                            );
                    }
                    r.width(Length::Fill)
                };

                let mut col_head = row![
                    text("Área").size(10).color(ink_muted).width(Length::FillPortion(3)),
                    text("Hoje").size(10).color(ink_muted).width(Length::FillPortion(2)),
                    text("Semana").size(10).color(ink_muted).width(Length::FillPortion(2)),
                ]
                .spacing(6);
                if self.show_month_year {
                    col_head = col_head
                        .push(text("Mês").size(10).color(ink_muted).width(Length::FillPortion(2)))
                        .push(text("Ano").size(10).color(ink_muted).width(Length::FillPortion(2)));
                }

                let metrics_box = container(
                    column![
                        metrics_header,
                        col_head.width(Length::Fill),
                        table_row(
                            "Escrita",
                            day.writing_secs,
                            week.writing_secs,
                            month.writing_secs,
                            year.writing_secs
                        ),
                        table_row(
                            "Leitura",
                            day.reading_secs,
                            week.reading_secs,
                            month.reading_secs,
                            year.reading_secs
                        ),
                        table_row(
                            "Estudo",
                            day.study_secs,
                            week.study_secs,
                            month.study_secs,
                            year.study_secs
                        ),
                        table_row("Total", day.total(), week.total(), month.total(), year.total()),
                    ]
                    .spacing(6),
                )
                .padding(10)
                .width(Length::Fill)
                .style(panel_box_style);

                // Metas diárias de moedas
                let goal_row = |label: &'static str, target: u64, reward: u32, bit: u8| {
                    let done = (self.saved.claimed_goals_mask & bit) != 0;
                    let status = if done {
                        format!("Concluída (+{reward}$)")
                    } else {
                        format!("{}/{}m (+{reward}$)", today_mins.min(target), target)
                    };
                    row![
                        text(label).size(11).color(ink_light),
                        Space::new().width(Length::Fill),
                        text(status)
                            .size(11)
                            .color(if done { ink_light } else { ink_muted }),
                    ]
                    .width(Length::Fill)
                };

                let goals_box = container(
                    column![
                        text(format!(
                            "Metas Diárias de Moedas  •  Pomodoros hoje: {}",
                            self.saved.today_pomos
                        ))
                        .size(11)
                        .color(ink_muted),
                        goal_row("Focar 1 hora hoje", 60, 30, 1),
                        goal_row("Focar 2 horas hoje", 120, 75, 2),
                        goal_row("Focar 4 horas hoje", 240, 160, 4),
                    ]
                    .spacing(5),
                )
                .padding(10)
                .width(Length::Fill)
                .style(panel_box_style);

                // Top projetos na semana
                let mut proj_col =
                    column![text("Projetos na semana (7 dias)").size(11).color(ink_muted)]
                        .spacing(4);
                let top_projs = self.saved.project_breakdown_week();
                if top_projs.is_empty() {
                    proj_col = proj_col.push(
                        text("Comece um Pomodoro ou abra seus apps para registrar tempo!")
                            .size(11)
                            .color(ink_muted),
                    );
                } else {
                    for (name, cat, secs) in top_projs.into_iter().take(4) {
                        proj_col = proj_col.push(
                            row![
                                text(format!("{name} [{}]", cat.name()))
                                    .size(11)
                                    .color(ink_light),
                                Space::new().width(Length::Fill),
                                text(format_duration(secs)).size(11).color(ink_muted),
                            ]
                            .width(Length::Fill),
                        );
                    }
                }
                let proj_box = container(proj_col)
                    .padding(10)
                    .width(Length::Fill)
                    .style(panel_box_style);

                column![metrics_box, goals_box, proj_box].spacing(10).into()
            }

            HubTab::Shop => {
                let shop_item = |item: FoodItem, owned: u32| {
                    let can_buy = self.saved.coins >= item.price();
                    container(
                        row![
                            column![
                                text(format!("{}  (na mochila: {owned})", item.name()))
                                    .size(13)
                                    .color(ink_light),
                                text(item.effect_desc()).size(11).color(ink_muted),
                            ]
                            .spacing(2)
                            .width(Length::Fill),
                            button(text(format!("Comprar ({}$)", item.price())).size(11))
                                .padding([5, 12])
                                .style(if can_buy {
                                    mono_accent_button_style
                                } else {
                                    mono_button_style
                                })
                                .on_press(Message::BuyFood(item)),
                        ]
                        .spacing(10)
                        .align_y(Alignment::Center),
                    )
                    .padding(10)
                    .width(Length::Fill)
                    .style(panel_box_style)
                };

                column![
                    text("Lojinha de Comidas do Daijiro").size(12).color(ink_muted),
                    shop_item(FoodItem::Snack, self.saved.inv_snack),
                    shop_item(FoodItem::Fish, self.saved.inv_fish),
                    shop_item(FoodItem::Salmon, self.saved.inv_salmon),
                    shop_item(FoodItem::Coffee, self.saved.inv_coffee),
                ]
                .spacing(8)
                .into()
            }

            HubTab::Reminders => {
                let mut add_col = column![
                    text("Novo lembrete diário de hábito").size(12).color(ink_muted),
                    row![
                        text_input("HH:MM", &self.input_time)
                            .on_input(Message::InputTimeChanged)
                            .size(12)
                            .padding(6)
                            .width(70),
                        text_input("Ex: Beber água ou revisar Física", &self.input_title)
                            .on_input(Message::InputTitleChanged)
                            .on_submit(Message::AddReminder)
                            .size(12)
                            .padding(6)
                            .width(Length::Fill),
                        button(text("Adicionar").size(12))
                            .padding([6, 12])
                            .style(mono_accent_button_style)
                            .on_press(Message::AddReminder),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                ]
                .spacing(6);

                if let Some(err) = &self.reminder_err {
                    add_col = add_col.push(text(err).size(11).color(ink_light));
                }

                let add_box = container(add_col)
                    .padding(10)
                    .width(Length::Fill)
                    .style(panel_box_style);

                let mut list_col = column![text("Hábitos agendados (▶ dispara teste)")
                    .size(11)
                    .color(ink_muted)]
                .spacing(6);

                if self.reminders.is_empty() {
                    list_col = list_col.push(text("Nenhum lembrete cadastrado.").size(12).color(ink_muted));
                } else {
                    for (idx, r) in self.reminders.iter().take(7).enumerate() {
                        list_col = list_col.push(
                            row![
                                text(r.time_str()).size(12).color(ink_light),
                                text(&r.title).size(12).color(ink_muted).width(Length::Fill),
                                button(text("▶").size(11))
                                    .padding([2, 8])
                                    .style(mono_button_style)
                                    .on_press(Message::TestReminderNow(idx)),
                                button(text("×").size(11))
                                    .padding([2, 8])
                                    .style(mono_button_style)
                                    .on_press(Message::DeleteReminder(idx)),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center)
                            .width(Length::Fill),
                        );
                    }
                }

                let list_box = container(list_col)
                    .padding(10)
                    .width(Length::Fill)
                    .style(panel_box_style);

                column![add_box, list_box].spacing(10).into()
            }

            HubTab::Config => {
                let b_count = backup::count_backups();
                let mut backup_col = column![
                    text(format!("Ambiente / Detector ativo: {}", self.detector_label))
                        .size(11)
                        .color(ink_light),
                    text(format!(
                        "Backup Local ({b_count} arquivo(s) salvos • backup diário automático ativo)"
                    ))
                    .size(12)
                    .color(ink_muted),
                    text("Seus dados ficam em ~/.local/share/daijiro-desk/ e backups manuais vão para ~/Documentos/daijiro-backups/.")
                        .size(10)
                        .color(ink_muted),
                    row![
                        button(text("Exportar Backup (.tar.gz)").size(11))
                            .padding([6, 12])
                            .style(mono_accent_button_style)
                            .on_press(Message::ExportBackup),
                        button(text("Restaurar Último Backup").size(11))
                            .padding([6, 12])
                            .style(mono_button_style)
                            .on_press(Message::RestoreBackup),
                    ]
                    .spacing(8),
                ]
                .spacing(7);

                if let Some(st) = &self.backup_status {
                    backup_col = backup_col.push(text(st).size(11).color(ink_light));
                }

                let backup_box = container(backup_col)
                    .padding(10)
                    .width(Length::Fill)
                    .style(panel_box_style);

                let mut ai_col = column![
                    row![
                        text("Cérebro do Daijiro (IA Híbrida)").size(12).color(ink_muted),
                        Space::new().width(Length::Fill),
                        button(text(format!("Modo: {}", self.ai_config.backend.name())).size(11))
                            .padding([4, 10])
                            .style(mono_accent_button_style)
                            .on_press(Message::CycleAiBackend),
                    ]
                    .align_y(Alignment::Center)
                    .width(Length::Fill),
                    text("Padrão: Local (Rust) — 0 MB extra e instantâneo. Se escolher Ollama ou Gemini API, o modo local entra como fallback offline.")
                        .size(10)
                        .color(ink_muted),
                ]
                .spacing(7);

                match self.ai_config.backend {
                    AiBackend::Local => {}
                    AiBackend::Ollama => {
                        ai_col = ai_col
                            .push(
                                row![
                                    text("URL:").size(11).color(ink_light).width(55),
                                    text_input("http://localhost:11434", &self.ai_config.ollama_url)
                                        .on_input(Message::OllamaUrlChanged)
                                        .size(11)
                                        .padding(5)
                                        .width(Length::Fill),
                                ]
                                .spacing(6)
                                .align_y(Alignment::Center),
                            )
                            .push(
                                row![
                                    text("Modelo:").size(11).color(ink_light).width(55),
                                    text_input("gemma3:1b", &self.ai_config.ollama_model)
                                        .on_input(Message::OllamaModelChanged)
                                        .size(11)
                                        .padding(5)
                                        .width(Length::Fill),
                                ]
                                .spacing(6)
                                .align_y(Alignment::Center),
                            );
                    }
                    AiBackend::GeminiApi => {
                        ai_col = ai_col
                            .push(
                                row![
                                    text("API Key:").size(11).color(ink_light).width(55),
                                    text_input("Cole sua Gemini API Key", &self.ai_config.gemini_api_key)
                                        .on_input(Message::GeminiKeyChanged)
                                        .secure(true)
                                        .size(11)
                                        .padding(5)
                                        .width(Length::Fill),
                                    button(text("Colar").size(11))
                                        .padding([5, 9])
                                        .style(mono_button_style)
                                        .on_press(Message::PasteGeminiKey),
                                ]
                                .spacing(6)
                                .align_y(Alignment::Center),
                            )
                            .push(
                                row![
                                    text("Modelo:").size(11).color(ink_light).width(55),
                                    text_input("gemini-3.5-flash-lite", &self.ai_config.gemini_model)
                                        .on_input(Message::GeminiModelChanged)
                                        .size(11)
                                        .padding(5)
                                        .width(Length::Fill),
                                ]
                                .spacing(6)
                                .align_y(Alignment::Center),
                            );
                    }
                }

                ai_col = ai_col.push(
                    button(text("Salvar Configuração").size(11))
                        .padding([5, 12])
                        .style(mono_accent_button_style)
                        .on_press(Message::SaveAiConfig),
                );

                let ai_box = container(ai_col)
                    .padding(10)
                    .width(Length::Fill)
                    .style(panel_box_style);

                column![backup_box, ai_box].spacing(10).into()
            }
        };

        container(column![top_bar, nav, body].spacing(12))
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(16)
            .style(move |_theme| container::Style {
                background: Some(bg.into()),
                ..Default::default()
            })
            .into()
    }

    fn view_popup(&self, id: iced::window::Id) -> Element<'_, Message> {
        let ink_light = Color::from_rgb(0.90, 0.89, 0.86);
        let ink_muted = Color::from_rgb(0.70, 0.69, 0.66);
        let card_bg = Color::from_rgba(0.13, 0.14, 0.16, 0.94);

        let is_angry = self
            .active_alert
            .as_ref()
            .is_some_and(|a| a.anger_level() >= 1);

        let border_color = if is_angry || self.saved.is_dead() {
            Color::from_rgb(0.95, 0.94, 0.90)
        } else {
            match self.mood {
                LeoMood::LeoProcrastinating(_) | LeoMood::UserProcrastinating(_) => {
                    Color::from_rgba(0.90, 0.89, 0.86, 0.80)
                }
                LeoMood::Focusing(_) => Color::from_rgba(0.82, 0.81, 0.77, 0.45),
                LeoMood::Idle => Color::from_rgba(0.65, 0.64, 0.61, 0.28),
            }
        };

        if self.popup_hidden {
            let peek_canvas = container(
                canvas::Canvas::new(SpriteCanvas {
                    grid: self.current_grid(true),
                })
                .width(52)
                .height(48),
            )
            .padding(2)
            .style(move |_theme| container::Style {
                background: Some(sprites::STAGE_BG.into()),
                border: Border {
                    radius: 12.0.into(),
                    width: 2.0,
                    color: border_color,
                },
                ..Default::default()
            });

            let clickable_peek = mouse_area(peek_canvas)
                .on_press(Message::PopBack(id))
                .interaction(mouse::Interaction::Pointer);

            return container(clickable_peek)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .padding(6)
                .into();
        }

        let status_text = if self.saved.is_dead() {
            "Daijiro morreu de fome..."
        } else if let Some(alert) = &self.active_alert {
            match alert.anger_level() {
                0 => "Lembrete pendente!",
                1 => "Daijiro está impaciente...",
                _ => "Daijiro ficou BRAVO! 💢",
            }
        } else if self.app_paused {
            "App pausado"
        } else if self.eat_ticks_left > 0 {
            "Comendo ><>"
        } else if self.pet_ticks_left > 0 {
            "Ronronando ♥"
        } else if matches!(self.pomodoro, PomodoroState::Break { .. }) {
            "Pausa: bebe água!"
        } else {
            match self.mood {
                LeoMood::Idle => "De boa na mesinha",
                LeoMood::Focusing(c) => c.active_label(),
                LeoMood::LeoProcrastinating(_) => "Daijiro procrastinando...",
                LeoMood::UserProcrastinating(_) => "Ei, volta pro foco!",
            }
        };

        let header_title = match self.pomodoro {
            PomodoroState::Off => format!(
                "♥{} F{} • {}$",
                self.saved.hp, self.saved.hunger, self.saved.coins
            ),
            PomodoroState::Focus { remaining, paused } => {
                let tag = if paused { "||" } else { "Foco" };
                format!("{tag} {:02}:{:02}", remaining / 60, remaining % 60)
            }
            PomodoroState::Break { remaining, paused } => {
                let tag = if paused { "||" } else { "Desc" };
                format!("{tag} {:02}:{:02}", remaining / 60, remaining % 60)
            }
        };

        let pause_icon = if self.app_paused { "▶" } else { "||" };
        let header = row![
            text(header_title).size(11).color(ink_light),
            Space::new().width(Length::Fill),
            button(text("Central").size(10))
                .padding([1, 5])
                .style(mono_accent_button_style)
                .on_press(Message::OpenHub),
            button(text(pause_icon).size(10))
                .padding([1, 4])
                .style(if self.app_paused {
                    mono_accent_button_style
                } else {
                    mono_button_style
                })
                .on_press(Message::ToggleAppPause),
            mouse_area(
                container(text("✥").size(11).color(ink_light))
                    .padding([1, 5])
                    .style(panel_box_style),
            )
            .on_press(Message::DragPopup(id))
            .interaction(mouse::Interaction::Grab),
            button(text("v").size(11))
                .padding([1, 4])
                .style(mono_button_style)
                .on_press(Message::StartHide(id)),
            button(text("×").size(11))
                .padding([1, 4])
                .style(mono_button_style)
                .on_press(Message::ClosePopup),
        ]
        .spacing(2)
        .align_y(Alignment::Center)
        .width(Length::Fill);

        let mut content = column![header].spacing(6).align_x(Alignment::Center);

        if let Some((msg, _)) = &self.speech_bubble {
            let bubble = container(text(msg).size(11).color(ink_light))
                .padding([5, 8])
                .width(Length::Fill)
                .style(move |_theme| container::Style {
                    background: Some(Color::from_rgba(0.20, 0.21, 0.24, 0.96).into()),
                    border: Border {
                        radius: 10.0.into(),
                        width: if is_angry { 1.5 } else { 1.0 },
                        color: if is_angry {
                            Color::from_rgb(0.94, 0.93, 0.89)
                        } else {
                            Color::from_rgba(0.78, 0.77, 0.73, 0.30)
                        },
                    },
                    ..Default::default()
                });
            content = content.push(bubble);
        }

        let sprite_box = container(
            canvas::Canvas::new(SpriteCanvas {
                grid: self.current_grid(true),
            })
            .width(128)
            .height(128),
        )
        .padding(3)
        .style(|_theme| container::Style {
            background: Some(sprites::STAGE_BG.into()),
            border: Border {
                radius: 10.0.into(),
                width: 1.5,
                color: Color::from_rgb(0.20, 0.21, 0.24),
            },
            ..Default::default()
        });

        let clickable_leo = mouse_area(sprite_box)
            .on_press(Message::PetLeo)
            .interaction(mouse::Interaction::Pointer);

        content = content
            .push(clickable_leo)
            .push(text(status_text).size(12).color(if is_angry || self.saved.is_dead() {
                ink_light
            } else {
                ink_muted
            }));

        let mode_label = match self.manual_override {
            None => "Auto",
            Some(c) => c.name(),
        };

        let (pomo_btn_label, pomo_active) = match self.pomodoro {
            PomodoroState::Off => (format!("{}m", self.saved.pomo_focus_mins), false),
            PomodoroState::Focus { paused: false, .. }
            | PomodoroState::Break { paused: false, .. } => (String::from("Pausar"), true),
            PomodoroState::Focus { paused: true, .. }
            | PomodoroState::Break { paused: true, .. } => (String::from("Retomar"), true),
        };

        let footer: Element<'_, Message> = if self.saved.is_dead() {
            row![
                button(text("Abrir Central para Reviver").size(11))
                    .padding([4, 10])
                    .style(mono_accent_button_style)
                    .on_press(Message::OpenHub),
            ]
            .into()
        } else if self.active_alert.is_some() {
            row![
                button(text("Feito!").size(11))
                    .padding([4, 10])
                    .style(mono_accent_button_style)
                    .on_press(Message::CompleteAlert),
                button(text("+5m").size(11))
                    .padding([4, 8])
                    .style(mono_button_style)
                    .on_press(Message::SnoozeAlert),
            ]
            .spacing(5)
            .into()
        } else {
            match self.mood {
                LeoMood::LeoProcrastinating(_) => row![
                    button(text("Cutucar!").size(11))
                        .padding([4, 9])
                        .style(mono_accent_button_style)
                        .on_press(Message::NudgeLeo),
                    button(text(format!("><> {}", self.saved.total_food_items())).size(11))
                        .padding([4, 8])
                        .style(mono_button_style)
                        .on_press(Message::QuickFeed),
                ]
                .spacing(5)
                .into(),
                LeoMood::UserProcrastinating(_) => row![
                    button(text("Pausar sessão").size(11))
                        .padding([4, 8])
                        .style(mono_button_style)
                        .on_press(Message::UserReturned),
                ]
                .into(),
                _ => {
                    let mut r = row![
                        button(text(mode_label).size(11))
                            .padding([4, 6])
                            .style(mono_button_style)
                            .on_press(Message::CycleManualMode),
                        button(text(pomo_btn_label).size(11))
                            .padding([4, 6])
                            .style(if pomo_active {
                                mono_accent_button_style
                            } else {
                                mono_button_style
                            })
                            .on_press(Message::PomodoroPlayPause),
                    ]
                    .spacing(4);

                    if pomo_active {
                        r = r.push(
                            button(text("↺").size(11))
                                .padding([4, 6])
                                .style(mono_button_style)
                                .on_press(Message::PomodoroReset),
                        );
                    }

                    r = r
                        .push(
                            button(text(format!("><> {}", self.saved.total_food_items())).size(11))
                                .padding([4, 6])
                                .style(mono_button_style)
                                .on_press(Message::QuickFeed),
                        )
                        .push(
                            button(text("?").size(11))
                                .padding([4, 6])
                                .style(mono_button_style)
                                .on_press(Message::SayThematicQuote),
                        );

                    r.into()
                }
            }
        };

        content = content.push(footer);

        let card = container(content)
            .padding(10)
            .width(Length::Fill)
            .style(move |_theme| container::Style {
                background: Some(card_bg.into()),
                border: Border {
                    radius: 16.0.into(),
                    width: if is_angry || self.saved.is_dead() { 2.0 } else { 1.5 },
                    color: border_color,
                },
                ..Default::default()
            });

        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .padding(10)
            .into()
    }
}

fn status_bar<'a>(
    label: &'static str,
    value: u8,
    ink_light: Color,
    ink_muted: Color,
) -> Element<'a, Message> {
    let filled = (value as usize * 12) / 100;
    let bar_str = format!(
        "[{}{}] {}%",
        "█".repeat(filled),
        "░".repeat(12 - filled),
        value
    );
    row![
        text(label).size(12).color(ink_light),
        Space::new().width(Length::Fill),
        text(bar_str).size(11).color(ink_muted),
    ]
    .width(Length::Fill)
    .into()
}

fn panel_box_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Color::from_rgba(0.16, 0.17, 0.20, 0.96).into()),
        border: Border {
            radius: 10.0.into(),
            width: 1.0,
            color: Color::from_rgba(0.75, 0.74, 0.70, 0.22),
        },
        ..Default::default()
    }
}

fn mono_button_style(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb(0.28, 0.29, 0.33),
        button::Status::Pressed => Color::from_rgb(0.20, 0.21, 0.24),
        _ => Color::from_rgb(0.22, 0.23, 0.27),
    };
    button::Style {
        background: Some(bg.into()),
        text_color: Color::from_rgb(0.90, 0.89, 0.86),
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: Color::from_rgba(0.80, 0.79, 0.75, 0.25),
        },
        ..Default::default()
    }
}

fn mono_accent_button_style(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb(0.90, 0.89, 0.85),
        button::Status::Pressed => Color::from_rgb(0.75, 0.74, 0.70),
        _ => Color::from_rgb(0.83, 0.82, 0.78),
    };
    button::Style {
        background: Some(bg.into()),
        text_color: Color::from_rgb(0.12, 0.13, 0.15),
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: Color::from_rgb(0.94, 0.93, 0.90),
        },
        ..Default::default()
    }
}
