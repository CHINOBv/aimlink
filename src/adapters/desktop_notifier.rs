//! Desktop notifications through `notify-send` (libnotify).

use std::process::Command;

use crate::ports::Notifier;

/// Lets notification daemons replace the previous aimlink message instead of
/// stacking one per layer switch.
const REPLACE_HINT: &str = "string:x-canonical-private-synchronous:aimlink";
const EXPIRE_MS: &str = "1500";

#[derive(Debug, Default, Clone, Copy)]
pub struct DesktopNotifier;

impl Notifier for DesktopNotifier {
    fn notify(&mut self, message: &str) {
        log::info!("{message}");
        let message = message.to_owned();
        // A separate thread reaps the child so the input loop never waits on
        // the notification daemon.
        std::thread::spawn(move || {
            let result = Command::new("notify-send")
                .args(["--app-name=aimlink", "--expire-time", EXPIRE_MS])
                .args(["--hint", REPLACE_HINT, "aimlink", &message])
                .status();
            if let Err(error) = result {
                log::debug!("notify-send failed: {error}");
            }
        });
    }
}
