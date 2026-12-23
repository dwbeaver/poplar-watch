//! The running widget: owns the window, scene and state, and handles events.
//!
//! `App` is owned by the event loop in `run`, and the window procedure cannot reach it (see
//! `poplar_win32::window`). Every `&mut App` therefore comes from that loop, one at a time, even
//! while the tray menu's modal loop is dispatching messages underneath `App::handle`.

use std::fmt;
use std::time::{Duration, Instant};

use crate::autostart;
use crate::config_file::{self, Loaded};
use crate::scene::Scene;
use poplar_core::config::Config;
use poplar_core::layout::{dips_to_px, place};
use poplar_core::mascot::state::{Mascot, Pose};
use poplar_core::metrics::{Metrics, Sample};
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

    let mut app = App::new(Window::create()?, config_file::load())?;
    app.start()?;

    if let Some(error) = awareness {
        app.report(Activity::Dpi, &error);
    }

    // A portable exe that was moved or deleted after registering would otherwise silently
    // not start.
    app.record(Activity::Autostart, autostart::repair());

    // Startup touched pages (fonts, shell, loader) the steady state never needs again.
    app.record(Activity::WorkingSet, process::trim_working_set());

    while let Some(event) = app.window.next_event() {
        match app.handle(event) {
            Flow::Continue => {}
            Flow::Exit => break,
        }
    }

    Ok(())
}

/// What the widget was doing when something failed. A later success at the same activity
/// means the failure is over, so its message is taken off the tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Activity {
    /// Opting in to per-monitor DPI, done once at startup.
    Dpi,
    /// Repairing or changing the sign-in entry.
    Autostart,
    /// Reading the sign-in entry to check the menu item.
    AutostartCheck,
    /// Trimming the working set, done once at startup.
    WorkingSet,
    /// Reading the counters and drawing the HUD.
    Sample,
    /// Drawing and presenting the mascot and scheduling its next frame.
    Animation,
    /// Adding the tray icon or changing what it shows.
    TrayIcon,
    /// Showing the tray menu.
    TrayMenu,
    /// Putting a settings menu choice into effect.
    Settings,
    /// Placing the window after a display change.
    Layout,
}

/// Failures that are still current, oldest first, at most one per activity.
#[derive(Debug, Default)]
struct Problems(Vec<(Activity, String)>);

impl Problems {
    /// Records a failure, replacing an earlier one of the same activity.
    fn report(&mut self, activity: Activity, text: String) {
        self.clear(activity);
        self.0.push((activity, text));
    }

    /// Forgets the failure of `activity`, if any. Returns whether there was one.
    fn clear(&mut self, activity: Activity) -> bool {
        let before = self.0.len();
        self.0.retain(|(failed, _)| *failed != activity);

        self.0.len() != before
    }

    /// The most recent failure that is still current.
    fn latest(&self) -> Option<&str> {
        self.0.last().map(|(_, text)| text.as_str())
    }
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
    /// Failures while running that have not been followed by a success at the same
    /// activity. The latest is shown in the tray.
    runtime_problems: Problems,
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
            runtime_problems: Problems::default(),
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
            Err(error) => self.report(Activity::Sample, &error),
        }

        let latest = self.metrics.latest();
        self.scene.draw_hud(&latest, self.metrics.cpu_history())?;
        self.relayout()?;
        self.window.show()?;

        // Explorer may not be running yet at logon; TaskbarCreated adds the icon later.
        let added = self.add_tray_icon();
        self.record(Activity::TrayIcon, added);

        self.window.set_timer(Timer::Sample, self.config.interval)?;
        self.animate();

        Ok(())
    }

    fn handle(&mut self, event: Event) -> Flow {
        let (activity, outcome) = match event {
            Event::Timer(Timer::Sample) => {
                let sampled = self.sample();
                self.record(Activity::Sample, sampled);

                // After the redraw, so that one shell call carries both pose and figures.
                (Activity::TrayIcon, self.update_tray_icon())
            }
            Event::Timer(Timer::Frame) => {
                self.animate();
                self.animate_tray_icon();

                return Flow::Continue;
            }
            Event::TrayMenu => (Activity::TrayMenu, self.show_tray_menu()),
            Event::Menu(MenuCommand::Autostart) => {
                self.record(Activity::Autostart, autostart::toggle());

                return Flow::Continue;
            }
            Event::Menu(MenuCommand::Setting(choice)) => (Activity::Settings, self.choose(choice)),
            Event::Menu(MenuCommand::Exit) => return Flow::Exit,
            Event::DisplayChanged => (Activity::Layout, self.relayout()),
            Event::TaskbarCreated => (Activity::TrayIcon, self.add_tray_icon()),
        };

        self.record(activity, outcome);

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

        self.record(Activity::Animation, shown.and(scheduled));
    }

    /// The pose the mascot is in, which the tray icon shows too.
    fn pose(&self) -> Pose {
        self.mascot.frame(self.clock()).pose
    }

    fn add_tray_icon(&mut self) -> Result<(), Error> {
        let tooltip = tooltip(&self.metrics.latest(), self.problem());

        self.window.add_tray_icon(self.pose(), &tooltip)
    }

    /// Brings the tray icon up to date with the latest sample, also after a failure.
    fn update_tray_icon(&mut self) -> Result<(), Error> {
        let tooltip = tooltip(&self.metrics.latest(), self.problem());

        self.window.update_tray_icon(self.pose(), &tooltip)
    }

    /// Shows the mascot's pose on the tray icon.
    fn animate_tray_icon(&mut self) {
        // Success is not recorded: it may only mean that an earlier failure is keeping frames
        // from being sent, which the next sample's update settles.
        if let Err(error) = self.window.set_tray_pose(self.pose()) {
            self.report(Activity::TrayIcon, &error);
        }
    }

    /// Modal: returns when the menu closes. The choice arrives as a later event.
    fn show_tray_menu(&mut self) -> Result<(), Error> {
        // An entry that cannot be read is reported, and the item shows unchecked.
        let checked = autostart::is_current();
        let starts_with_windows = checked.as_ref().is_ok_and(|current| *current);
        self.record(Activity::AutostartCheck, checked.map(|_| ()));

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

        config.or(self.runtime_problems.latest())
    }

    /// Shows the failure of `outcome` in the tray, or takes an earlier failure of the same
    /// activity off it once `activity` succeeds.
    fn record<E: fmt::Display>(&mut self, activity: Activity, outcome: Result<(), E>) {
        match outcome {
            Ok(()) => {
                // Only a change is worth a shell call; most successes clear nothing.
                if self.runtime_problems.clear(activity) {
                    self.refresh_tooltip();
                }
            }
            Err(error) => self.report(activity, &error),
        }
    }

    /// Remembers a failure so the tray can show it. The widget keeps running.
    fn report(&mut self, activity: Activity, error: &impl fmt::Display) {
        self.runtime_problems.report(activity, error.to_string());
        self.refresh_tooltip();
    }

    /// Shows a change of the current problem at once, rather than with the next sample.
    fn refresh_tooltip(&mut self) {
        let tooltip = tooltip(&self.metrics.latest(), self.problem());

        // Recording a failure here would come straight back to this function. The next
        // sample's update tries again and records how that went.
        #[expect(
            clippy::let_underscore_must_use,
            reason = "the next sample's update tries again and records the outcome"
        )]
        let _ = self.window.set_tray_tooltip(&tooltip);
    }
}

/// The tray tooltip: the program's name, the load, and what is wrong, if anything.
///
/// Each figure has a line of its own, so that the name is always the longest line and the
/// tooltip keeps its width while the figures change.
fn tooltip(sample: &Sample, problem: Option<&str>) -> String {
    let (cpu, ram) = (sample.cpu, sample.memory.used);
    let usage = format!("{DISPLAY_NAME}\nCPU {cpu}\nRAM {ram}");

    match problem {
        Some(problem) => format!("{usage}\n{problem}"),
        None => usage,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use poplar_core::metrics::memory::MemoryUsage;
    use poplar_core::metrics::Percent;

    #[test]
    fn tooltip_shows_the_load_and_then_the_problem() {
        let sample = Sample {
            cpu: Percent::new(12.4),
            memory: MemoryUsage {
                used: Percent::new(47.6),
                ..MemoryUsage::default()
            },
            ..Sample::default()
        };

        assert_eq!(tooltip(&sample, None), "Poplar Watch\nCPU 12%\nRAM 48%");
        assert_eq!(
            tooltip(&sample, Some("counters failed")),
            "Poplar Watch\nCPU 12%\nRAM 48%\ncounters failed"
        );
    }

    #[test]
    fn a_success_clears_only_the_failure_of_its_own_activity() {
        let mut problems = Problems::default();
        problems.report(Activity::TrayIcon, "tray add failed".to_owned());
        problems.report(Activity::Sample, "counters failed".to_owned());

        assert_eq!(problems.latest(), Some("counters failed"));
        assert!(problems.clear(Activity::Sample));

        // The tray failure is still current, so it shows again.
        assert_eq!(problems.latest(), Some("tray add failed"));
        assert!(!problems.clear(Activity::Sample));

        assert!(problems.clear(Activity::TrayIcon));
        assert_eq!(problems.latest(), None);
    }

    #[test]
    fn a_repeated_failure_replaces_the_earlier_one_and_becomes_the_latest() {
        let mut problems = Problems::default();
        problems.report(Activity::Settings, "first".to_owned());
        problems.report(Activity::Layout, "layout".to_owned());
        problems.report(Activity::Settings, "second".to_owned());

        assert_eq!(problems.latest(), Some("second"));
        assert!(problems.clear(Activity::Settings));
        assert_eq!(problems.latest(), Some("layout"));
    }
}
