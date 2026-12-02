//! `--snapshot`: renders one frame of the widget to a PNG through the same `Scene` the
//! window uses, with fixed sample data and the colours of `config.toml` next to the
//! executable (the defaults without one), without a window or tray icon.

use std::fmt;

use crate::cli::Snapshot;
use crate::config_file;
use crate::scene::Scene;
use poplar_core::mascot::state::Mascot;
use poplar_core::metrics::history::{History, HISTORY_LEN};
use poplar_core::metrics::memory::MemoryUsage;
use poplar_core::metrics::network::{Rate, Throughput};
use poplar_core::metrics::{Percent, Sample};
use poplar_core::raster::dim_f32;

#[derive(Debug)]
pub(crate) enum Error {
    CreateDirectory(std::io::Error),
    Render(poplar_win32::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CreateDirectory(source) => {
                write!(f, "cannot create the output directory: {source}")
            }
            Self::Render(source) => write!(f, "cannot render the snapshot: {source}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CreateDirectory(source) => Some(source),
            Self::Render(source) => Some(source),
        }
    }
}

impl From<poplar_win32::Error> for Error {
    fn from(source: poplar_win32::Error) -> Self {
        Self::Render(source)
    }
}

pub(crate) fn render(request: &Snapshot) -> Result<(), Error> {
    if let Some(directory) = request
        .output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
    {
        std::fs::create_dir_all(directory).map_err(Error::CreateDirectory)?;
    }

    // A file that cannot be used means the default colours, as it does for the widget.
    let theme = config_file::load().config.theme;

    let mut scene = Scene::new(request.scale, theme)?;
    scene.draw_hud(&sample(request.cpu), &history(request.cpu))?;

    let mascot = Mascot::posed(request.phase, request.cpu, request.stage, request.mouth);
    scene.draw_mascot(&mascot.frame(request.time))?;

    scene.save_png_over(request.background, &request.output)?;

    Ok(())
}

/// Plausible fixed readings: the requested CPU load, 13.7 of 15.7 GB in use, and some
/// network traffic.
fn sample(cpu: Percent) -> Sample {
    const KB: f64 = 1024.0;

    Sample {
        cpu,
        memory: MemoryUsage {
            used: Percent::from_fraction(13.7 / 15.7),
            used_gb: 13.7,
            total_gb: 15.7,
        },
        network: Throughput {
            down: Rate::from_bytes_per_second(1.4 * KB * KB),
            up: Rate::from_bytes_per_second(86.0 * KB),
        },
    }
}

/// A minute of load that wanders around `cpu` and ends exactly at it.
fn history(cpu: Percent) -> History {
    let last = HISTORY_LEN - 1;

    History::from_samples((0..HISTORY_LEN).map(|index| {
        let age = dim_f32(last - index);
        let wander = (age * 0.45).sin() * 9.0 + (age * 1.7).sin() * 5.0;
        Percent::new(cpu.value() + wander).value()
    }))
}
