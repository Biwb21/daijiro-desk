mod backup;
mod brain;
mod detector;
mod sound;
mod sprites;
mod storage;

use brain::{AiBackend, AiConfig, ChatReply};
use detector::{FocusCategory, WindowKind};
use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry};
use iced::widget::{Space, button, column, container, mouse_area, row, scrollable, text, text_input};
use iced::window;
use iced::{
    Alignment, Border, Color, Element, Length, Point, Rectangle, Renderer, Size, Subscription, Task,
    Theme, time,
};
use sound::Sfx;
use sprites::SceneDecor;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use storage::{SavedData, format_duration};

const LOCK_PATH: &str = "/tmp/daijiro-desk.lock";
const POPUP_W: f32 = 304.0;
const POPUP_H: f32 = 416.0;
const HUB_W: f32 = 680.0;
const HUB_H: f32 = 590.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HubTab {
    Today,
    Metrics,
    Corner,
    UnblockAi,
    Config,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PomodoroState {
    Off,
    Focus {
        remaining: u64,
        total: u64,
        paused: bool,
        ignition: bool,
    },
    Break {
        remaining: u64,
        total: u64,
        paused: bool,
    },
}

impl PomodoroState {
    fn is_active_focus(self) -> bool {
        matches!(self, PomodoroState::Focus { paused: false, .. })
    }

    fn is_break(self) -> bool {
        matches!(self, PomodoroState::Break { .. })
    }
}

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
            FoodItem::Coffee => "Café Quentinho",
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

    fn disposition_gain(self) -> u8 {
        match self {
            FoodItem::Snack => 15,
            FoodItem::Fish => 25,
            FoodItem::Salmon => 40,
            FoodItem::Coffee => 30,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DecorItem {
    Books,
    Plant,
    Cushion,
    Lamp,
}

impl DecorItem {
    fn name(self) -> &'static str {
        match self {
            DecorItem::Books => "Pilha de livros",
            DecorItem::Plant => "Vasinho de planta",
            DecorItem::Cushion => "Almofada macia",
            DecorItem::Lamp => "Luminária de mesa",
        }
    }

    fn price(self) -> u32 {
        match self {
            DecorItem::Books => 35,
            DecorItem::Plant => 45,
            DecorItem::Cushion => 60,
            DecorItem::Lamp => 85,
        }
    }

    fn desc(self) -> &'static str {
        match self {
            DecorItem::Books => "Livros empilhados no canto esquerdo",
            DecorItem::Plant => "Verdinho sereno na escrivaninha",
            DecorItem::Cushion => "Aconchego extra para o Daijiro",
            DecorItem::Lamp => "Luz suave de mesa (brilha à noite)",
        }
    }
}

fn acquire_single_instance_lock() -> bool {
    if let Ok(pid_str) = fs::read_to_string(LOCK_PATH) {
        let pid = pid_str.trim();
        if !pid.is_empty() && Path::new(&format!("/proc/{pid}")).exists() {
            return false;
        }
    }
    let _ = fs::write(LOCK_PATH, std::process::id().to_string());
    true
}

fn release_lock() {
    let _ = fs::remove_file(LOCK_PATH);
}

fn daijiro_window_icon() -> Option<window::Icon> {
    window::icon::from_rgba(sprites::app_icon_rgba(), 64, 64).ok()
}

pub fn main() -> iced::Result {
    if !acquire_single_instance_lock() {
        return Ok(());
    }

    backup::run_daily_auto_backup();
    sound::init_sfx();

    let result = iced::daemon(DaijiroDesk::new, DaijiroDesk::update, DaijiroDesk::view)
        .title(DaijiroDesk::title)
        .subscription(DaijiroDesk::subscription)
        .style(DaijiroDesk::style)
        .run();

    release_lock();
    result
}

/// Canvas 64x36 da escrivaninha com Daijiro 32x32 + objetos permanentes.
struct DeskSceneCanvas {
    cat_grid: &'static [&'static str; 32],
    decor: SceneDecor,
}

impl<Message> canvas::Program<Message> for DeskSceneCanvas {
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
        sprites::draw_scene_64x36(&mut frame, bounds, self.cat_grid, self.decor);
        vec![frame.into_geometry()]
    }
}

/// Canvas 32x32 compacto usado apenas no botão recolhido "↑ Daijiro".
struct PeekCanvas {
    grid: &'static [&'static str; 32],
}

impl<Message> canvas::Program<Message> for PeekCanvas {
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

struct DaijiroDesk {
    watcher: Arc<AtomicU8>,
    detector_label: &'static str,
    saved: SavedData,

    // Janelas (ambas abrem juntas na inicialização)
    hub_window_id: Option<window::Id>,
    popup_window_id: Option<window::Id>,
    popup_hidden: bool,
    popup_show_anchors: bool,

    // Estado de fluxo, Pomodoro e ciclo diário
    hub_tab: HubTab,
    pomodoro: PomodoroState,
    current_window_kind: WindowKind,
    last_focus_cat: Option<FocusCategory>,
    current_hour: u8,
    night_override_awake: bool,
    show_month_year: bool,

    // Animação & micro-reações
    anim_tick: usize,
    pet_ticks_left: u8,
    eat_ticks_left: u8,
    last_tick_unix: u64,
    seconds_since_save: u64,
    seconds_since_clock_check: u64,
    seconds_since_disp_ease: u64,
    status_toast: Option<(String, u64)>,

    // Módulo opcional discreto de IA (Destrave)
    ai_config: AiConfig,
    ai_show_settings: bool,
    chat_input: String,
    chat_history: Vec<(String, String)>,
    chat_pending: Arc<Mutex<Option<ChatReply>>>,
    chat_waiting: bool,
    chat_last_source: String,
    chat_error: Option<String>,
    quote_seed: usize,

    // Backup status
    backup_status: Option<String>,
}

#[derive(Debug, Clone)]
enum Message {
    PollFast,
    TickAnim,
    TickSecond,
    WindowClosed(window::Id),
    DragPopup,
    FocusOrOpenHub,
    TogglePopupWindow,
    HidePopup,
    ShowPopup,
    TogglePopupAnchors,
    SelectTab(HubTab),

    // Ritual Matinal + 3 Âncoras
    ToggleMorningHabit(usize),
    AnchorChanged(usize, String),
    ToggleAnchorDone(usize),
    DismissMorningCard,
    ReopenMorningCard,

    // Pomodoro (Ignição 15 min + ciclos configuráveis)
    StartIgnition15,
    StartStandardFocus,
    ApplyPomoPreset(u64, u64),
    TogglePomoPause,
    ResetPomodoro,
    AdjustFocusMins(i64),
    AdjustBreakMins(i64),

    // Encerramento Noturno & Interações gentis
    TriggerNightEnd,
    StayAwakeOverride,
    PetDaijiro,
    ToggleMute,
    ToggleMonthYear,

    // Cantinho (Petiscos + Objetos Permanentes do Cenário)
    BuyFood(FoodItem),
    FeedItem(FoodItem),
    QuickFeed,
    BuyDecor(DecorItem),
    ToggleDecorVisible(DecorItem),

    // Configurações & Backups
    HabitLabelChanged(usize, String),
    AdjustNightHour(i8),
    ExportBackupNow,
    RestoreLatestBackup,

    // Módulo opcional discreto de IA (Destrave)
    ToggleAiSettings,
    ChatInputChanged(String),
    SendChat,
    QuickUnblockPrompt(String),
    CycleAiBackend,
    AiUrlChanged(String),
    AiModelChanged(String),
    AiKeyChanged(String),
    PasteAiKey,
    SaveAiConfig,
}

impl DaijiroDesk {
    fn new() -> (Self, Task<Message>) {
        let saved = storage::load();
        let watcher = Arc::new(AtomicU8::new(WindowKind::Neutral as u8));
        detector::spawn_detector_thread(Arc::clone(&watcher));
        let detector_label = detector::backend_name();
        let current_hour = storage::current_local_hour();

        let (hub_id, open_hub) = window::open(window::Settings {
            size: Size::new(HUB_W, HUB_H),
            icon: daijiro_window_icon(),
            ..window::Settings::default()
        });

        let (popup_id, open_popup) = window::open(window::Settings {
            size: Size::new(POPUP_W, POPUP_H),
            decorations: false,
            transparent: true,
            resizable: true,
            level: window::Level::AlwaysOnTop,
            icon: daijiro_window_icon(),
            ..window::Settings::default()
        });
        detector::pin_popup_on_top("Daijiro Pop-up");

        let app = Self {
            watcher,
            detector_label,
            saved,
            hub_window_id: Some(hub_id),
            popup_window_id: Some(popup_id),
            popup_hidden: false,
            popup_show_anchors: false,
            hub_tab: HubTab::Today,
            pomodoro: PomodoroState::Off,
            current_window_kind: WindowKind::Neutral,
            last_focus_cat: None,
            current_hour,
            night_override_awake: false,
            show_month_year: false,
            anim_tick: 0,
            pet_ticks_left: 0,
            eat_ticks_left: 0,
            last_tick_unix: storage::now_unix_secs(),
            seconds_since_save: 0,
            seconds_since_clock_check: 0,
            seconds_since_disp_ease: 0,
            status_toast: None,
            ai_config: brain::load_ai_config(),
            ai_show_settings: false,
            chat_input: String::new(),
            chat_history: vec![(
                String::from("Daijiro"),
                String::from(
                    "Modo destrave pronto. Me diga o que travou e vamos reduzir a um passo de 5 minutos.",
                ),
            )],
            chat_pending: Arc::new(Mutex::new(None)),
            chat_waiting: false,
            chat_last_source: String::from("Local"),
            chat_error: None,
            quote_seed: 0,
            backup_status: None,
        };

        (app, Task::batch([open_hub.discard(), open_popup.discard()]))
    }

    fn title(&self, id: window::Id) -> String {
        if self.hub_window_id == Some(id) {
            String::from("Daijiro Desk")
        } else {
            String::from("Daijiro Pop-up")
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch(vec![
            window::close_events().map(Message::WindowClosed),
            time::every(Duration::from_millis(250)).map(|_| Message::PollFast),
            time::every(Duration::from_millis(180)).map(|_| Message::TickAnim),
            time::every(Duration::from_secs(1)).map(|_| Message::TickSecond),
        ])
    }

    fn style(&self, theme: &Theme) -> iced::theme::Style {
        iced::theme::Style {
            background_color: Color::TRANSPARENT,
            text_color: theme.palette().text,
        }
    }

    fn is_night_mode(&self) -> bool {
        if self.night_override_awake {
            return false;
        }
        self.saved.night_ended_today || self.current_hour >= self.saved.night_hour
    }

    fn is_morning_mode(&self) -> bool {
        !self.is_night_mode()
            && !self.saved.morning_card_dismissed
            && !self.pomodoro.is_active_focus()
    }

    fn is_silent_focus(&self) -> bool {
        if self.is_night_mode() || self.is_morning_mode() || self.pomodoro.is_break() {
            return false;
        }
        self.pomodoro.is_active_focus()
            || matches!(
                self.current_window_kind,
                WindowKind::Writing | WindowKind::Reading | WindowKind::Study
            )
    }

    fn scene_decor(&self) -> SceneDecor {
        SceneDecor {
            books: self.saved.has_books && self.saved.show_books,
            plant: self.saved.has_plant && self.saved.show_plant,
            cushion: self.saved.has_cushion && self.saved.show_cushion,
            lamp: self.saved.has_lamp && self.saved.show_lamp,
            night_mode: self.is_night_mode(),
        }
    }

    fn current_sprite_grid(&self) -> &'static [&'static str; 32] {
        let frames: &[[&str; 32]] = if self.eat_ticks_left > 0 {
            sprites::EATING
        } else if self.pet_ticks_left > 0 {
            sprites::PETTING
        } else if self.is_night_mode() {
            sprites::SLEEPING
        } else if self.pomodoro.is_break() {
            sprites::BREAK
        } else if self.is_morning_mode() {
            sprites::IDLE // Espreguiçando ao lado da caneca de café fumegante
        } else if self.saved.is_curled_nap() && !self.pomodoro.is_active_focus() {
            sprites::CURLED_NAP
        } else {
            match self.current_window_kind {
                WindowKind::Writing => sprites::WRITING,
                WindowKind::Reading => sprites::OTHER_STUDY,
                WindowKind::Study => sprites::PHYSICS,
                _ => {
                    if self.pomodoro.is_active_focus() {
                        sprites::PHYSICS
                    } else {
                        sprites::IDLE
                    }
                }
            }
        };
        &frames[self.anim_tick % frames.len()]
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.status_toast = Some((msg.into(), 5));
    }

    fn open_hub_window(&mut self) -> Task<Message> {
        if let Some(id) = self.hub_window_id {
            return window::gain_focus(id);
        }
        let (id, task) = window::open(window::Settings {
            size: Size::new(HUB_W, HUB_H),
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
        self.popup_hidden = false;
        sound::play(Sfx::PopIn, self.saved.sound_muted);
        let (id, task) = window::open(window::Settings {
            size: Size::new(POPUP_W, POPUP_H),
            decorations: false,
            transparent: true,
            resizable: true,
            level: window::Level::AlwaysOnTop,
            icon: daijiro_window_icon(),
            ..window::Settings::default()
        });
        self.popup_window_id = Some(id);
        detector::pin_popup_on_top("Daijiro Pop-up");
        task.discard()
    }

    fn check_daily_coin_goals(&mut self) {
        let total = self.saved.today_total_secs();
        let goals = [
            (1u8, 3600u64, 30u32, "Meta 1h alcançada (+30$)"),
            (2u8, 7200u64, 75u32, "Meta 2h alcançada (+75$)"),
            (4u8, 14400u64, 160u32, "Meta 4h alcançada (+160$)"),
        ];
        for (bit, target, reward, label) in goals {
            if total >= target && (self.saved.claimed_goals_mask & bit) == 0 {
                self.saved.claimed_goals_mask |= bit;
                self.saved.coins += reward;
                self.saved.boost_disposition(10);
                sound::play(Sfx::Celebrate, self.saved.sound_muted);
                self.toast(label);
                storage::save(&self.saved);
            }
        }
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::PollFast => {
                // Verifica resposta pendente da IA (aba Destrave)
                if let Ok(mut guard) = self.chat_pending.lock()
                    && let Some(reply) = guard.take()
                {
                    self.chat_waiting = false;
                    self.chat_last_source = reply.source_tag.to_string();
                    self.chat_error = reply.error_note;
                    self.chat_history.push((
                        format!("Daijiro [{}]", reply.source_tag),
                        reply.text,
                    ));
                    if self.chat_history.len() > 24 {
                        let excess = self.chat_history.len() - 24;
                        self.chat_history.drain(0..excess);
                    }
                }

                // Atualiza leitura do detector de janela ativa
                let raw = WindowKind::from_u8(self.watcher.load(Ordering::Relaxed));
                if raw != WindowKind::Ignored {
                    self.current_window_kind = raw;
                    if let Some(cat) = raw.focus_category() {
                        self.last_focus_cat = Some(cat);
                    }
                }
                Task::none()
            }

            Message::TickAnim => {
                self.anim_tick = self.anim_tick.wrapping_add(1);
                if self.pet_ticks_left > 0 {
                    self.pet_ticks_left -= 1;
                }
                if self.eat_ticks_left > 0 {
                    self.eat_ticks_left -= 1;
                }
                Task::none()
            }

            Message::TickSecond => {
                let now_unix = storage::now_unix_secs();
                let delta = now_unix.saturating_sub(self.last_tick_unix);
                self.last_tick_unix = now_unix;

                // Resiliência pós-hibernação / suspensão (salto de relógio > 15s)
                if delta > 15 {
                    let away_mins = delta / 60;
                    let drop = (away_mins / 30).min(80) as u8;
                    if drop > 0 {
                        self.saved.ease_disposition(drop);
                    }
                    // Recalcula dia/hora após acordar da suspensão
                    let today = storage::current_local_date();
                    self.current_hour = storage::current_local_hour();
                    if today != self.saved.today_date {
                        self.saved.reset_for_new_day(today);
                        self.saved.disposition = self.saved.disposition.max(60);
                        self.night_override_awake = false;
                    }
                    if self.popup_window_id.is_some() {
                        detector::pin_popup_on_top("Daijiro Pop-up");
                    }
                    storage::save(&self.saved);
                }

                if let Some((_, left)) = &mut self.status_toast {
                    if *left <= 1 {
                        self.status_toast = None;
                    } else {
                        *left -= 1;
                    }
                }

                // Checagem de virada de meia-noite e hora noturna a cada 20s
                self.seconds_since_clock_check += 1;
                if self.seconds_since_clock_check >= 20 {
                    self.seconds_since_clock_check = 0;
                    self.current_hour = storage::current_local_hour();
                    let today = storage::current_local_date();
                    if today != self.saved.today_date {
                        self.saved.reset_for_new_day(today);
                        self.saved.disposition = self.saved.disposition.max(60);
                        self.night_override_awake = false;
                        storage::save(&self.saved);
                    }
                }

                // Contabilização passiva de métricas por categoria
                if !self.is_night_mode() && !self.pomodoro.is_break() {
                    if let Some(cat) = self.current_window_kind.focus_category() {
                        self.saved.add_focus_second(cat);
                        self.check_daily_coin_goals();
                    } else if self.pomodoro.is_active_focus() {
                        let cat = self.last_focus_cat.unwrap_or(FocusCategory::Other);
                        self.saved.add_focus_second(cat);
                        self.check_daily_coin_goals();
                    }
                }

                // Esvaziamento gentil de disposição se passar muito tempo sem pausa (1 pt a cada 18 min)
                self.seconds_since_disp_ease += 1;
                if self.seconds_since_disp_ease >= 1080 {
                    self.seconds_since_disp_ease = 0;
                    if !self.pomodoro.is_break() && !self.is_night_mode() {
                        self.saved.ease_disposition(2);
                    }
                }

                // Avanço do Pomodoro
                match self.pomodoro {
                    PomodoroState::Focus {
                        remaining,
                        total,
                        paused: false,
                        ignition,
                    } => {
                        if remaining <= 1 {
                            let reward = if ignition { 12 } else if total >= 2400 { 20 } else { 15 };
                            self.saved.coins += reward;
                            self.saved.today_pomos += 1;
                            self.saved.total_pomos += 1;
                            self.saved.boost_disposition(14);
                            sound::play(Sfx::Celebrate, self.saved.sound_muted);
                            let break_secs = self.saved.pomo_break_mins * 60;
                            self.pomodoro = PomodoroState::Break {
                                remaining: break_secs,
                                total: break_secs,
                                paused: false,
                            };
                            self.toast(format!("Bloco concluído! +{reward}$ e hora de respirar."));
                            storage::save(&self.saved);
                        } else {
                            self.pomodoro = PomodoroState::Focus {
                                remaining: remaining - 1,
                                total,
                                paused: false,
                                ignition,
                            };
                        }
                    }
                    PomodoroState::Break {
                        remaining,
                        total,
                        paused: false,
                    } => {
                        if remaining <= 1 {
                            self.saved.boost_disposition(12);
                            sound::play(Sfx::Wake, self.saved.sound_muted);
                            self.pomodoro = PomodoroState::Off;
                            self.toast("Pausa concluída! Disposição renovada.");
                            storage::save(&self.saved);
                        } else {
                            self.pomodoro = PomodoroState::Break {
                                remaining: remaining - 1,
                                total,
                                paused: false,
                            };
                        }
                    }
                    _ => {}
                }

                // Salvamento periódico silencioso (a cada 30s)
                self.seconds_since_save += 1;
                if self.seconds_since_save >= 30 {
                    self.seconds_since_save = 0;
                    storage::save(&self.saved);
                }
                Task::none()
            }

            Message::WindowClosed(id) => {
                if self.hub_window_id == Some(id) {
                    self.hub_window_id = None;
                }
                if self.popup_window_id == Some(id) {
                    self.popup_window_id = None;
                }
                storage::save(&self.saved);
                if self.hub_window_id.is_none() && self.popup_window_id.is_none() {
                    iced::exit()
                } else {
                    Task::none()
                }
            }

            Message::DragPopup => {
                if let Some(id) = self.popup_window_id {
                    window::drag(id)
                } else {
                    Task::none()
                }
            }

            Message::FocusOrOpenHub => self.open_hub_window(),

            Message::TogglePopupWindow => {
                if let Some(id) = self.popup_window_id.take() {
                    sound::play(Sfx::PopOut, self.saved.sound_muted);
                    window::close(id)
                } else {
                    self.open_popup_window()
                }
            }

            Message::HidePopup => {
                self.popup_hidden = true;
                self.popup_show_anchors = false;
                sound::play(Sfx::PopOut, self.saved.sound_muted);
                Task::none()
            }

            Message::ShowPopup => {
                self.popup_hidden = false;
                sound::play(Sfx::PopIn, self.saved.sound_muted);
                detector::pin_popup_on_top("Daijiro Pop-up");
                Task::none()
            }

            Message::TogglePopupAnchors => {
                self.popup_show_anchors = !self.popup_show_anchors;
                Task::none()
            }

            Message::SelectTab(tab) => {
                self.hub_tab = tab;
                Task::none()
            }

            Message::ToggleMorningHabit(idx) => {
                if idx < 3 {
                    let newly_done = self.saved.toggle_habit(idx);
                    if newly_done {
                        self.saved.coins += 5;
                        self.saved.boost_disposition(6);
                        self.pet_ticks_left = 10;
                        sound::play(Sfx::Habit, self.saved.sound_muted);
                    }
                    storage::save(&self.saved);
                }
                Task::none()
            }

            Message::AnchorChanged(idx, val) => {
                if idx < 3 {
                    self.saved.anchors[idx] = val;
                    storage::save(&self.saved);
                }
                Task::none()
            }

            Message::ToggleAnchorDone(idx) => {
                if idx < 3 {
                    self.saved.anchors_done[idx] = !self.saved.anchors_done[idx];
                    if self.saved.anchors_done[idx] {
                        self.saved.boost_disposition(5);
                        self.pet_ticks_left = 8;
                        sound::play(Sfx::Habit, self.saved.sound_muted);
                    }
                    storage::save(&self.saved);
                }
                Task::none()
            }

            Message::DismissMorningCard => {
                self.saved.morning_card_dismissed = true;
                storage::save(&self.saved);
                Task::none()
            }

            Message::ReopenMorningCard => {
                self.saved.morning_card_dismissed = false;
                self.night_override_awake = true;
                self.saved.night_ended_today = false;
                storage::save(&self.saved);
                Task::none()
            }

            Message::StartIgnition15 => {
                self.saved.morning_card_dismissed = true;
                self.night_override_awake = true;
                self.saved.night_ended_today = false;
                self.popup_show_anchors = false;
                self.pomodoro = PomodoroState::Focus {
                    remaining: 15 * 60,
                    total: 15 * 60,
                    paused: false,
                    ignition: true,
                };
                sound::play(Sfx::Wake, self.saved.sound_muted);
                storage::save(&self.saved);
                Task::none()
            }

            Message::StartStandardFocus => {
                self.saved.morning_card_dismissed = true;
                self.night_override_awake = true;
                self.saved.night_ended_today = false;
                self.popup_show_anchors = false;
                let secs = self.saved.pomo_focus_mins * 60;
                self.pomodoro = PomodoroState::Focus {
                    remaining: secs,
                    total: secs,
                    paused: false,
                    ignition: false,
                };
                sound::play(Sfx::Wake, self.saved.sound_muted);
                storage::save(&self.saved);
                Task::none()
            }

            Message::ApplyPomoPreset(focus, brk) => {
                self.saved.pomo_focus_mins = focus;
                self.saved.pomo_break_mins = brk;
                storage::save(&self.saved);
                Task::none()
            }

            Message::TogglePomoPause => {
                self.pomodoro = match self.pomodoro {
                    PomodoroState::Focus {
                        remaining,
                        total,
                        paused,
                        ignition,
                    } => PomodoroState::Focus {
                        remaining,
                        total,
                        paused: !paused,
                        ignition,
                    },
                    PomodoroState::Break {
                        remaining,
                        total,
                        paused,
                    } => PomodoroState::Break {
                        remaining,
                        total,
                        paused: !paused,
                    },
                    PomodoroState::Off => PomodoroState::Off,
                };
                Task::none()
            }

            Message::ResetPomodoro => {
                self.pomodoro = PomodoroState::Off;
                Task::none()
            }

            Message::AdjustFocusMins(delta) => {
                let next = (self.saved.pomo_focus_mins as i64 + delta).clamp(5, 90) as u64;
                self.saved.pomo_focus_mins = next;
                storage::save(&self.saved);
                Task::none()
            }

            Message::AdjustBreakMins(delta) => {
                let next = (self.saved.pomo_break_mins as i64 + delta).clamp(1, 30) as u64;
                self.saved.pomo_break_mins = next;
                storage::save(&self.saved);
                Task::none()
            }

            Message::TriggerNightEnd => {
                self.saved.night_ended_today = true;
                self.night_override_awake = false;
                self.pomodoro = PomodoroState::Off;
                self.popup_show_anchors = false;
                sound::play(Sfx::Night, self.saved.sound_muted);
                storage::save(&self.saved);
                Task::none()
            }

            Message::StayAwakeOverride => {
                self.night_override_awake = true;
                self.saved.night_ended_today = false;
                storage::save(&self.saved);
                Task::none()
            }

            Message::PetDaijiro => {
                self.pet_ticks_left = 10;
                self.saved.boost_disposition(5);
                sound::play(Sfx::Pet, self.saved.sound_muted);
                if self.is_silent_focus() {
                    self.popup_show_anchors = !self.popup_show_anchors;
                }
                storage::save(&self.saved);
                Task::none()
            }

            Message::ToggleMute => {
                self.saved.sound_muted = !self.saved.sound_muted;
                storage::save(&self.saved);
                Task::none()
            }

            Message::ToggleMonthYear => {
                self.show_month_year = !self.show_month_year;
                Task::none()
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
                    sound::play(Sfx::Habit, self.saved.sound_muted);
                    self.toast(format!("{} adicionado ao cantinho!", item.name()));
                    storage::save(&self.saved);
                } else {
                    self.toast("Moedas insuficientes no momento.");
                }
                Task::none()
            }

            Message::FeedItem(item) => {
                let stock = match item {
                    FoodItem::Snack => &mut self.saved.inv_snack,
                    FoodItem::Fish => &mut self.saved.inv_fish,
                    FoodItem::Salmon => &mut self.saved.inv_salmon,
                    FoodItem::Coffee => &mut self.saved.inv_coffee,
                };
                if *stock > 0 {
                    *stock -= 1;
                    self.saved.boost_disposition(item.disposition_gain());
                    self.eat_ticks_left = 14;
                    sound::play(Sfx::Eat, self.saved.sound_muted);
                    self.toast(format!("Daijiro adorou {}!", item.name()));
                    storage::save(&self.saved);
                }
                Task::none()
            }

            Message::QuickFeed => {
                if self.saved.inv_snack > 0 {
                    return self.update(Message::FeedItem(FoodItem::Snack));
                } else if self.saved.inv_fish > 0 {
                    return self.update(Message::FeedItem(FoodItem::Fish));
                } else if self.saved.inv_coffee > 0 {
                    return self.update(Message::FeedItem(FoodItem::Coffee));
                } else if self.saved.inv_salmon > 0 {
                    return self.update(Message::FeedItem(FoodItem::Salmon));
                }
                self.toast("Sem petiscos no momento — visite a aba Cantinho.");
                Task::none()
            }

            Message::BuyDecor(item) => {
                let already = match item {
                    DecorItem::Books => self.saved.has_books,
                    DecorItem::Plant => self.saved.has_plant,
                    DecorItem::Cushion => self.saved.has_cushion,
                    DecorItem::Lamp => self.saved.has_lamp,
                };
                if already {
                    return Task::none();
                }
                let price = item.price();
                if self.saved.coins >= price {
                    self.saved.coins -= price;
                    match item {
                        DecorItem::Books => {
                            self.saved.has_books = true;
                            self.saved.show_books = true;
                        }
                        DecorItem::Plant => {
                            self.saved.has_plant = true;
                            self.saved.show_plant = true;
                        }
                        DecorItem::Cushion => {
                            self.saved.has_cushion = true;
                            self.saved.show_cushion = true;
                        }
                        DecorItem::Lamp => {
                            self.saved.has_lamp = true;
                            self.saved.show_lamp = true;
                        }
                    }
                    self.pet_ticks_left = 12;
                    sound::play(Sfx::Celebrate, self.saved.sound_muted);
                    self.toast(format!("{} colocado na escrivaninha!", item.name()));
                    storage::save(&self.saved);
                } else {
                    self.toast("Moedas insuficientes para esse item.");
                }
                Task::none()
            }

            Message::ToggleDecorVisible(item) => {
                match item {
                    DecorItem::Books if self.saved.has_books => {
                        self.saved.show_books = !self.saved.show_books
                    }
                    DecorItem::Plant if self.saved.has_plant => {
                        self.saved.show_plant = !self.saved.show_plant
                    }
                    DecorItem::Cushion if self.saved.has_cushion => {
                        self.saved.show_cushion = !self.saved.show_cushion
                    }
                    DecorItem::Lamp if self.saved.has_lamp => {
                        self.saved.show_lamp = !self.saved.show_lamp
                    }
                    _ => {}
                }
                storage::save(&self.saved);
                Task::none()
            }

            Message::HabitLabelChanged(idx, val) => {
                if idx < 3 {
                    self.saved.morning_habits[idx] = val;
                    storage::save(&self.saved);
                }
                Task::none()
            }

            Message::AdjustNightHour(delta) => {
                let next = (self.saved.night_hour as i8 + delta).clamp(17, 23) as u8;
                self.saved.night_hour = next;
                storage::save(&self.saved);
                Task::none()
            }

            Message::ExportBackupNow => {
                storage::save(&self.saved);
                match backup::export_manual_backup() {
                    Ok(path) => self.backup_status = Some(format!("Backup salvo em: {path}")),
                    Err(e) => self.backup_status = Some(format!("Erro no backup: {e}")),
                }
                Task::none()
            }

            Message::RestoreLatestBackup => {
                match backup::restore_latest_backup() {
                    Ok(info) => {
                        self.saved = storage::load();
                        self.backup_status = Some(format!("Restaurado de: {info}"));
                    }
                    Err(e) => self.backup_status = Some(format!("Erro ao restaurar: {e}")),
                }
                Task::none()
            }

            Message::ToggleAiSettings => {
                self.ai_show_settings = !self.ai_show_settings;
                Task::none()
            }

            Message::ChatInputChanged(s) => {
                self.chat_input = s;
                Task::none()
            }

            Message::QuickUnblockPrompt(prompt) => {
                self.chat_input = prompt;
                self.update(Message::SendChat)
            }

            Message::SendChat => {
                let q = self.chat_input.trim().to_string();
                if q.is_empty() || self.chat_waiting {
                    return Task::none();
                }
                self.chat_input.clear();
                self.chat_history.push((String::from("Você"), q.clone()));
                self.chat_waiting = true;
                self.chat_error = None;
                self.quote_seed = self.quote_seed.wrapping_add(1);
                brain::spawn_chat_reply(
                    q,
                    self.chat_history.clone(),
                    self.saved.clone(),
                    self.ai_config.clone(),
                    self.quote_seed,
                    Arc::clone(&self.chat_pending),
                );
                Task::none()
            }

            Message::CycleAiBackend => {
                self.ai_config.backend = self.ai_config.backend.next();
                brain::save_ai_config(&self.ai_config);
                Task::none()
            }

            Message::AiUrlChanged(s) => {
                self.ai_config.ollama_url = s;
                Task::none()
            }

            Message::AiModelChanged(s) => {
                match self.ai_config.backend {
                    AiBackend::Ollama => self.ai_config.ollama_model = s,
                    AiBackend::GeminiApi => self.ai_config.gemini_model = s,
                    AiBackend::Local => {}
                }
                Task::none()
            }

            Message::AiKeyChanged(s) => {
                self.ai_config.gemini_api_key = s;
                Task::none()
            }

            Message::PasteAiKey => {
                if let Some(clip) = read_clipboard_text() {
                    self.ai_config.gemini_api_key = clip.trim().to_string();
                    brain::save_ai_config(&self.ai_config);
                }
                Task::none()
            }

            Message::SaveAiConfig => {
                brain::save_ai_config(&self.ai_config);
                self.toast("Configuração de IA salva.");
                Task::none()
            }
        }
    }

    fn view(&self, id: window::Id) -> Element<'_, Message> {
        if self.hub_window_id == Some(id) {
            self.view_hub()
        } else {
            self.view_popup()
        }
    }

    fn view_popup(&self) -> Element<'_, Message> {
        let ink_light = Color::from_rgb(0.92, 0.91, 0.88);
        let ink_muted = Color::from_rgb(0.68, 0.67, 0.64);
        let card_bg = Color::from_rgba(0.11, 0.12, 0.14, 0.95);
        let border_col = Color::from_rgba(0.82, 0.81, 0.77, 0.30);

        // Modo recolhido estável no Wayland (janela mantém tamanho fixo, zero window::resize)
        if self.popup_hidden {
            let peek = canvas::Canvas::new(PeekCanvas {
                grid: &sprites::PEEKING[self.anim_tick % sprites::PEEKING.len()],
            })
            .width(Length::Fixed(84.0))
            .height(Length::Fixed(72.0));

            let peek_btn = button(
                column![
                    container(peek).style(|_| container::Style {
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: Color::from_rgba(0.84, 0.83, 0.79, 0.32),
                        },
                        ..Default::default()
                    }),
                    text("↑ Daijiro").size(10).color(ink_light),
                ]
                .spacing(3)
                .align_x(Alignment::Center),
            )
            .padding(6)
            .style(move |_theme, status| {
                let bg = match status {
                    button::Status::Hovered => Color::from_rgba(0.18, 0.19, 0.23, 0.98),
                    _ => card_bg,
                };
                button::Style {
                    background: Some(bg.into()),
                    text_color: ink_light,
                    border: Border {
                        radius: 12.0.into(),
                        width: 1.4,
                        color: border_col,
                    },
                    ..Default::default()
                }
            })
            .on_press(Message::ShowPopup);

            return container(peek_btn)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(Alignment::End)
                .align_y(Alignment::End)
                .padding(8)
                .into();
        }

        // Badge de estado discreto no topo
        let status_label = if self.is_night_mode() {
            String::from("Noite")
        } else if self.is_morning_mode() {
            String::from("Manhã")
        } else {
            match self.pomodoro {
                PomodoroState::Focus {
                    remaining, paused, ..
                } => {
                    let mm = remaining / 60;
                    let ss = remaining % 60;
                    if paused {
                        format!("Pausado {mm:02}:{ss:02}")
                    } else {
                        format!("Foco {mm:02}:{ss:02}")
                    }
                }
                PomodoroState::Break {
                    remaining, paused, ..
                } => {
                    let mm = remaining / 60;
                    let ss = remaining % 60;
                    if paused {
                        format!("Pausa || {mm:02}:{ss:02}")
                    } else {
                        format!("Pausa {mm:02}:{ss:02}")
                    }
                }
                PomodoroState::Off => {
                    if self.saved.is_curled_nap() {
                        String::from("Bolinha de pelo")
                    } else {
                        match self.current_window_kind {
                            WindowKind::Writing => String::from("Escrevendo"),
                            WindowKind::Reading => String::from("Lendo"),
                            WindowKind::Study => String::from("Estudando"),
                            _ => String::from("Companhia"),
                        }
                    }
                }
            }
        };

        let top_bar = row![
            mouse_area(
                container(text("✥").size(12).color(ink_muted))
                    .padding([2, 6])
                    .style(panel_box_style)
            )
            .on_press(Message::DragPopup),
            text(status_label).size(11).color(ink_light),
            Space::new().width(Length::Fill),
            button(text("Hub").size(10))
                .padding([2, 6])
                .style(mono_button_style)
                .on_press(Message::FocusOrOpenHub),
            button(text("v").size(10))
                .padding([2, 6])
                .style(mono_button_style)
                .on_press(Message::HidePopup),
        ]
        .spacing(5)
        .align_y(Alignment::Center)
        .width(Length::Fill);

        // Cena 64x36 (256x144 = escala 4x exata)
        let scene = canvas::Canvas::new(DeskSceneCanvas {
            cat_grid: self.current_sprite_grid(),
            decor: self.scene_decor(),
        })
        .width(Length::Fixed(256.0))
        .height(Length::Fixed(144.0));

        let stage = mouse_area(container(scene).padding(2).style(|_| container::Style {
            border: Border {
                radius: 10.0.into(),
                width: 1.0,
                color: Color::from_rgba(0.85, 0.84, 0.80, 0.30),
            },
            ..Default::default()
        }))
        .on_press(Message::PetDaijiro);

        let mut content = column![top_bar, stage]
            .spacing(7)
            .align_x(Alignment::Center)
            .width(Length::Fill);

        // Micro-fala de 1 linha APENAS nas transições (ZERO durante Foco Ativo!)
        if self.is_morning_mode() {
            content = content.push(
                text("Bom dia. Três âncoras hoje e a gente já começa.")
                    .size(11)
                    .color(ink_muted),
            );
        } else if self.pomodoro.is_break() {
            content = content.push(
                text("Ciclo fechado. Que tal esticar as costas e beber água?")
                    .size(11)
                    .color(ink_light),
            );
        } else if self.is_night_mode() {
            content = content.push(
                text("Bom descanso por hoje.").size(12).color(ink_light),
            );
        }

        // Corpo contextual do Pop-up
        if self.is_night_mode() {
            let today_str = format_duration(self.saved.today_total_secs());
            let night_box = container(
                column![
                    text(format!(
                        "Hoje: {today_str} focados · {} blocos",
                        self.saved.today_pomos
                    ))
                    .size(11)
                    .color(ink_muted),
                    button(text("Continuar acordado").size(11))
                        .padding([4, 10])
                        .style(mono_button_style)
                        .on_press(Message::StayAwakeOverride),
                ]
                .spacing(6)
                .align_x(Alignment::Center),
            )
            .padding(8)
            .width(Length::Fill)
            .style(panel_box_style);
            content = content.push(night_box);
        } else if self.is_morning_mode() {
            // Cartão de Alinhamento do Dia acoplado ao Daijiro
            let mut habits_row = row![].spacing(4).width(Length::Fill);
            for i in 0..3 {
                let done = self.saved.habit_done(i);
                let label = if done {
                    format!("✓ {}", self.saved.morning_habits[i])
                } else {
                    self.saved.morning_habits[i].clone()
                };
                habits_row = habits_row.push(
                    button(text(label).size(10))
                        .width(Length::FillPortion(1))
                        .padding([5, 4])
                        .style(if done {
                            mono_accent_button_style
                        } else {
                            mono_button_style
                        })
                        .on_press(Message::ToggleMorningHabit(i)),
                );
            }

            let mut anchors_col = column![].spacing(4).width(Length::Fill);
            for i in 0..3 {
                let ph = format!("Âncora {} de hoje...", i + 1);
                anchors_col = anchors_col.push(
                    text_input(&ph, &self.saved.anchors[i])
                        .size(11)
                        .padding([4, 6])
                        .on_input(move |s| Message::AnchorChanged(i, s)),
                );
            }

            let ignition_row = row![
                button(text("Começar agora (15 min)").size(11))
                    .width(Length::Fill)
                    .padding([6, 8])
                    .style(mono_accent_button_style)
                    .on_press(Message::StartIgnition15),
                button(text("Pular").size(10))
                    .padding([6, 8])
                    .style(mono_button_style)
                    .on_press(Message::DismissMorningCard),
            ]
            .spacing(5)
            .width(Length::Fill);

            let morning_card = container(
                column![habits_row, anchors_col, ignition_row]
                    .spacing(6)
                    .width(Length::Fill),
            )
            .padding(7)
            .width(Length::Fill)
            .style(panel_box_style);

            content = content.push(morning_card);
        } else {
            // Modo Companhia Silenciosa ou Pausa
            if self.popup_show_anchors {
                let mut list = column![text("3 Âncoras de Hoje").size(10).color(ink_muted)]
                    .spacing(3)
                    .width(Length::Fill);
                let mut any = false;
                for i in 0..3 {
                    let a = self.saved.anchors[i].trim();
                    if !a.is_empty() {
                        any = true;
                        let mark = if self.saved.anchors_done[i] { "✓" } else { "○" };
                        list = list.push(
                            button(text(format!("{mark} {a}")).size(11))
                                .width(Length::Fill)
                                .padding([3, 6])
                                .style(if self.saved.anchors_done[i] {
                                    mono_accent_button_style
                                } else {
                                    mono_button_style
                                })
                                .on_press(Message::ToggleAnchorDone(i)),
                        );
                    }
                }
                if !any {
                    list = list.push(
                        text("Nenhuma âncora escrita ainda (edite no Hub).")
                            .size(10)
                            .color(ink_muted),
                    );
                }
                content = content.push(
                    container(list)
                        .padding(7)
                        .width(Length::Fill)
                        .style(panel_box_style),
                );
            }

            // Rodapé compacto sem ruído
            let footer: Element<'_, Message> = match self.pomodoro {
                PomodoroState::Focus { paused, .. } | PomodoroState::Break { paused, .. } => {
                    row![
                        button(text(if paused { "▶ Retomar" } else { "|| Pausar" }).size(10))
                            .padding([4, 8])
                            .style(mono_button_style)
                            .on_press(Message::TogglePomoPause),
                        button(text("↺").size(10))
                            .padding([4, 7])
                            .style(mono_button_style)
                            .on_press(Message::ResetPomodoro),
                        Space::new().width(Length::Fill),
                        button(text("Âncoras").size(10))
                            .padding([4, 8])
                            .style(if self.popup_show_anchors {
                                mono_accent_button_style
                            } else {
                                mono_button_style
                            })
                            .on_press(Message::TogglePopupAnchors),
                    ]
                    .spacing(5)
                    .width(Length::Fill)
                    .into()
                }
                PomodoroState::Off => row![
                    button(text("15m Ignição").size(10))
                        .padding([4, 7])
                        .style(mono_accent_button_style)
                        .on_press(Message::StartIgnition15),
                    button(text(format!("{}m", self.saved.pomo_focus_mins)).size(10))
                        .padding([4, 7])
                        .style(mono_button_style)
                        .on_press(Message::StartStandardFocus),
                    Space::new().width(Length::Fill),
                    button(text("Âncoras").size(10))
                        .padding([4, 7])
                        .style(if self.popup_show_anchors {
                            mono_accent_button_style
                        } else {
                            mono_button_style
                        })
                        .on_press(Message::TogglePopupAnchors),
                    button(text(format!("♥ {}", self.saved.total_food_items())).size(10))
                        .padding([4, 7])
                        .style(mono_button_style)
                        .on_press(Message::QuickFeed),
                ]
                .spacing(4)
                .width(Length::Fill)
                .into(),
            };

            content = content.push(footer);
        }

        let card = container(content)
            .padding(10)
            .width(Length::Fill)
            .style(move |_theme| container::Style {
                background: Some(card_bg.into()),
                border: Border {
                    radius: 16.0.into(),
                    width: 1.4,
                    color: border_col,
                },
                ..Default::default()
            });

        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Center)
            .align_y(Alignment::Start)
            .padding(6)
            .into()
    }

    fn view_hub(&self) -> Element<'_, Message> {
        let ink_light = Color::from_rgb(0.92, 0.91, 0.88);
        let ink_muted = Color::from_rgb(0.68, 0.67, 0.64);
        let bg_main = Color::from_rgb(0.11, 0.12, 0.14);

        let scene_preview = canvas::Canvas::new(DeskSceneCanvas {
            cat_grid: self.current_sprite_grid(),
            decor: self.scene_decor(),
        })
        .width(Length::Fixed(192.0))
        .height(Length::Fixed(108.0));

        let disp_status = if self.is_night_mode() {
            "Descansando no cobertor"
        } else if self.saved.is_curled_nap() {
            "Modo bolinha de pelo (sem punição)"
        } else if self.saved.disposition >= 75 {
            "Ronronando sereno"
        } else {
            "Companhia tranquila"
        };

        let header = container(
            row![
                mouse_area(container(scene_preview).padding(2).style(|_| {
                    container::Style {
                        border: Border {
                            radius: 8.0.into(),
                            width: 1.0,
                            color: Color::from_rgba(0.85, 0.84, 0.80, 0.30),
                        },
                        ..Default::default()
                    }
                }))
                .on_press(Message::PetDaijiro),
                column![
                    row![
                        text("Daijiro Desk").size(18).color(ink_light),
                        Space::new().width(Length::Fill),
                        text(format!("Moedas: {}$", self.saved.coins))
                            .size(13)
                            .color(ink_light),
                    ]
                    .width(Length::Fill),
                    status_bar("Disposição", self.saved.disposition, ink_light, ink_muted),
                    text(format!("{disp_status} · {}", self.detector_label))
                        .size(11)
                        .color(ink_muted),
                    row![
                        button(
                            text(if self.popup_window_id.is_some() {
                                "Fechar Pop-up"
                            } else {
                                "Abrir Pop-up"
                            })
                            .size(11)
                        )
                        .padding([4, 9])
                        .style(mono_button_style)
                        .on_press(Message::TogglePopupWindow),
                        button(
                            text(if self.saved.sound_muted {
                                "Som: Mudo"
                            } else {
                                "Som: 8-bit"
                            })
                            .size(11)
                        )
                        .padding([4, 9])
                        .style(mono_button_style)
                        .on_press(Message::ToggleMute),
                        button(
                            text(if self.is_night_mode() {
                                "Acordar"
                            } else {
                                "Encerrar dia"
                            })
                            .size(11)
                        )
                        .padding([4, 9])
                        .style(mono_button_style)
                        .on_press(if self.is_night_mode() {
                            Message::StayAwakeOverride
                        } else {
                            Message::TriggerNightEnd
                        }),
                    ]
                    .spacing(6),
                ]
                .spacing(6)
                .width(Length::Fill),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(12)
        .width(Length::Fill)
        .style(panel_box_style);

        let tabs = [
            (HubTab::Today, "Hoje"),
            (HubTab::Metrics, "Métricas"),
            (HubTab::Corner, "Cantinho"),
            (HubTab::UnblockAi, "Destrave (IA)"),
            (HubTab::Config, "Config"),
        ];
        let mut tab_bar = row![].spacing(6).width(Length::Fill);
        for (tab, label) in tabs {
            tab_bar = tab_bar.push(
                button(text(label).size(12))
                    .padding([6, 12])
                    .style(if self.hub_tab == tab {
                        mono_accent_button_style
                    } else {
                        mono_button_style
                    })
                    .on_press(Message::SelectTab(tab)),
            );
        }

        let body: Element<'_, Message> = match self.hub_tab {
            HubTab::Today => self.view_tab_today(ink_light, ink_muted),
            HubTab::Metrics => self.view_tab_metrics(ink_light, ink_muted),
            HubTab::Corner => self.view_tab_corner(ink_light, ink_muted),
            HubTab::UnblockAi => self.view_tab_ai(ink_light, ink_muted),
            HubTab::Config => self.view_tab_config(ink_light, ink_muted),
        };

        let mut root_col = column![header, tab_bar].spacing(10).width(Length::Fill);
        if let Some((toast, _)) = &self.status_toast {
            root_col = root_col.push(
                container(text(toast).size(11).color(ink_light))
                    .padding([5, 10])
                    .width(Length::Fill)
                    .style(panel_box_style),
            );
        }
        root_col = root_col.push(scrollable(body).height(Length::Fill));

        container(root_col)
            .padding(14)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_theme| container::Style {
                background: Some(bg_main.into()),
                ..Default::default()
            })
            .into()
    }

    fn view_tab_today(&self, ink_light: Color, ink_muted: Color) -> Element<'_, Message> {
        // 1) Aterramento Rápido (Check-in Matinal)
        let mut habits_row = row![].spacing(8).width(Length::Fill);
        for i in 0..3 {
            let done = self.saved.habit_done(i);
            let label = if done {
                format!("✓ {}", self.saved.morning_habits[i])
            } else {
                self.saved.morning_habits[i].clone()
            };
            habits_row = habits_row.push(
                button(text(label).size(12))
                    .width(Length::FillPortion(1))
                    .padding([9, 8])
                    .style(if done {
                        mono_accent_button_style
                    } else {
                        mono_button_style
                    })
                    .on_press(Message::ToggleMorningHabit(i)),
            );
        }

        let morning_box = container(
            column![
                row![
                    text("1. Aterramento Rápido (Manhã)").size(13).color(ink_light),
                    Space::new().width(Length::Fill),
                    button(text("Mostrar cartão no Pop-up").size(10))
                        .padding([3, 8])
                        .style(mono_button_style)
                        .on_press(Message::ReopenMorningCard),
                ]
                .width(Length::Fill),
                habits_row,
            ]
            .spacing(8),
        )
        .padding(12)
        .width(Length::Fill)
        .style(panel_box_style);

        // 2) Regra das 3 Âncoras
        let mut anchors_col = column![
            row![
                text("2. Regra das 3 Âncoras de Hoje").size(13).color(ink_light),
                Space::new().width(Length::Fill),
                text("Reset limpo à meia-noite").size(10).color(ink_muted),
            ]
            .width(Length::Fill)
        ]
        .spacing(7);

        for i in 0..3 {
            let done = self.saved.anchors_done[i];
            let ph = format!("Prioridade real #{} de hoje...", i + 1);
            anchors_col = anchors_col.push(
                row![
                    button(text(if done { "✓" } else { "○" }).size(12))
                        .padding([5, 9])
                        .style(if done {
                            mono_accent_button_style
                        } else {
                            mono_button_style
                        })
                        .on_press(Message::ToggleAnchorDone(i)),
                    text_input(&ph, &self.saved.anchors[i])
                        .size(12)
                        .padding([6, 8])
                        .on_input(move |s| Message::AnchorChanged(i, s)),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            );
        }

        let anchors_box = container(anchors_col)
            .padding(12)
            .width(Length::Fill)
            .style(panel_box_style);

        // 3) Pomodoro de Ignição + Ciclos Padrão
        let pomo_status = match self.pomodoro {
            PomodoroState::Off => format!(
                "Pronto · Ciclo padrão: {} min foco / {} min pausa",
                self.saved.pomo_focus_mins, self.saved.pomo_break_mins
            ),
            PomodoroState::Focus {
                remaining,
                paused,
                ignition,
                ..
            } => {
                let kind = if ignition { "Ignição" } else { "Foco" };
                let state = if paused { " (Pausado)" } else { "" };
                format!("{kind}: {:02}:{:02}{state}", remaining / 60, remaining % 60)
            }
            PomodoroState::Break {
                remaining, paused, ..
            } => {
                let state = if paused { " (Pausado)" } else { "" };
                format!("Pausa: {:02}:{:02}{state}", remaining / 60, remaining % 60)
            }
        };

        let pomo_controls: Element<'_, Message> = match self.pomodoro {
            PomodoroState::Off => row![
                button(text("Começar agora (15 min)").size(12))
                    .padding([8, 12])
                    .style(mono_accent_button_style)
                    .on_press(Message::StartIgnition15),
                button(
                    text(format!("Foco padrão ({} min)", self.saved.pomo_focus_mins)).size(12)
                )
                .padding([8, 12])
                .style(mono_button_style)
                .on_press(Message::StartStandardFocus),
            ]
            .spacing(8)
            .into(),
            PomodoroState::Focus { paused, .. } | PomodoroState::Break { paused, .. } => row![
                button(text(if paused { "▶ Retomar" } else { "|| Pausar" }).size(12))
                    .padding([7, 12])
                    .style(mono_accent_button_style)
                    .on_press(Message::TogglePomoPause),
                button(text("↺ Resetar").size(12))
                    .padding([7, 12])
                    .style(mono_button_style)
                    .on_press(Message::ResetPomodoro),
            ]
            .spacing(8)
            .into(),
        };

        let presets = row![
            text("Presets:").size(11).color(ink_muted),
            button(text("15/3").size(11))
                .padding([4, 8])
                .style(mono_button_style)
                .on_press(Message::ApplyPomoPreset(15, 3)),
            button(text("25/5").size(11))
                .padding([4, 8])
                .style(mono_button_style)
                .on_press(Message::ApplyPomoPreset(25, 5)),
            button(text("50/10").size(11))
                .padding([4, 8])
                .style(mono_button_style)
                .on_press(Message::ApplyPomoPreset(50, 10)),
            Space::new().width(Length::Fill),
            text(format!("Blocos hoje: {}", self.saved.today_pomos))
                .size(11)
                .color(ink_muted),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .width(Length::Fill);

        let pomo_box = container(
            column![
                text("3. Pomodoro de Ignição & Fluxo")
                    .size(13)
                    .color(ink_light),
                text(pomo_status).size(12).color(ink_muted),
                pomo_controls,
                presets,
            ]
            .spacing(8),
        )
        .padding(12)
        .width(Length::Fill)
        .style(panel_box_style);

        column![morning_box, anchors_box, pomo_box]
            .spacing(10)
            .width(Length::Fill)
            .into()
    }

    fn view_tab_metrics(&self, ink_light: Color, ink_muted: Color) -> Element<'_, Message> {
        let (day, week, month, year) = self.saved.compute_metrics();

        let metric_card = |title: &str, m: &storage::PeriodMetrics| {
            container(
                column![
                    row![
                        text(title.to_string()).size(13).color(ink_light),
                        Space::new().width(Length::Fill),
                        text(format_duration(m.total())).size(14).color(ink_light),
                    ]
                    .width(Length::Fill),
                    row![
                        text(format!("Escrita: {}", format_duration(m.writing_secs)))
                            .size(11)
                            .color(ink_muted),
                        Space::new().width(Length::Fill),
                        text(format!("Leitura: {}", format_duration(m.reading_secs)))
                            .size(11)
                            .color(ink_muted),
                    ]
                    .width(Length::Fill),
                    row![
                        text(format!("Estudo/Física: {}", format_duration(m.study_secs)))
                            .size(11)
                            .color(ink_muted),
                        Space::new().width(Length::Fill),
                        text(format!("Outros: {}", format_duration(m.other_secs)))
                            .size(11)
                            .color(ink_muted),
                    ]
                    .width(Length::Fill),
                ]
                .spacing(5),
            )
            .padding(12)
            .width(Length::Fill)
            .style(panel_box_style)
        };

        let mut col = column![
            metric_card("Hoje", &day),
            metric_card("Últimos 7 dias (Semana)", &week),
            row![
                button(
                    text(if self.show_month_year {
                        "Ocultar Mês e Ano"
                    } else {
                        "Expandir Mês e Ano"
                    })
                    .size(11)
                )
                .padding([5, 10])
                .style(mono_button_style)
                .on_press(Message::ToggleMonthYear),
                Space::new().width(Length::Fill),
                text(format!(
                    "Total histórico: {} blocos Pomodoro",
                    self.saved.total_pomos
                ))
                .size(11)
                .color(ink_muted),
            ]
            .align_y(Alignment::Center)
            .width(Length::Fill),
        ]
        .spacing(10)
        .width(Length::Fill);

        if self.show_month_year {
            col = col
                .push(metric_card("Mês atual", &month))
                .push(metric_card("Ano atual", &year));
        }

        col.into()
    }

    fn view_tab_corner(&self, ink_light: Color, ink_muted: Color) -> Element<'_, Message> {
        // 1) Objetos Permanentes do Cenário 64x36
        let mut decor_col = column![
            row![
                text("Objetos Permanentes do Cenário (64×36)")
                    .size(13)
                    .color(ink_light),
                Space::new().width(Length::Fill),
                text(format!("{}/4 conquistados", self.saved.owned_decor_count()))
                    .size(11)
                    .color(ink_muted),
            ]
            .width(Length::Fill)
        ]
        .spacing(7);

        let decors = [
            (DecorItem::Books, self.saved.has_books, self.saved.show_books),
            (DecorItem::Plant, self.saved.has_plant, self.saved.show_plant),
            (
                DecorItem::Cushion,
                self.saved.has_cushion,
                self.saved.show_cushion,
            ),
            (DecorItem::Lamp, self.saved.has_lamp, self.saved.show_lamp),
        ];

        for (item, owned, shown) in decors {
            let action_btn = if owned {
                button(text(if shown { "Na mesa ✓" } else { "Guardar" }).size(11))
                    .padding([5, 10])
                    .style(if shown {
                        mono_accent_button_style
                    } else {
                        mono_button_style
                    })
                    .on_press(Message::ToggleDecorVisible(item))
            } else {
                button(text(format!("Desbloquear ({}$)", item.price())).size(11))
                    .padding([5, 10])
                    .style(mono_button_style)
                    .on_press(Message::BuyDecor(item))
            };

            decor_col = decor_col.push(
                row![
                    column![
                        text(item.name()).size(12).color(ink_light),
                        text(item.desc()).size(10).color(ink_muted),
                    ]
                    .spacing(2),
                    Space::new().width(Length::Fill),
                    action_btn,
                ]
                .align_y(Alignment::Center)
                .width(Length::Fill),
            );
        }

        let decor_box = container(decor_col)
            .padding(12)
            .width(Length::Fill)
            .style(panel_box_style);

        // 2) Petiscos Consumíveis
        let mut food_col = column![text("Petiscos (interação imediata)").size(13).color(ink_light)]
            .spacing(7);

        let foods = [
            (FoodItem::Snack, self.saved.inv_snack),
            (FoodItem::Fish, self.saved.inv_fish),
            (FoodItem::Coffee, self.saved.inv_coffee),
            (FoodItem::Salmon, self.saved.inv_salmon),
        ];

        for (item, qty) in foods {
            food_col = food_col.push(
                row![
                    column![
                        text(format!("{} (x{qty})", item.name()))
                            .size(12)
                            .color(ink_light),
                        text(format!("+{}% Disposição", item.disposition_gain()))
                            .size(10)
                            .color(ink_muted),
                    ]
                    .spacing(2),
                    Space::new().width(Length::Fill),
                    button(text(format!("Comprar {}$", item.price())).size(11))
                        .padding([4, 9])
                        .style(mono_button_style)
                        .on_press(Message::BuyFood(item)),
                    button(text("Dar").size(11))
                        .padding([4, 10])
                        .style(if qty > 0 {
                            mono_accent_button_style
                        } else {
                            mono_button_style
                        })
                        .on_press(Message::FeedItem(item)),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            );
        }

        let food_box = container(food_col)
            .padding(12)
            .width(Length::Fill)
            .style(panel_box_style);

        column![decor_box, food_box]
            .spacing(10)
            .width(Length::Fill)
            .into()
    }

    fn view_tab_ai(&self, ink_light: Color, ink_muted: Color) -> Element<'_, Message> {
        let header = row![
            text(format!(
                "Destrave Socrático · Motor: {} (última: {})",
                self.ai_config.backend.name(),
                self.chat_last_source
            ))
            .size(11)
            .color(ink_muted),
            Space::new().width(Length::Fill),
            button(
                text(if self.ai_show_settings {
                    "Ocultar config"
                } else {
                    "Configurar IA"
                })
                .size(10)
            )
            .padding([3, 8])
            .style(mono_button_style)
            .on_press(Message::ToggleAiSettings),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill);

        let mut col = column![header].spacing(8).width(Length::Fill);

        if self.ai_show_settings {
            let mut cfg_col = column![
                row![
                    text("Backend:").size(11).color(ink_light),
                    button(text(self.ai_config.backend.name()).size(11))
                        .padding([4, 10])
                        .style(mono_button_style)
                        .on_press(Message::CycleAiBackend),
                    Space::new().width(Length::Fill),
                    button(text("Salvar").size(11))
                        .padding([4, 10])
                        .style(mono_accent_button_style)
                        .on_press(Message::SaveAiConfig),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            ]
            .spacing(6);

            match self.ai_config.backend {
                AiBackend::Local => {
                    cfg_col = cfg_col.push(
                        text("Modo local instantâneo em Rust (100% offline, zero API).")
                            .size(11)
                            .color(ink_muted),
                    );
                }
                AiBackend::Ollama => {
                    cfg_col = cfg_col
                        .push(
                            text_input("URL Ollama", &self.ai_config.ollama_url)
                                .size(11)
                                .on_input(Message::AiUrlChanged),
                        )
                        .push(
                            text_input("Modelo (ex.: llama3.2:3b)", &self.ai_config.ollama_model)
                                .size(11)
                                .on_input(Message::AiModelChanged),
                        );
                }
                AiBackend::GeminiApi => {
                    cfg_col = cfg_col
                        .push(
                            text_input("Modelo Gemini", &self.ai_config.gemini_model)
                                .size(11)
                                .on_input(Message::AiModelChanged),
                        )
                        .push(
                            row![
                                text_input("Gemini API Key", &self.ai_config.gemini_api_key)
                                    .size(11)
                                    .secure(true)
                                    .on_input(Message::AiKeyChanged),
                                button(text("Colar").size(11))
                                    .padding([5, 8])
                                    .style(mono_button_style)
                                    .on_press(Message::PasteAiKey),
                            ]
                            .spacing(6),
                        );
                }
            }

            col = col.push(
                container(cfg_col)
                    .padding(10)
                    .width(Length::Fill)
                    .style(panel_box_style),
            );
        }

        let quick_prompts = row![
            button(text("Travei na escrita").size(10))
                .padding([4, 8])
                .style(mono_button_style)
                .on_press(Message::QuickUnblockPrompt(String::from(
                    "Travei na escrita, me ajuda a dar um passo de 5 min?"
                ))),
            button(text("Resumo de hoje").size(10))
                .padding([4, 8])
                .style(mono_button_style)
                .on_press(Message::QuickUnblockPrompt(String::from("Como fui hoje?"))),
            button(text("Tô cansado").size(10))
                .padding([4, 8])
                .style(mono_button_style)
                .on_press(Message::QuickUnblockPrompt(String::from(
                    "Tô cansado e sem energia"
                ))),
        ]
        .spacing(6);

        let mut log = column![].spacing(6).width(Length::Fill);
        for (who, body) in &self.chat_history {
            log = log.push(
                column![
                    text(who).size(10).color(ink_muted),
                    text(body).size(12).color(ink_light),
                ]
                .spacing(1),
            );
        }
        if self.chat_waiting {
            log = log.push(text("Daijiro está pensando...").size(11).color(ink_muted));
        }
        if let Some(err) = &self.chat_error {
            log = log.push(text(format!("Nota: {err}")).size(10).color(ink_muted));
        }

        let input_row = row![
            text_input("Pergunte algo ou descreva o travamento...", &self.chat_input)
                .size(12)
                .padding([6, 8])
                .on_input(Message::ChatInputChanged)
                .on_submit(Message::SendChat),
            button(text("Enviar").size(12))
                .padding([6, 12])
                .style(mono_accent_button_style)
                .on_press(Message::SendChat),
        ]
        .spacing(6)
        .width(Length::Fill);

        col.push(quick_prompts)
            .push(
                container(log)
                    .padding(10)
                    .width(Length::Fill)
                    .style(panel_box_style),
            )
            .push(input_row)
            .into()
    }

    fn view_tab_config(&self, ink_light: Color, ink_muted: Color) -> Element<'_, Message> {
        let mut habits_col =
            column![text("Hábitos do Ritual Matinal (3 botões)").size(13).color(ink_light)]
                .spacing(6);
        for i in 0..3 {
            habits_col = habits_col.push(
                text_input(&format!("Hábito {}", i + 1), &self.saved.morning_habits[i])
                    .size(12)
                    .padding([5, 8])
                    .on_input(move |s| Message::HabitLabelChanged(i, s)),
            );
        }
        let habits_box = container(habits_col)
            .padding(12)
            .width(Length::Fill)
            .style(panel_box_style);

        let schedule_box = container(
            column![
                text("Rotina & Temporizador").size(13).color(ink_light),
                row![
                    text(format!(
                        "Encerramento Noturno automático: {:02}:00",
                        self.saved.night_hour
                    ))
                    .size(12)
                    .color(ink_muted),
                    Space::new().width(Length::Fill),
                    button(text("-1h").size(11))
                        .padding([4, 8])
                        .style(mono_button_style)
                        .on_press(Message::AdjustNightHour(-1)),
                    button(text("+1h").size(11))
                        .padding([4, 8])
                        .style(mono_button_style)
                        .on_press(Message::AdjustNightHour(1)),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .width(Length::Fill),
                row![
                    text(format!("Foco padrão: {} min", self.saved.pomo_focus_mins))
                        .size(12)
                        .color(ink_muted),
                    Space::new().width(Length::Fill),
                    button(text("-5m").size(11))
                        .padding([4, 8])
                        .style(mono_button_style)
                        .on_press(Message::AdjustFocusMins(-5)),
                    button(text("+5m").size(11))
                        .padding([4, 8])
                        .style(mono_button_style)
                        .on_press(Message::AdjustFocusMins(5)),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .width(Length::Fill),
                row![
                    text(format!("Pausa padrão: {} min", self.saved.pomo_break_mins))
                        .size(12)
                        .color(ink_muted),
                    Space::new().width(Length::Fill),
                    button(text("-1m").size(11))
                        .padding([4, 8])
                        .style(mono_button_style)
                        .on_press(Message::AdjustBreakMins(-1)),
                    button(text("+1m").size(11))
                        .padding([4, 8])
                        .style(mono_button_style)
                        .on_press(Message::AdjustBreakMins(1)),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .width(Length::Fill),
            ]
            .spacing(8),
        )
        .padding(12)
        .width(Length::Fill)
        .style(panel_box_style);

        let mut backup_col = column![
            text("Backups Locais (.tar.gz)").size(13).color(ink_light),
            text("Backup automático diário ativo em ~/.local/share/daijiro-desk/backups")
                .size(11)
                .color(ink_muted),
            row![
                button(text("Exportar Backup Agora").size(11))
                    .padding([6, 10])
                    .style(mono_accent_button_style)
                    .on_press(Message::ExportBackupNow),
                button(text("Restaurar Último Backup").size(11))
                    .padding([6, 10])
                    .style(mono_button_style)
                    .on_press(Message::RestoreLatestBackup),
            ]
            .spacing(8),
        ]
        .spacing(7);

        if let Some(st) = &self.backup_status {
            backup_col = backup_col.push(text(st).size(11).color(ink_light));
        }

        let backup_box = container(backup_col)
            .padding(12)
            .width(Length::Fill)
            .style(panel_box_style);

        column![habits_box, schedule_box, backup_box]
            .spacing(10)
            .width(Length::Fill)
            .into()
    }
}

fn read_clipboard_text() -> Option<String> {
    for (bin, args) in [
        ("wl-paste", &["--no-newline"][..]),
        ("xclip", &["-o", "-selection", "clipboard"][..]),
    ] {
        if let Ok(out) = Command::new(bin).args(args).output()
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout).to_string();
            if !s.trim().is_empty() {
                return Some(s);
            }
        }
    }
    None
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
