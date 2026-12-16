use std::f32::consts::TAU;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use evdev::KeyCode;

use aimlink::adapters::config::{self, DEFAULT_CONFIG, Profile};
use aimlink::adapters::config_watch::{self, ConfigWatcher};
use aimlink::adapters::desktop_notifier::DesktopNotifier;
use aimlink::adapters::evdev_input::{self, EvdevInput};
use aimlink::adapters::he68::{self, AnalogSettings, He68Analog};
use aimlink::adapters::merged_input::MergedInput;
use aimlink::adapters::tune;
use aimlink::adapters::ui_server;
use aimlink::adapters::uinput_pad::UinputPad;
use aimlink::app::{Ports, Runtime, Settings};
use aimlink::domain::pad::{PadState, StickVector};
use aimlink::ports::{LogNotifier, Notifier, SystemClock, VirtualPad};

const USAGE: &str = "\
aimlink - keyboard and mouse as a virtual gamepad (mouse = right stick)

Usage:
  aimlink [--config <path>]     run (default config: ~/.config/aimlink/config.toml)
  aimlink --list-devices        show the keyboards and mice that can be used
  aimlink --list-keys           show every input name accepted in the config
  aimlink --test-pad            create the gamepad and spin its right stick for a few seconds
  aimlink --analog-monitor      show live key travel of an EPOMAKER HE68 keyboard
  aimlink --tune [<path>]       adjust aim, driving and analog settings in a terminal UI;
                                a running aimlink applies each change at once
  aimlink --ui [<path>]         edit key bindings on a 3D gamepad and tune settings in the
                                browser (local page on 127.0.0.1, opened with xdg-open;
                                set AIMLINK_NO_OPEN=1 to only print the URL)
  aimlink --print-default-config
  aimlink --help

Release the capture key (F8 by default) to switch capture on and off.";

enum Command {
    Run { config: Option<PathBuf> },
    ListDevices,
    ListKeys,
    TestPad,
    AnalogMonitor,
    Tune { config: Option<PathBuf> },
    Ui { config: Option<PathBuf> },
    PrintDefaultConfig,
    Help,
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    if let Err(error) = run() {
        log::error!("{error:#}");
        std::process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    match parse_args(std::env::args().skip(1))? {
        Command::Run { config } => start(config),
        Command::ListDevices => {
            for device in evdev_input::list_devices() {
                println!(
                    "{:<9} {:<20} {}",
                    format!("{:?}", device.kind),
                    device.path.display(),
                    device.name
                );
            }
            Ok(())
        }
        Command::ListKeys => {
            config::input_names()
                .iter()
                .for_each(|name| println!("{name}"));
            Ok(())
        }
        Command::TestPad => test_pad(),
        Command::AnalogMonitor => analog_monitor(),
        Command::Tune { config } => {
            let path = config
                .or_else(config::default_path)
                .context("cannot find the config directory; pass a path to --tune")?;
            tune::run(path)
        }
        Command::Ui { config } => {
            let path = config
                .or_else(config::default_path)
                .context("cannot find the config directory; pass a path to --ui")?;
            ui_server::run(path)
        }
        Command::PrintDefaultConfig => {
            print!("{DEFAULT_CONFIG}");
            Ok(())
        }
        Command::Help => {
            println!("{USAGE}");
            Ok(())
        }
    }
}

fn parse_args(mut args: impl Iterator<Item = String>) -> anyhow::Result<Command> {
    let command = match args.next().as_deref() {
        None => Command::Run { config: None },
        Some("--config") => Command::Run {
            config: Some(args.next().context("--config needs a path")?.into()),
        },
        Some("--list-devices") => Command::ListDevices,
        Some("--list-keys") => Command::ListKeys,
        Some("--test-pad") => Command::TestPad,
        Some("--analog-monitor") => Command::AnalogMonitor,
        Some("--tune") => Command::Tune {
            config: args.next().map(PathBuf::from),
        },
        Some("--ui") => Command::Ui {
            config: args.next().map(PathBuf::from),
        },
        Some("--print-default-config") => Command::PrintDefaultConfig,
        Some("-h" | "--help") => Command::Help,
        Some(other) => bail!("unknown argument `{other}`\n\n{USAGE}"),
    };
    if let Some(extra) = args.next() {
        bail!("unexpected argument `{extra}`\n\n{USAGE}");
    }
    Ok(command)
}

fn start(config_path: Option<PathBuf>) -> anyhow::Result<()> {
    let (profile, path) = load_profile(config_path)?;
    let pad = UinputPad::create()?;
    let devices = EvdevInput::open(&profile.device_filter)?;
    let analog = if profile.analog.enabled {
        He68Analog::open(profile.analog.clone()).unwrap_or_else(|error| {
            log::warn!("analog keys disabled: {error:#}");
            None
        })
    } else {
        None
    };
    let input = MergedInput::new(devices, analog);

    log::info!("virtual gamepad ready; release the capture key to start");
    let notifier: Box<dyn Notifier> = if profile.notifications {
        Box::new(DesktopNotifier)
    } else {
        Box::new(LogNotifier)
    };
    let ports = Ports {
        input,
        pad,
        clock: SystemClock,
        notifier,
    };
    let Settings { mapper, runtime } = profile.settings();
    let mut runtime = Runtime::new(ports, mapper, runtime);
    if let Some(path) = path {
        log::info!("watching {} for changes", path.display());
        runtime = runtime.with_reload(Box::new(ConfigWatcher::new(
            path,
            &profile,
            config_watch::CHECK_INTERVAL,
        )));
    }
    runtime.run()
}

/// The profile to run and the file it came from, if any.
fn load_profile(explicit: Option<PathBuf>) -> anyhow::Result<(Profile, Option<PathBuf>)> {
    let path = explicit.or_else(|| config::default_path().filter(|path| path.exists()));
    match path {
        Some(path) => {
            log::info!("config: {}", path.display());
            Ok((config::load_file(&path)?, Some(path)))
        }
        None => {
            log::info!("config: built-in defaults (see `aimlink --print-default-config`)");
            Ok((config::parse(DEFAULT_CONFIG)?, None))
        }
    }
}

/// Spins the right stick so the virtual gamepad can be checked in any client
/// without touching the keyboard or mouse.
fn test_pad() -> anyhow::Result<()> {
    const DURATION: Duration = Duration::from_secs(8);
    const FRAME: Duration = Duration::from_millis(10);

    let mut pad = UinputPad::create()?;
    log::info!("virtual gamepad created; spinning the right stick for 8 seconds");
    let start = Instant::now();
    while start.elapsed() < DURATION {
        let angle = start.elapsed().as_secs_f32() * TAU;
        pad.publish(&PadState {
            right_stick: StickVector::new(angle.cos(), angle.sin()).scaled(0.8),
            ..PadState::NEUTRAL
        })?;
        std::thread::sleep(FRAME);
    }
    pad.publish(&PadState::NEUTRAL)
}

/// Prints the travel of every key pressed on an HE68, to check which keys it
/// reports and how deep they go.
fn analog_monitor() -> anyhow::Result<()> {
    let mut keyboard = He68Analog::open(AnalogSettings::default())?
        .context("no EPOMAKER HE68 found (is it connected by USB?)")?;
    println!("Press keys on the HE68 (Ctrl+C to quit).");
    loop {
        let mut fds = [nix::poll::PollFd::new(
            keyboard.fd(),
            nix::poll::PollFlags::POLLIN,
        )];
        nix::poll::poll(&mut fds, nix::poll::PollTimeout::NONE)?;
        let readings = keyboard.read_raw().context("the HE68 was disconnected")?;
        for (index, travel) in readings {
            let name = he68::key_at(index).map_or_else(
                || "unmapped".to_owned(),
                |code| format!("{:?}", KeyCode::new(code.0)),
            );
            println!(
                "{index:#04x} {name:<16} {:.2} mm",
                f32::from(travel) / 100.0
            );
        }
    }
}
