//! Reloads the config file while `aimlink` runs, so tuning takes effect on
//! save.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use super::config::{self, Profile};
use super::he68::AnalogSettings;
use crate::app::Settings;
use crate::ports::SettingsSource;

/// How often the file's modification time is checked.
pub const CHECK_INTERVAL: Duration = Duration::from_millis(250);

/// Settings that only take effect when devices are opened, at startup.
#[derive(Debug, PartialEq)]
struct StartupOnly {
    device_filter: Vec<String>,
    analog: AnalogSettings,
    notifications: bool,
}

impl StartupOnly {
    fn of(profile: &Profile) -> Self {
        Self {
            device_filter: profile.device_filter.clone(),
            analog: profile.analog.clone(),
            notifications: profile.notifications,
        }
    }
}

pub struct ConfigWatcher {
    path: PathBuf,
    interval: Duration,
    last_check: Option<Instant>,
    seen: Option<SystemTime>,
    startup: StartupOnly,
}

impl ConfigWatcher {
    /// Watches `path`, which was loaded as `profile` at startup.
    pub fn new(path: PathBuf, profile: &Profile, interval: Duration) -> Self {
        let seen = modified(&path);
        Self {
            path,
            interval,
            last_check: None,
            seen,
            startup: StartupOnly::of(profile),
        }
    }
}

impl SettingsSource for ConfigWatcher {
    fn changed(&mut self) -> Option<anyhow::Result<Settings>> {
        let now = Instant::now();
        if self
            .last_check
            .is_some_and(|last| now.duration_since(last) < self.interval)
        {
            return None;
        }
        self.last_check = Some(now);

        let modified = modified(&self.path);
        if modified.is_none() || modified == self.seen {
            return None;
        }
        self.seen = modified;

        Some(
            config::load_file(&self.path)
                .map(|profile| {
                    if StartupOnly::of(&profile) != self.startup {
                        log::warn!(
                            "[devices], [analog] and notifications changes apply after restarting aimlink"
                        );
                    }
                    profile.settings()
                })
                .map_err(anyhow::Error::from),
        )
    }
}

fn modified(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use super::*;

    struct TempConfig {
        dir: PathBuf,
        path: PathBuf,
        stamp: SystemTime,
    }

    impl TempConfig {
        fn new(name: &str, content: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("aimlink-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("config.toml");
            let mut config = Self {
                dir,
                path,
                stamp: SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000),
            };
            config.write(content);
            config
        }

        /// Writes and moves the modification time forward, so the change is
        /// visible even on filesystems with coarse timestamps.
        fn write(&mut self, content: &str) {
            std::fs::write(&self.path, content).unwrap();
            self.stamp += Duration::from_secs(1);
            File::options()
                .write(true)
                .open(&self.path)
                .unwrap()
                .set_modified(self.stamp)
                .unwrap();
        }

        fn watcher(&self) -> ConfigWatcher {
            let profile = config::load_file(&self.path).unwrap();
            ConfigWatcher::new(self.path.clone(), &profile, Duration::ZERO)
        }
    }

    impl Drop for TempConfig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn a_saved_change_is_loaded_once() {
        let mut config = TempConfig::new("reload", "tick_ms = 4");
        let mut watcher = config.watcher();
        assert!(watcher.changed().is_none());

        config.write("tick_ms = 8");
        let reloaded = watcher.changed().unwrap().unwrap();

        assert_eq!(reloaded.runtime.tick, Duration::from_millis(8));
        assert!(watcher.changed().is_none());
    }

    #[test]
    fn an_invalid_save_reports_the_error() {
        let mut config = TempConfig::new("invalid", "tick_ms = 4");
        let mut watcher = config.watcher();

        config.write("tick_ms = 999");

        let error = watcher.changed().unwrap().err().unwrap();
        assert!(error.to_string().contains("tick"), "{error}");
    }

    #[test]
    fn a_missing_file_is_not_a_change() {
        let config = TempConfig::new("missing", "tick_ms = 4");
        let mut watcher = config.watcher();

        std::fs::remove_file(&config.path).unwrap();

        assert!(watcher.changed().is_none());
    }
}
