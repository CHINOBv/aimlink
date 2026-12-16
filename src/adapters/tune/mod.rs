//! `aimlink --tune`: a terminal UI that edits the config file. A running
//! `aimlink` reloads each saved change, so values can be tuned mid-game.

mod model;
mod view;

use std::path::{Path, PathBuf};

use anyhow::Context;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};

pub use model::{BASE_LAYER, FIELDS, Field, FieldValue, Kind, LayerBindings, Tuner};

use super::config::DEFAULT_CONFIG;

/// Feedback line under the list.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Info(String),
    Error(String),
}

/// State of the tuning screen.
pub struct TuneApp {
    pub path: PathBuf,
    pub tuner: Tuner,
    pub selected: usize,
    pub status: Status,
}

/// What a key press asks for.
#[derive(Debug, PartialEq)]
enum Command {
    Move(isize),
    Adjust(i64),
    Reset,
    Quit,
    None,
}

impl TuneApp {
    /// Opens `path`, creating it from the defaults when it does not exist.
    pub fn open(path: PathBuf) -> anyhow::Result<Self> {
        let tuner = open_tuner(&path)?;
        Ok(Self {
            path,
            tuner,
            selected: 0,
            status: Status::Info(
                "Changes are saved at once; a running aimlink applies them.".to_owned(),
            ),
        })
    }

    pub fn field(&self) -> &'static Field {
        &FIELDS[self.selected]
    }

    /// Applies one command. Returns `false` when the user quits.
    fn apply(&mut self, command: Command) -> bool {
        let field = self.field();
        let result = match command {
            Command::Quit => return false,
            Command::None => return true,
            Command::Move(delta) => {
                self.selected = self
                    .selected
                    .saturating_add_signed(delta)
                    .min(FIELDS.len() - 1);
                return true;
            }
            Command::Adjust(steps) => self.tuner.adjust(field, steps),
            Command::Reset => self.tuner.reset(field),
        };
        self.status = match result.and_then(|()| save(&self.path, &self.tuner.text())) {
            Ok(()) => Status::Info(format!(
                "Saved {} = {}",
                field.label,
                self.tuner.display(field)
            )),
            Err(error) => Status::Error(error),
        };
        true
    }
}

/// Reads the config at `path` for editing; a missing file starts from the
/// built-in defaults and is created on the first save.
pub(crate) fn open_tuner(path: &Path) -> anyhow::Result<Tuner> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => DEFAULT_CONFIG.to_owned(),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot read {}", path.display()));
        }
    };
    Tuner::new(&text).map_err(|error| anyhow::anyhow!("{}: {error}", path.display()))
}

fn command_for(code: KeyCode, modifiers: KeyModifiers) -> Command {
    let big = if modifiers.contains(KeyModifiers::SHIFT) {
        10
    } else {
        1
    };
    match code {
        KeyCode::Up | KeyCode::Char('k') => Command::Move(-1),
        KeyCode::Down | KeyCode::Char('j') => Command::Move(1),
        KeyCode::Left | KeyCode::Char('h') => Command::Adjust(-big),
        KeyCode::Right | KeyCode::Char('l') | KeyCode::Char(' ') | KeyCode::Enter => {
            Command::Adjust(big)
        }
        KeyCode::Char('H') => Command::Adjust(-10),
        KeyCode::Char('L') => Command::Adjust(10),
        KeyCode::Char('r') => Command::Reset,
        KeyCode::Char('q') | KeyCode::Esc => Command::Quit,
        _ => Command::None,
    }
}

/// Writes through a temporary file so a running aimlink never reads a
/// half-written config.
pub(crate) fn save(path: &Path, text: &str) -> Result<(), String> {
    let temporary = path.with_extension("toml.tmp");
    let result = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&temporary, text))
        .and_then(|()| std::fs::rename(&temporary, path));
    result.map_err(|error| format!("cannot save {}: {error}", path.display()))
}

/// Runs the tuning screen until the user quits.
pub fn run(path: PathBuf) -> anyhow::Result<()> {
    let mut app = TuneApp::open(path)?;
    ratatui::run(|terminal| -> anyhow::Result<()> {
        loop {
            terminal.draw(|frame| view::draw(frame, &app))?;
            if let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
                && !app.apply(command_for(key.code, key.modifiers))
            {
                return Ok(());
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("aimlink-tune-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn adjusting_saves_the_file_at_once() {
        let dir = TempDir::new("save");
        let path = dir.0.join("config.toml");
        std::fs::write(&path, "[aim]\nsensitivity = 0.3\n").unwrap();
        let mut app = TuneApp::open(path.clone()).unwrap();

        assert!(app.apply(Command::Adjust(2)));

        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[aim]\nsensitivity = 0.32\n"
        );
        assert_eq!(
            app.status,
            Status::Info("Saved Sensitivity = 0.32".to_owned())
        );
        assert!(!path.with_extension("toml.tmp").exists());
    }

    #[test]
    fn a_missing_file_starts_from_the_defaults_and_is_created_on_save() {
        let dir = TempDir::new("missing");
        let path = dir.0.join("aimlink").join("config.toml");
        let mut app = TuneApp::open(path.clone()).unwrap();

        app.apply(Command::Adjust(1));

        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("sensitivity = 0.16"), "{saved}");
    }

    #[test]
    fn refused_changes_leave_the_file_untouched_and_show_why() {
        let dir = TempDir::new("refused");
        let path = dir.0.join("config.toml");
        std::fs::write(&path, "").unwrap();
        let mut app = TuneApp::open(path.clone()).unwrap();
        app.selected = FIELDS
            .iter()
            .position(|field| field.label == "Steering build-up (ms)")
            .unwrap();

        app.apply(Command::Adjust(1));

        assert!(matches!(app.status, Status::Error(_)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
    }

    #[test]
    fn keys_map_to_commands() {
        assert_eq!(
            command_for(KeyCode::Down, KeyModifiers::NONE),
            Command::Move(1)
        );
        assert_eq!(
            command_for(KeyCode::Right, KeyModifiers::SHIFT),
            Command::Adjust(10)
        );
        assert_eq!(
            command_for(KeyCode::Char('h'), KeyModifiers::NONE),
            Command::Adjust(-1)
        );
        assert_eq!(
            command_for(KeyCode::Char('q'), KeyModifiers::NONE),
            Command::Quit
        );
    }

    #[test]
    fn selection_stays_within_the_list() {
        let dir = TempDir::new("bounds");
        let mut app = TuneApp::open(dir.0.join("config.toml")).unwrap();

        app.apply(Command::Move(-1));
        let top = app.selected;
        app.apply(Command::Move(1000));

        assert_eq!(top, 0);
        assert_eq!(app.selected, FIELDS.len() - 1);
    }
}
