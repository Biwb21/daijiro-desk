mod detector;
mod sound;
mod sprites;
mod storage;

use detector::WindowKind;
use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry};
use iced::widget::{Space, button, column, container, mouse_area, row, text, text_input};
use iced::window;
use iced::{
    Alignment, Border, Color, Element, Font, Length, Point, Rectangle, Renderer, Size,
    Subscription, Task, Theme, time,
};
use sound::Sfx;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;
use storage::{AppData, format_minutes, format_mmss};

const LOCK_PATH: &str = "/tmp/daijiro-desk.lock";
const WINDOW_W: f32 = 276.0;
const WINDOW_H: f32 = 456.0;

// Paleta monocromática de contraste suave (papel quente + grafite fosco)
const CREAM_ACCENT: Color = Color::from_rgb(0.84, 0.83, 0.78);
const CREAM_HOVER: Color = Color::from_rgb(0.91, 0.90, 0.86);
const CREAM_PRESS: Color = Color::from_rgb(0.75, 0.74, 0.70);
const INK_LIGHT: Color = Color::from_rgb(0.92, 0.91, 0.88);
const INK_MUTED: Color = Color::from_rgb(0.65, 0.64, 0.61);
const INK_QUIET: Color = Color::from_rgba(0.84, 0.83, 0.79, 0.58);

#[derive(Debug, Clone, PartialEq, Eq)]
enum CardState {
    Idle,
    ConfigurandoFoco,
    FocoAtivo {
        task: String,
        focus_mins: u64,
        break_mins: u64,
        total_secs: u64,
        accumulated_secs: u64,
        started_unix: u64,
        paused: bool,
        controls_open: bool,
    },
    Pausa {
        total_secs: u64,
        started_unix: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenMenu {
    None,
    Focus,
    Break,
}

/// Micro-ações espontâneas para o Daijiro parecer vivo sem gerar distrações.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LifeAction {
    Blink,
    LookAround,
    Yawn,
    Stretch,
    Groom,
    Doze,
    HappyPurr,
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

    sound::init_sfx();

    let result = iced::daemon(DaijiroDesk::new, DaijiroDesk::update, DaijiroDesk::view)
        .title(DaijiroDesk::title)
        .subscription(DaijiroDesk::subscription)
        .style(DaijiroDesk::style)
        .run();

    release_lock();
    if result.is_ok() {
        std::process::exit(0);
    }
    result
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
                        Size::new(px + 0.35, px + 0.35),
                        color,
                    );
                }
            }
        }
        vec![frame.into_geometry()]
    }
}

/// Palco circular com anel segmentado estilo 8-bit (24 blocos pixelados) ao redor do Daijiro 32x32.
struct RingStageCanvas {
    grid: &'static [&'static str; 32],
    ratio: f32,
    is_break: bool,
    pulse_on: bool,
}

impl<Message> canvas::Program<Message> for RingStageCanvas {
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
        let cx = bounds.width * 0.5;
        let cy = bounds.height * 0.5;
        let outer_r = bounds.width.min(bounds.height) * 0.44;
        let inner_r = outer_r - 11.0;

        // Fundo circular estilo papel / e-ink atrás do Daijiro
        let disc = canvas::Path::circle(Point::new(cx, cy), inner_r);
        frame.fill(&disc, sprites::STAGE_BG);
        frame.stroke(
            &disc,
            canvas::Stroke::default()
                .with_width(1.5)
                .with_color(Color::from_rgba(0.18, 0.19, 0.22, 0.45)),
        );

        // 24 segmentos pixelados estilo 8-bit ao redor do círculo (começando às 12h, sentido horário)
        const SEGMENTS: usize = 24;
        let clamped = self.ratio.clamp(0.0, 1.0);
        let lit_count = if self.is_break {
            ((1.0 - clamped) * SEGMENTS as f32).ceil() as usize
        } else {
            (clamped * SEGMENTS as f32).round() as usize
        };

        let dim_col = Color::from_rgba(0.84, 0.83, 0.78, 0.16);
        let lit_col = if self.is_break {
            Color::from_rgb(0.90, 0.88, 0.82)
        } else {
            CREAM_ACCENT
        };

        for i in 0..SEGMENTS {
            let angle = -std::f32::consts::FRAC_PI_2
                + (i as f32 / SEGMENTS as f32) * std::f32::consts::TAU;
            let sx = (cx + angle.cos() * outer_r).round();
            let sy = (cy + angle.sin() * outer_r).round();

            let is_lit = i < lit_count;
            let is_head = !self.is_break && i == lit_count && clamped < 1.0;
            let (col, sz) = if is_lit {
                (lit_col, 6.0_f32)
            } else if is_head && self.pulse_on {
                (CREAM_HOVER, 6.0_f32)
            } else {
                (dim_col, 4.0_f32)
            };

            frame.fill_rectangle(
                Point::new(sx - sz * 0.5, sy - sz * 0.5),
                Size::new(sz, sz),
                col,
            );
        }

        // Daijiro 32x32 centralizado dentro do círculo (escala inteira 3x = 96x96)
        let sprite_px = 3.0_f32;
        let sprite_size = sprite_px * 32.0;
        let ox = (cx - sprite_size * 0.5).round();
        let oy = (cy - sprite_size * 0.5 + 2.0).round();

        for (y, row) in self.grid.iter().enumerate() {
            for (x, ch) in row.bytes().enumerate() {
                if let Some(color) = sprites::palette(ch) {
                    frame.fill_rectangle(
                        Point::new(ox + x as f32 * sprite_px, oy + y as f32 * sprite_px),
                        Size::new(sprite_px + 0.25, sprite_px + 0.25),
                        color,
                    );
                }
            }
        }

        vec![frame.into_geometry()]
    }
}

struct DaijiroDesk {
    window_id: Option<window::Id>,
    watcher: Arc<AtomicU8>,
    running: Arc<AtomicBool>,
    data: AppData,
    state: CardState,

    task_input: String,
    open_menu: OpenMenu,
    custom_focus_input: String,
    custom_break_input: String,

    current_window_kind: WindowKind,
    current_hour: u8,
    anim_tick: usize,
    pet_ticks_left: u8,
    pet_streak: u8,
    pet_streak_cooldown: u8,
    life_action: Option<(LifeAction, u8)>,
    next_life_secs: u64,
    rng_state: u64,
    last_tick_unix: u64,
    clock_check_counter: u64,
}

#[derive(Debug, Clone)]
enum Message {
    TickAnim,
    TickSecond,
    WindowClosed(window::Id),
    DragCard,
    ToggleAlwaysOnTop,
    ShowSystemMenu,
    ToggleTitlebar,
    MinimizeToBackground,
    ToggleMute,
    CloseApp,
    PetDaijiro,

    OpenConfig,
    CancelConfig,
    TaskInputChanged(String),
    ToggleFocusMenu,
    ToggleBreakMenu,
    SelectFocusMins(u64),
    SelectBreakMins(u64),
    CustomFocusChanged(String),
    CustomBreakChanged(String),
    ApplyCustomFocus,
    ApplyCustomBreak,
    StartFocus,

    ToggleFocusControls,
    ToggleFocusPause,
    EndFocusEarly,
    SkipBreak,
    FinishBreak,
}

impl DaijiroDesk {
    fn new() -> (Self, Task<Message>) {
        let data = storage::load();
        let watcher = Arc::new(AtomicU8::new(WindowKind::General as u8));
        let running = Arc::new(AtomicBool::new(true));
        detector::spawn_detector_thread(Arc::clone(&watcher), Arc::clone(&running));

        let level = if data.always_on_top {
            window::Level::AlwaysOnTop
        } else {
            window::Level::Normal
        };

        let (id, open_task) = window::open(window::Settings {
            size: Size::new(WINDOW_W, WINDOW_H),
            decorations: false,
            transparent: true,
            resizable: false,
            minimizable: true,
            closeable: true,
            exit_on_close_request: false,
            level,
            icon: daijiro_window_icon(),
            ..window::Settings::default()
        });
        if data.always_on_top {
            detector::set_always_on_top("Daijiro Desk", true);
        }

        let app = Self {
            window_id: Some(id),
            watcher,
            running,
            data,
            state: CardState::Idle,
            task_input: String::new(),
            open_menu: OpenMenu::None,
            custom_focus_input: String::new(),
            custom_break_input: String::new(),
            current_window_kind: WindowKind::General,
            current_hour: storage::current_local_hour(),
            anim_tick: 0,
            pet_ticks_left: 0,
            pet_streak: 0,
            pet_streak_cooldown: 0,
            life_action: None,
            next_life_secs: 9,
            rng_state: storage::now_unix_secs() ^ 0x5A17_9E37_79B9_7F4A,
            last_tick_unix: storage::now_unix_secs(),
            clock_check_counter: 0,
        };

        (app, open_task.discard())
    }

    fn title(&self, _id: window::Id) -> String {
        String::from("Daijiro Desk")
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch(vec![
            window::close_requests().map(|_| Message::CloseApp),
            window::close_events().map(Message::WindowClosed),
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

    fn shutdown_cleanly(&mut self) -> Task<Message> {
        if let CardState::FocoAtivo {
            accumulated_secs,
            started_unix,
            paused,
            ..
        } = &self.state
        {
            let now = storage::now_unix_secs();
            let elapsed = if *paused {
                *accumulated_secs
            } else {
                accumulated_secs.saturating_add(now.saturating_sub(*started_unix))
            };
            let mins = elapsed / 60;
            if mins > 0 {
                self.data.ensure_today();
                self.data.add_today_minutes(mins);
            }
        }
        storage::save(&self.data);
        self.running.store(false, Ordering::Relaxed);
        release_lock();
        if let Some(id) = self.window_id.take() {
            Task::batch([window::close(id), iced::exit()])
        } else {
            iced::exit()
        }
    }

    fn next_rand(&mut self) -> u64 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.rng_state >> 16
    }

    fn trigger_spontaneous_life(&mut self) {
        let r = self.next_rand();
        match &self.state {
            CardState::Idle => {
                let (action, ticks) = match r % 6 {
                    0 => (LifeAction::Blink, 8),
                    1 => (LifeAction::LookAround, 15),
                    2 => (LifeAction::Yawn, 12),
                    3 => (LifeAction::Stretch, 12),
                    4 => (LifeAction::Groom, 14),
                    _ => (LifeAction::Doze, 18),
                };
                self.life_action = Some((action, ticks));
                self.next_life_secs = 10 + (self.next_rand() % 14);
            }
            CardState::Pausa { .. } => {
                let (action, ticks) = match r % 4 {
                    0 => (LifeAction::Stretch, 14),
                    1 => (LifeAction::Yawn, 12),
                    2 => (LifeAction::LookAround, 14),
                    _ => (LifeAction::Doze, 16),
                };
                self.life_action = Some((action, ticks));
                self.next_life_secs = 12 + (self.next_rand() % 12);
            }
            CardState::FocoAtivo { paused: false, .. } => {
                // Durante foco ativo: apenas um gesto ultra-discreto e silencioso de vez em quando
                let (action, ticks) = if r % 2 == 0 {
                    (LifeAction::Blink, 6)
                } else {
                    (LifeAction::LookAround, 8)
                };
                self.life_action = Some((action, ticks));
                self.next_life_secs = 32 + (self.next_rand() % 24);
            }
            _ => {
                self.next_life_secs = 14;
            }
        }
    }

    fn current_sprite_grid(&self) -> &'static [&'static str; 32] {
        let frames: &[[&str; 32]] = if self.pet_ticks_left > 0 {
            sprites::PETTING
        } else if let Some((action, _)) = self.life_action {
            match action {
                LifeAction::Blink => sprites::BLINK,
                LifeAction::LookAround => sprites::LOOK_AROUND,
                LifeAction::Yawn => sprites::YAWN,
                LifeAction::Stretch => sprites::STRETCH,
                LifeAction::Groom => sprites::BREAK,
                LifeAction::Doze => sprites::DOZE,
                LifeAction::HappyPurr => sprites::HAPPY_PURR,
            }
        } else {
            match &self.state {
                CardState::Idle | CardState::ConfigurandoFoco => {
                    if self.current_hour < 12 {
                        sprites::IDLE
                    } else {
                        sprites::IDLE_CALM
                    }
                }
                CardState::FocoAtivo { paused, .. } => {
                    if *paused {
                        sprites::IDLE_CALM
                    } else {
                        match self.current_window_kind {
                            WindowKind::Writing => sprites::WRITING,
                            WindowKind::Reading => sprites::READING,
                            _ => sprites::FOCUSING,
                        }
                    }
                }
                CardState::Pausa { .. } => sprites::BREAK,
            }
        };
        &frames[self.anim_tick % frames.len()]
    }

    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::TickAnim => {
                self.anim_tick = self.anim_tick.wrapping_add(1);
                if self.pet_ticks_left > 0 {
                    self.pet_ticks_left -= 1;
                }
                if let Some((act, left)) = self.life_action {
                    if left <= 1 {
                        self.life_action = None;
                    } else {
                        self.life_action = Some((act, left - 1));
                    }
                }
                let raw = WindowKind::from_u8(self.watcher.load(Ordering::Relaxed));
                if raw != WindowKind::Ignored {
                    self.current_window_kind = raw;
                }
                Task::none()
            }

            Message::TickSecond => {
                let now = storage::now_unix_secs();
                let delta = now.saturating_sub(self.last_tick_unix);
                self.last_tick_unix = now;

                if delta > 15 {
                    self.current_hour = storage::current_local_hour();
                    if self.data.ensure_today() {
                        storage::save(&self.data);
                    }
                    if self.data.always_on_top {
                        detector::set_always_on_top("Daijiro Desk", true);
                    }
                }

                if self.pet_streak_cooldown > 0 {
                    self.pet_streak_cooldown -= 1;
                    if self.pet_streak_cooldown == 0 {
                        self.pet_streak = 0;
                    }
                }

                if self.pet_ticks_left == 0 && self.life_action.is_none() {
                    if self.next_life_secs <= 1 {
                        self.trigger_spontaneous_life();
                    } else {
                        self.next_life_secs -= 1;
                    }
                }

                self.clock_check_counter += 1;
                if self.clock_check_counter >= 30 {
                    self.clock_check_counter = 0;
                    self.current_hour = storage::current_local_hour();
                    if self.data.ensure_today() {
                        storage::save(&self.data);
                    }
                }

                let transition = match &self.state {
                    CardState::FocoAtivo {
                        focus_mins,
                        break_mins,
                        total_secs,
                        accumulated_secs,
                        started_unix,
                        paused: false,
                        ..
                    } => {
                        let elapsed =
                            accumulated_secs.saturating_add(now.saturating_sub(*started_unix));
                        if elapsed >= *total_secs {
                            Some((*focus_mins, *break_mins))
                        } else {
                            None
                        }
                    }
                    _ => None,
                };

                if let Some((completed_mins, break_mins)) = transition {
                    self.data.ensure_today();
                    self.data.add_today_minutes(completed_mins);
                    storage::save(&self.data);
                    sound::play(Sfx::Complete, self.data.muted);

                    if break_mins > 0 {
                        self.state = CardState::Pausa {
                            total_secs: break_mins * 60,
                            started_unix: now,
                        };
                    } else {
                        self.state = CardState::Idle;
                    }
                    return Task::none();
                }

                let break_done = match &self.state {
                    CardState::Pausa {
                        total_secs,
                        started_unix,
                    } => now.saturating_sub(*started_unix) >= *total_secs,
                    _ => false,
                };
                if break_done {
                    sound::play(Sfx::Start, self.data.muted);
                    self.state = CardState::Idle;
                }

                Task::none()
            }

            Message::WindowClosed(_) | Message::CloseApp => self.shutdown_cleanly(),

            Message::DragCard => {
                if let Some(id) = self.window_id {
                    window::drag(id)
                } else {
                    Task::none()
                }
            }

            Message::ToggleAlwaysOnTop => {
                // No GNOME Wayland, o Mutter bloqueia AlwaysOnTop automático:
                // abrimos o menu nativo do sistema direto no cursor ("Sempre no topo").
                if detector::is_gnome_wayland() {
                    if let Some(id) = self.window_id {
                        return window::show_system_menu(id);
                    }
                    return Task::none();
                }
                self.data.always_on_top = !self.data.always_on_top;
                storage::save(&self.data);
                detector::set_always_on_top("Daijiro Desk", self.data.always_on_top);
                if let Some(id) = self.window_id {
                    let level = if self.data.always_on_top {
                        window::Level::AlwaysOnTop
                    } else {
                        window::Level::Normal
                    };
                    window::set_level(id, level)
                } else {
                    Task::none()
                }
            }

            Message::ShowSystemMenu => {
                if let Some(id) = self.window_id {
                    window::show_system_menu(id)
                } else {
                    Task::none()
                }
            }

            Message::ToggleTitlebar => {
                if let Some(id) = self.window_id {
                    window::toggle_decorations(id)
                } else {
                    Task::none()
                }
            }

            Message::MinimizeToBackground => {
                if let Some(id) = self.window_id {
                    window::minimize(id, true)
                } else {
                    Task::none()
                }
            }

            Message::ToggleMute => {
                self.data.muted = !self.data.muted;
                storage::save(&self.data);
                Task::none()
            }

            Message::PetDaijiro => {
                self.pet_streak = self.pet_streak.saturating_add(1);
                self.pet_streak_cooldown = 4;
                if self.pet_streak >= 3 {
                    self.pet_streak = 0;
                    self.pet_ticks_left = 0;
                    self.life_action = Some((LifeAction::HappyPurr, 14));
                    sound::play(Sfx::Complete, self.data.muted);
                } else {
                    self.life_action = None;
                    self.pet_ticks_left = 10;
                    sound::play(Sfx::Pet, self.data.muted);
                }
                Task::none()
            }

            Message::OpenConfig => {
                self.open_menu = OpenMenu::None;
                self.custom_focus_input.clear();
                self.custom_break_input.clear();
                self.state = CardState::ConfigurandoFoco;
                Task::none()
            }

            Message::CancelConfig => {
                self.open_menu = OpenMenu::None;
                self.state = CardState::Idle;
                Task::none()
            }

            Message::TaskInputChanged(s) => {
                self.task_input = s;
                Task::none()
            }

            Message::ToggleFocusMenu => {
                self.open_menu = if self.open_menu == OpenMenu::Focus {
                    OpenMenu::None
                } else {
                    OpenMenu::Focus
                };
                Task::none()
            }

            Message::ToggleBreakMenu => {
                self.open_menu = if self.open_menu == OpenMenu::Break {
                    OpenMenu::None
                } else {
                    OpenMenu::Break
                };
                Task::none()
            }

            Message::SelectFocusMins(m) => {
                self.data.focus_mins = m.clamp(1, 180);
                self.open_menu = OpenMenu::None;
                storage::save(&self.data);
                Task::none()
            }

            Message::SelectBreakMins(m) => {
                self.data.break_mins = m.clamp(0, 60);
                self.open_menu = OpenMenu::None;
                storage::save(&self.data);
                Task::none()
            }

            Message::CustomFocusChanged(s) => {
                self.custom_focus_input = s.chars().filter(|c| c.is_ascii_digit()).take(3).collect();
                Task::none()
            }

            Message::CustomBreakChanged(s) => {
                self.custom_break_input = s.chars().filter(|c| c.is_ascii_digit()).take(2).collect();
                Task::none()
            }

            Message::ApplyCustomFocus => {
                if let Ok(n) = self.custom_focus_input.trim().parse::<u64>()
                    && n >= 1
                {
                    self.data.focus_mins = n.clamp(1, 180);
                    self.custom_focus_input.clear();
                    self.open_menu = OpenMenu::None;
                    storage::save(&self.data);
                }
                Task::none()
            }

            Message::ApplyCustomBreak => {
                if let Ok(n) = self.custom_break_input.trim().parse::<u64>() {
                    self.data.break_mins = n.clamp(0, 60);
                    self.custom_break_input.clear();
                    self.open_menu = OpenMenu::None;
                    storage::save(&self.data);
                }
                Task::none()
            }

            Message::StartFocus => {
                let now = storage::now_unix_secs();
                let focus_mins = self.data.focus_mins;
                let break_mins = self.data.break_mins;
                self.open_menu = OpenMenu::None;
                self.state = CardState::FocoAtivo {
                    task: self.task_input.trim().to_string(),
                    focus_mins,
                    break_mins,
                    total_secs: focus_mins * 60,
                    accumulated_secs: 0,
                    started_unix: now,
                    paused: false,
                    controls_open: false,
                };
                sound::play(Sfx::Start, self.data.muted);
                storage::save(&self.data);
                Task::none()
            }

            Message::ToggleFocusControls => {
                if let CardState::FocoAtivo { controls_open, .. } = &mut self.state {
                    *controls_open = !*controls_open;
                }
                Task::none()
            }

            Message::ToggleFocusPause => {
                let now = storage::now_unix_secs();
                if let CardState::FocoAtivo {
                    accumulated_secs,
                    started_unix,
                    paused,
                    ..
                } = &mut self.state
                {
                    if *paused {
                        *started_unix = now;
                        *paused = false;
                    } else {
                        *accumulated_secs =
                            accumulated_secs.saturating_add(now.saturating_sub(*started_unix));
                        *paused = true;
                    }
                }
                Task::none()
            }

            Message::EndFocusEarly => {
                let now = storage::now_unix_secs();
                if let CardState::FocoAtivo {
                    accumulated_secs,
                    started_unix,
                    paused,
                    ..
                } = &self.state
                {
                    let elapsed = if *paused {
                        *accumulated_secs
                    } else {
                        accumulated_secs.saturating_add(now.saturating_sub(*started_unix))
                    };
                    let mins = elapsed / 60;
                    if mins > 0 {
                        self.data.ensure_today();
                        self.data.add_today_minutes(mins);
                        storage::save(&self.data);
                    }
                }
                self.state = CardState::Idle;
                Task::none()
            }

            Message::SkipBreak | Message::FinishBreak => {
                self.state = CardState::Idle;
                Task::none()
            }
        }
    }

    fn view(&self, _id: window::Id) -> Element<'_, Message> {
        // Contraste de respiração entre FocoAtivo (discreto) e Pausa (contorno creme aquecido)
        let (card_bg, border_col, border_w, card_pad) = match &self.state {
            CardState::FocoAtivo {
                controls_open: false,
                ..
            } => (
                Color::from_rgba(0.09, 0.10, 0.12, 0.93),
                Color::from_rgba(0.84, 0.83, 0.78, 0.16),
                1.0,
                8,
            ),
            CardState::Pausa { .. } => (
                Color::from_rgba(0.12, 0.13, 0.15, 0.97),
                Color::from_rgba(0.90, 0.88, 0.82, 0.65),
                1.6,
                10,
            ),
            _ => (
                Color::from_rgba(0.11, 0.12, 0.14, 0.96),
                Color::from_rgba(0.84, 0.83, 0.78, 0.28),
                1.2,
                10,
            ),
        };

        let card_width: f32 = match &self.state {
            CardState::FocoAtivo {
                controls_open: false,
                ..
            } => 180.0,
            CardState::FocoAtivo {
                controls_open: true,
                ..
            } => 232.0,
            CardState::Idle => 216.0,
            CardState::Pausa { .. } => 226.0,
            CardState::ConfigurandoFoco => 258.0,
        };

        let inner: Element<'_, Message> = match &self.state {
            CardState::Idle => self.view_idle(),
            CardState::ConfigurandoFoco => self.view_config(),
            CardState::FocoAtivo {
                task,
                total_secs,
                accumulated_secs,
                started_unix,
                paused,
                controls_open,
                ..
            } => self.view_focus(
                task,
                *total_secs,
                *accumulated_secs,
                *started_unix,
                *paused,
                *controls_open,
            ),
            CardState::Pausa {
                total_secs,
                started_unix,
            } => self.view_break(*total_secs, *started_unix),
        };

        let card = container(inner)
            .padding(card_pad)
            .width(Length::Fixed(card_width))
            .style(move |_theme| container::Style {
                background: Some(card_bg.into()),
                border: Border {
                    radius: 16.0.into(),
                    width: border_w,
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

    /// Barra superior ultra-silenciosa com ícones uniformes (✥, ▲, ♪, _, ×).
    fn window_controls<'a>(&'a self, label: Option<String>, mono_label: bool) -> Element<'a, Message> {
        let drag_btn = mouse_area(
            container(text("✥").size(10).color(INK_QUIET))
                .width(Length::Fixed(22.0))
                .height(Length::Fixed(20.0))
                .align_x(Alignment::Center)
                .align_y(Alignment::Center)
                .style(ghost_drag_style),
        )
        .on_press(Message::DragCard)
        .on_right_press(Message::ShowSystemMenu);

        let mut r = row![drag_btn]
            .spacing(3)
            .align_y(Alignment::Center)
            .width(Length::Fill);

        if let Some(lbl) = label {
            let t = if mono_label {
                text(lbl).size(11).font(Font::MONOSPACE).color(INK_LIGHT)
            } else {
                text(lbl).size(11).color(INK_LIGHT)
            };
            r = r.push(t);
        }

        let icon_btn = |glyph: &'static str, active: bool, msg: Message| {
            button(
                container(text(glyph).size(10))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
            )
            .width(Length::Fixed(22.0))
            .height(Length::Fixed(20.0))
            .padding(0)
            .style(if active {
                ghost_icon_active_style
            } else {
                ghost_icon_button_style
            })
            .on_press(msg)
        };

        r.push(Space::new().width(Length::Fill))
            .push(
                mouse_area(icon_btn("▲", self.data.always_on_top, Message::ToggleAlwaysOnTop))
                    .on_right_press(Message::ToggleTitlebar),
            )
            .push(icon_btn(
                if self.data.muted { "×♪" } else { "♪" },
                false,
                Message::ToggleMute,
            ))
            .push(icon_btn("_", false, Message::MinimizeToBackground))
            .push(icon_btn("×", false, Message::CloseApp))
            .into()
    }

    /// Palco estilo papel / e-ink com moldura dupla suave (usado no estado Idle).
    fn eink_stage<'a>(&'a self, size: f32, on_press: Message) -> Element<'a, Message> {
        let sprite = canvas::Canvas::new(SpriteCanvas {
            grid: self.current_sprite_grid(),
        })
        .width(Length::Fixed(size))
        .height(Length::Fixed(size));

        let inner_frame = container(sprite).padding(1).style(eink_inner_frame_style);
        let outer_bezel = container(inner_frame).padding(3).style(eink_outer_bezel_style);

        mouse_area(outer_bezel).on_press(on_press).into()
    }

    /// Palco circular com anel segmentado 8-bit ao redor do Daijiro (usado em FocoAtivo e Pausa).
    fn ring_stage<'a>(&'a self, ratio: f32, is_break: bool, on_press: Message) -> Element<'a, Message> {
        let ring = canvas::Canvas::new(RingStageCanvas {
            grid: self.current_sprite_grid(),
            ratio,
            is_break,
            pulse_on: (self.anim_tick / 3) % 2 == 0,
        })
        .width(Length::Fixed(156.0))
        .height(Length::Fixed(156.0));

        mouse_area(ring).on_press(on_press).into()
    }

    fn view_idle(&self) -> Element<'_, Message> {
        let top = self.window_controls(None, false);
        let stage = self.eink_stage(128.0, Message::PetDaijiro);

        let focus_btn = button(
            container(text("Focar").size(13))
                .width(Length::Fill)
                .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .padding([7, 12])
        .style(mono_accent_button_style)
        .on_press(Message::OpenConfig);

        let footer = text(format!("Hoje: {}", format_minutes(self.data.today_minutes())))
            .size(11)
            .font(Font::MONOSPACE)
            .color(INK_MUTED);

        column![top, stage, focus_btn, footer]
            .spacing(8)
            .align_x(Alignment::Center)
            .width(Length::Fill)
            .into()
    }

    fn view_config(&self) -> Element<'_, Message> {
        let top = self.window_controls(Some(String::from("Novo foco")), false);

        let task_field = text_input("No que você vai focar agora?", &self.task_input)
            .size(12)
            .padding([6, 8])
            .on_input(Message::TaskInputChanged)
            .on_submit(Message::StartFocus);

        let focus_arrow = if self.open_menu == OpenMenu::Focus {
            "▴"
        } else {
            "▾"
        };
        let focus_row = row![
            text("Foco").size(12).color(INK_MUTED),
            Space::new().width(Length::Fill),
            button(
                text(format!("{} min {focus_arrow}", self.data.focus_mins))
                    .size(11)
                    .font(Font::MONOSPACE)
            )
            .padding([4, 10])
            .style(if self.open_menu == OpenMenu::Focus {
                mono_accent_button_style
            } else {
                mono_button_style
            })
            .on_press(Message::ToggleFocusMenu),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill);

        let break_arrow = if self.open_menu == OpenMenu::Break {
            "▴"
        } else {
            "▾"
        };
        let break_label = if self.data.break_mins == 0 {
            format!("Sem pausa {break_arrow}")
        } else {
            format!("{} min {break_arrow}", self.data.break_mins)
        };
        let break_row = row![
            text("Pausa").size(12).color(INK_MUTED),
            Space::new().width(Length::Fill),
            button(text(break_label).size(11).font(Font::MONOSPACE))
                .padding([4, 10])
                .style(if self.open_menu == OpenMenu::Break {
                    mono_accent_button_style
                } else {
                    mono_button_style
                })
                .on_press(Message::ToggleBreakMenu),
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill);

        let mut col = column![top, task_field, focus_row]
            .spacing(8)
            .width(Length::Fill);

        if self.open_menu == OpenMenu::Focus {
            let mut r1 = row![].spacing(4).width(Length::Fill);
            for m in [10u64, 15, 20, 25] {
                r1 = r1.push(
                    button(text(format!("{m}m")).size(10).font(Font::MONOSPACE))
                        .width(Length::FillPortion(1))
                        .padding([4, 4])
                        .style(if self.data.focus_mins == m {
                            mono_accent_button_style
                        } else {
                            mono_button_style
                        })
                        .on_press(Message::SelectFocusMins(m)),
                );
            }
            let mut r2 = row![].spacing(4).width(Length::Fill);
            for m in [30u64, 45, 60] {
                r2 = r2.push(
                    button(text(format!("{m}m")).size(10).font(Font::MONOSPACE))
                        .width(Length::FillPortion(1))
                        .padding([4, 4])
                        .style(if self.data.focus_mins == m {
                            mono_accent_button_style
                        } else {
                            mono_button_style
                        })
                        .on_press(Message::SelectFocusMins(m)),
                );
            }
            let custom = row![
                text_input("Personalizado (min)", &self.custom_focus_input)
                    .size(11)
                    .padding([4, 6])
                    .on_input(Message::CustomFocusChanged)
                    .on_submit(Message::ApplyCustomFocus),
                button(text("OK").size(10))
                    .padding([4, 8])
                    .style(mono_button_style)
                    .on_press(Message::ApplyCustomFocus),
            ]
            .spacing(4)
            .width(Length::Fill);

            col = col.push(
                container(column![r1, r2, custom].spacing(5))
                    .padding(7)
                    .width(Length::Fill)
                    .style(subtle_pill_style),
            );
        }

        col = col.push(break_row);

        if self.open_menu == OpenMenu::Break {
            let mut r1 = row![].spacing(4).width(Length::Fill);
            for (m, lbl) in [(0u64, "Sem"), (5, "5m"), (10, "10m"), (15, "15m"), (20, "20m")] {
                r1 = r1.push(
                    button(text(lbl).size(10).font(Font::MONOSPACE))
                        .width(Length::FillPortion(1))
                        .padding([4, 2])
                        .style(if self.data.break_mins == m {
                            mono_accent_button_style
                        } else {
                            mono_button_style
                        })
                        .on_press(Message::SelectBreakMins(m)),
                );
            }
            let custom = row![
                text_input("Personalizado (min)", &self.custom_break_input)
                    .size(11)
                    .padding([4, 6])
                    .on_input(Message::CustomBreakChanged)
                    .on_submit(Message::ApplyCustomBreak),
                button(text("OK").size(10))
                    .padding([4, 8])
                    .style(mono_button_style)
                    .on_press(Message::ApplyCustomBreak),
            ]
            .spacing(4)
            .width(Length::Fill);

            col = col.push(
                container(column![r1, custom].spacing(5))
                    .padding(7)
                    .width(Length::Fill)
                    .style(subtle_pill_style),
            );
        }

        let actions = row![
            button(text("Voltar").size(11))
                .padding([6, 10])
                .style(mono_button_style)
                .on_press(Message::CancelConfig),
            button(
                container(text("Começar").size(12))
                    .width(Length::Fill)
                    .align_x(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([6, 10])
            .style(mono_accent_button_style)
            .on_press(Message::StartFocus),
        ]
        .spacing(6)
        .width(Length::Fill);

        col.push(actions).into()
    }

    fn view_focus<'a>(
        &'a self,
        task: &'a str,
        total_secs: u64,
        accumulated_secs: u64,
        started_unix: u64,
        paused: bool,
        controls_open: bool,
    ) -> Element<'a, Message> {
        let now = storage::now_unix_secs();
        let elapsed = if paused {
            accumulated_secs
        } else {
            accumulated_secs.saturating_add(now.saturating_sub(started_unix))
        };
        let remaining = total_secs.saturating_sub(elapsed);
        let ratio = if total_secs > 0 {
            (elapsed as f32 / total_secs as f32).clamp(0.0, 1.0)
        } else {
            1.0
        };

        // Progresso de 2px embutido diretamente na base da moldura do Daijiro
        let stage = self.ring_stage(ratio, false, Message::ToggleFocusControls);

        let timer_text = if paused {
            format!("{} · pausado", format_mmss(remaining))
        } else {
            format_mmss(remaining)
        };

        let mut col = column![
            stage,
            mouse_area(
                text(timer_text)
                    .size(10)
                    .font(Font::MONOSPACE)
                    .color(INK_QUIET)
            )
            .on_press(Message::ToggleFocusControls),
        ]
        .spacing(5)
        .align_x(Alignment::Center)
        .width(Length::Fill);

        if controls_open {
            if !task.is_empty() {
                col = col.push(text(task).size(11).color(INK_LIGHT));
            }
            let ctrl_row = row![
                button(text(if paused { "Retomar" } else { "Pausar" }).size(10))
                    .width(Length::FillPortion(1))
                    .padding([4, 6])
                    .style(mono_button_style)
                    .on_press(Message::ToggleFocusPause),
                button(text("Encerrar").size(10))
                    .width(Length::FillPortion(1))
                    .padding([4, 6])
                    .style(mono_button_style)
                    .on_press(Message::EndFocusEarly),
            ]
            .spacing(5)
            .width(Length::Fill);

            let win_row = self.window_controls(None, false);
            col = col.push(ctrl_row).push(win_row);
        }

        col.into()
    }

    fn view_break(&self, total_secs: u64, started_unix: u64) -> Element<'_, Message> {
        let now = storage::now_unix_secs();
        let elapsed = now.saturating_sub(started_unix);
        let remaining = total_secs.saturating_sub(elapsed);
        let ratio = if total_secs > 0 {
            (elapsed as f32 / total_secs as f32).clamp(0.0, 1.0)
        } else {
            1.0
        };

        let top = self.window_controls(Some(format!("Pausa {}", format_mmss(remaining))), true);
        let stage = self.ring_stage(ratio, true, Message::PetDaijiro);

        let actions = row![
            button(text("Pular pausa").size(11))
                .width(Length::FillPortion(1))
                .padding([5, 6])
                .style(mono_button_style)
                .on_press(Message::SkipBreak),
            button(text("Concluir").size(11))
                .width(Length::FillPortion(1))
                .padding([5, 6])
                .style(mono_accent_button_style)
                .on_press(Message::FinishBreak),
        ]
        .spacing(6)
        .width(Length::Fill);

        column![top, stage, actions]
            .spacing(8)
            .align_x(Alignment::Center)
            .width(Length::Fill)
            .into()
    }
}

fn eink_outer_bezel_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Color::from_rgb(0.08, 0.09, 0.11).into()),
        border: Border {
            radius: 12.0.into(),
            width: 1.0,
            color: Color::from_rgba(0.84, 0.83, 0.78, 0.28),
        },
        ..Default::default()
    }
}

fn eink_inner_frame_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(sprites::STAGE_BG.into()),
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: Color::from_rgba(0.18, 0.19, 0.22, 0.35),
        },
        ..Default::default()
    }
}

fn ghost_drag_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Color::TRANSPARENT.into()),
        border: Border {
            radius: 6.0.into(),
            width: 1.0,
            color: Color::from_rgba(0.84, 0.83, 0.78, 0.12),
        },
        ..Default::default()
    }
}

fn ghost_icon_button_style(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, txt, border) = match status {
        button::Status::Hovered => (
            Color::from_rgba(0.84, 0.83, 0.78, 0.14),
            INK_LIGHT,
            Color::from_rgba(0.84, 0.83, 0.78, 0.28),
        ),
        button::Status::Pressed => (
            Color::from_rgba(0.84, 0.83, 0.78, 0.08),
            INK_MUTED,
            Color::from_rgba(0.84, 0.83, 0.78, 0.20),
        ),
        _ => (
            Color::TRANSPARENT,
            INK_QUIET,
            Color::from_rgba(0.84, 0.83, 0.78, 0.10),
        ),
    };
    button::Style {
        background: Some(bg.into()),
        text_color: txt,
        border: Border {
            radius: 6.0.into(),
            width: 1.0,
            color: border,
        },
        ..Default::default()
    }
}

fn ghost_icon_active_style(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgba(0.84, 0.83, 0.78, 0.24),
        _ => Color::from_rgba(0.84, 0.83, 0.78, 0.15),
    };
    button::Style {
        background: Some(bg.into()),
        text_color: CREAM_HOVER,
        border: Border {
            radius: 6.0.into(),
            width: 1.0,
            color: Color::from_rgba(0.88, 0.87, 0.82, 0.55),
        },
        ..Default::default()
    }
}

fn subtle_pill_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Color::from_rgba(0.15, 0.16, 0.19, 0.94).into()),
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: Color::from_rgba(0.80, 0.79, 0.75, 0.18),
        },
        ..Default::default()
    }
}

fn mono_button_style(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb(0.26, 0.27, 0.31),
        button::Status::Pressed => Color::from_rgb(0.19, 0.20, 0.23),
        _ => Color::from_rgb(0.20, 0.21, 0.25),
    };
    button::Style {
        background: Some(bg.into()),
        text_color: INK_LIGHT,
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: Color::from_rgba(0.82, 0.81, 0.77, 0.20),
        },
        ..Default::default()
    }
}

fn mono_accent_button_style(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => CREAM_HOVER,
        button::Status::Pressed => CREAM_PRESS,
        _ => CREAM_ACCENT,
    };
    button::Style {
        background: Some(bg.into()),
        text_color: Color::from_rgb(0.10, 0.11, 0.13),
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: Color::from_rgb(0.94, 0.93, 0.90),
        },
        ..Default::default()
    }
}
