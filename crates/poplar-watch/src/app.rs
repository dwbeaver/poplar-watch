//! The running widget: owns the window, scene and state, and handles events.
//!
//! `App` is owned by the event loop in `run`, and the window procedure cannot reach it (see
//! `platform::window`). Every `&mut App` therefore comes from that loop, one at a time, even
//! while the tray menu's modal loop is dispatching messages underneath `App::handle`.

use std::fmt;
use std::time::{Duration, Instant};

use crate::autostart;
use crate::config_file::{self, Loaded};
use crate::resource;
use crate::scene::Scene;
use poplar_core::config::Config;
use poplar_core::layout::{dips_to_px, place};
use poplar_core::mascot::state::Mascot;
use poplar_core::metrics::Metrics;
use poplar_core::product::DISPLAY_NAME;
use poplar_core::settings::Choice;
use poplar_win32::process::{self, SingleInstance};
use poplar_win32::window::{self, Event, MenuCommand, Timer, Window};
use poplar_win32::{counters, dpi, Error};

/// Runs the widget until it is told to exit. Returns at once if another instance runs.
pub(crate) fn run() -> Result<(), Error> {
    // Failing only leaves the window bitmap-stretched on scaled monitors; it is reported in
    // the tray tooltip rather than stopping the widget.
    let awareness = dpi::enable_per_monitor_awareness().err();

    let Some(_instance) = SingleInstance::acquire()? else {
        return Ok(());
    };

    let mut app = App::new(Window::create(resource::TRAY_ICON)?, config_file::load())?;
    app.start()?;

    if let Some(error) = awareness {
        app.report(&error);
    }

    // A portable exe that was moved after registering would otherwise silently not start.
    if let Err(error) = autostart::repair() {
        app.report(&error);
    }

    // Startup touched pages (fonts, shell, loader) the steady state never needs again.
    if let Err(error) = process::trim_working_set() {
        app.report(&error);
    }

    while let Some(event) = app.window.next_event() {
        match app.handle(event) {
            Flow::Continue => {}
            Flow::Exit => break,
        }
    }

    Ok(())
}

/// Whether the event loop goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Flow {
    Continue,
    Exit,
}

#[derive(Debug)]
struct App {
    scene: Scene,
    window: Window,
    config: Config,
    /// Why `config.toml` is not in effect or a setting was not saved to it, shown in the
    /// tray.
    config_problem: Option<String>,
    /// The latest failure while running, shown in the tray.
    runtime_problem: Option<String>,
    metrics: Metrics,
    mascot: Mascot,
    started: Instant,
    last_reading: Instant,
    position: (i32, i32),
}

impl App {
    fn new(window: Window, loaded: Loaded) -> Result<Self, Error> {
        let Loaded { config, problem } = loaded;
        let scene = Scene::new(window.scale()?, config.theme)?;
        let started = Instant::now();

        Ok(Self {
            scene,
            window,
            config,
            config_problem: problem.map(|problem| problem.to_string()),
            runtime_problem: None,
            metrics: Metrics::default(),
            mascot: Mascot::new(Duration::ZERO),
            started,
            last_reading: started,
            position: (0, 0),
        })
    }

    /// Takes a first reading, draws, shows the window and tray icon, and starts the timers.
    fn start(&mut self) -> Result<(), Error> {
        // A first reading gives the next sample something to compare against.
        match counters::read() {
            Ok(reading) => {
                self.metrics.record(reading, Duration::ZERO);
            }
            Err(error) => self.report(&error),
        }

        let latest = self.metrics.latest();
        self.scene.draw_hud(&latest, self.metrics.cpu_history())?;
        self.relayout()?;
        self.window.show()?;

        // Explorer may not be running yet at logon; TaskbarCreated adds the icon later.
        self.refresh_tooltip();
        if let Err(error) = self.window.show_tray_icon() {
            self.report(&error);
        }

        self.window.set_timer(Timer::Sample, self.config.interval)?;
        self.animate();

        Ok(())
    }

    fn handle(&mut self, event: Event) -> Flow {
        let outcome = match event {
            Event::Timer(Timer::Sample) => self.sample(),
            Event::Timer(Timer::Frame) => {
                self.animate();
                Ok(())
            }
            Event::TrayMenu => self.show_tray_menu(),
            Event::Menu(MenuCommand::Autostart) => {
                if let Err(error) = autostart::toggle() {
                    self.report(&error);
                }

                Ok(())
            }
            Event::Menu(MenuCommand::Setting(choice)) => self.choose(choice),
            Event::Menu(MenuCommand::Exit) => return Flow::Exit,
            Event::DisplayChanged => self.relayout(),
            Event::TaskbarCreated => self.window.show_tray_icon(),
        };

        if let Err(error) = outcome {
            self.report(&error);
        }

        Flow::Continue
    }

    fn clock(&self) -> Duration {
        self.started.elapsed()
    }

    fn sample(&mut self) -> Result<(), Error> {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_reading);
        self.last_reading = now;

        let reading = counters::read()?;
        let sample = self.metrics.record(reading, elapsed);
        self.mascot.on_sample(sample.cpu, self.clock());

        self.scene.draw_hud(&sample, self.metrics.cpu_history())?;
        self.animate();

        Ok(())
    }

    /// Advances the mascot, draws and presents it, and sets the timer for its next change.
    fn animate(&mut self) {
        let now = self.clock();
        self.mascot.advance(now);

        let shown = self
            .scene
            .draw_mascot(&self.mascot.frame(now))
            .and_then(|()| self.window.present(self.scene.surface(), self.position));

        let wait = self.mascot.next_change_in(now);
        let scheduled = self.window.set_timer(Timer::Frame, wait);

        for error in [shown.err(), scheduled.err()].into_iter().flatten() {
            self.report(&error);
        }
    }

    /// Modal: returns when the menu closes. The choice arrives as a later event.
    fn show_tray_menu(&mut self) -> Result<(), Error> {
        // An entry that cannot be read is reported, and the item shows unchecked.
        let starts_with_windows = autostart::is_current().unwrap_or_else(|error| {
            self.report(&error);
            false
        });

        self.window
            .show_tray_menu(self.problem(), &self.config, starts_with_windows)
    }

    /// Puts a settings menu choice into effect and saves it for the next launch. A failed
    /// save is shown in the tray, and the choice stays in effect for this run regardless.
    fn choose(&mut self, choice: Choice) -> Result<(), Error> {
        choice.apply(&mut self.config);

        self.config_problem = config_file::save(choice)
            .err()
            .map(|problem| problem.to_string());
        self.refresh_tooltip();

        self.scene.set_theme(self.config.theme)?;
        self.window.set_timer(Timer::Sample, self.config.interval)?;

        self.relayout()
    }

    /// Rebuilds the scene if the DPI changed, then moves the window to its corner.
    fn relayout(&mut self) -> Result<(), Error> {
        let scale = self.window.scale()?;

        if (scale - self.scene.layout().scale).abs() > f32::EPSILON {
            let latest = self.metrics.latest();
            self.scene = Scene::new(scale, self.config.theme)?;
            self.scene.draw_hud(&latest, self.metrics.cpu_history())?;
            self.scene.draw_mascot(&self.mascot.frame(self.clock()))?;
        }

        let size = self.scene.layout().size();

        let margin = (
            dips_to_px(self.config.margin_x, scale),
            dips_to_px(self.config.margin_y, scale),
        );

        self.position = place(self.config.anchor, window::work_area()?, size, margin);
        self.window.place(self.position, size)?;

        self.window.present(self.scene.surface(), self.position)
    }

    /// What the tray shows as wrong, if anything.
    fn problem(&self) -> Option<&str> {
        let config = self.config_problem.as_deref();

        config.or(self.runtime_problem.as_deref())
    }

    /// Remembers a failure so the tray can show it. The widget keeps running.
    fn report(&mut self, error: &impl fmt::Display) {
        self.runtime_problem = Some(error.to_string());
        self.refresh_tooltip();
    }

    fn refresh_tooltip(&mut self) {
        let text = match self.problem() {
            Some(problem) => format!("{DISPLAY_NAME}\n{problem}"),
            None => DISPLAY_NAME.to_owned(),
        };

        // Fails while the icon is not added yet; the new text is kept and used when it is.
        // The tooltip is also where failures are reported, so there is nowhere else to go.
        #[expect(
            clippy::let_underscore_must_use,
            reason = "the text is kept for the next add"
        )]
        let _ = self.window.set_tray_tooltip(&text);
    }
}
