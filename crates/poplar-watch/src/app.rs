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

pub(crate) fn run() -> Result<(), Error> {
    let awareness = dpi::enable_per_monitor_awareness().err();

    let Some(_instance) = SingleInstance::acquire()? else {
        return Ok(());
    };

    let mut app = App::new(Window::create()?, config_file::load())?;
    app.start()?;

    if let Some(error) = awareness {
        app.report(Activity::Dpi, &error);
    }

    app.record(Activity::Autostart, autostart::repair());

    app.record(Activity::WorkingSet, process::trim_working_set());

    while let Some(event) = app.window.next_event() {
        match app.handle(event) {
            Flow::Continue => {}
            Flow::Exit => break,
        }
    }

    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Activity {
    Dpi,
    Autostart,
    AutostartCheck,
    WorkingSet,
    Sample,
    Animation,
    TrayIcon,
    TrayMenu,
    Settings,
    Layout,
}

#[derive(Debug, Default)]
struct Problems(Vec<(Activity, String)>);

impl Problems {
    fn report(&mut self, activity: Activity, text: String) {
        self.clear(activity);
        self.0.push((activity, text));
    }

    fn clear(&mut self, activity: Activity) -> bool {
        let before = self.0.len();
        self.0.retain(|(failed, _)| *failed != activity);

        self.0.len() != before
    }

    fn latest(&self) -> Option<&str> {
        self.0.last().map(|(_, text)| text.as_str())
    }
}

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
    config_problem: Option<String>,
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

    fn start(&mut self) -> Result<(), Error> {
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

    fn pose(&self) -> Pose {
        self.mascot.frame(self.clock()).pose
    }

    fn add_tray_icon(&mut self) -> Result<(), Error> {
        let tooltip = tooltip(&self.metrics.latest(), self.problem());

        self.window.add_tray_icon(self.pose(), &tooltip)
    }

    fn update_tray_icon(&mut self) -> Result<(), Error> {
        let tooltip = tooltip(&self.metrics.latest(), self.problem());

        self.window.update_tray_icon(self.pose(), &tooltip)
    }

    fn animate_tray_icon(&mut self) {
        if let Err(error) = self.window.set_tray_pose(self.pose()) {
            self.report(Activity::TrayIcon, &error);
        }
    }

    fn show_tray_menu(&mut self) -> Result<(), Error> {
        let checked = autostart::is_current();
        let starts_with_windows = checked.as_ref().is_ok_and(|current| *current);
        self.record(Activity::AutostartCheck, checked.map(|_| ()));

        self.window
            .show_tray_menu(self.problem(), &self.config, starts_with_windows)
    }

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

    fn problem(&self) -> Option<&str> {
        let config = self.config_problem.as_deref();

        config.or(self.runtime_problems.latest())
    }

    fn record<E: fmt::Display>(&mut self, activity: Activity, outcome: Result<(), E>) {
        match outcome {
            Ok(()) => {
                if self.runtime_problems.clear(activity) {
                    self.refresh_tooltip();
                }
            }
            Err(error) => self.report(activity, &error),
        }
    }

    fn report(&mut self, activity: Activity, error: &impl fmt::Display) {
        self.runtime_problems.report(activity, error.to_string());
        self.refresh_tooltip();
    }

    fn refresh_tooltip(&mut self) {
        let tooltip = tooltip(&self.metrics.latest(), self.problem());

        #[expect(
            clippy::let_underscore_must_use,
            reason = "the next sample's update tries again and records the outcome"
        )]
        let _ = self.window.set_tray_tooltip(&tooltip);
    }
}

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
