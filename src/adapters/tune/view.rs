//! Drawing of the tuning screen.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};

use super::{FIELDS, Status, TuneApp};

const LABEL_WIDTH: usize = 30;

pub fn draw(frame: &mut Frame, app: &TuneApp) {
    let [list_area, help_area, status_area, keys_area] = Layout::vertical([
        Constraint::Min(5),
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    let mut lines = Vec::new();
    let mut section = "";
    for (index, field) in FIELDS.iter().enumerate() {
        if field.section != section {
            section = field.section;
            if !lines.is_empty() {
                lines.push(Line::default());
            }
            lines.push(Line::styled(
                section,
                Style::new().add_modifier(Modifier::BOLD).fg(Color::Cyan),
            ));
        }
        let selected = index == app.selected;
        let marker = if selected { "▶ " } else { "  " };
        let default = if app.tuner.is_default(field) {
            ""
        } else {
            "  (changed)"
        };
        let style = if selected {
            Style::new().add_modifier(Modifier::REVERSED)
        } else {
            Style::new()
        };
        lines.push(Line::from(vec![
            Span::styled(
                format!(
                    "{marker}{:<LABEL_WIDTH$} {:>8}",
                    field.label,
                    app.tuner.display(field)
                ),
                style,
            ),
            Span::styled(default, Style::new().fg(Color::DarkGray)),
        ]));
    }

    // Keep the selected row visible on short terminals.
    let selected_line = lines
        .iter()
        .position(|line| {
            line.spans
                .first()
                .is_some_and(|span| span.content.starts_with('▶'))
        })
        .unwrap_or(0);
    let visible = usize::from(list_area.height.saturating_sub(2));
    let scroll = selected_line.saturating_sub(visible.saturating_sub(2));

    let title = format!(" aimlink tune — {} ", app.path.display());
    frame.render_widget(
        Paragraph::new(lines)
            .block(Block::bordered().title(title))
            .scroll((u16::try_from(scroll).unwrap_or(u16::MAX), 0)),
        list_area,
    );
    frame.render_widget(
        Paragraph::new(app.field().help)
            .wrap(Wrap { trim: true })
            .block(Block::new().title(" About this setting ")),
        help_area,
    );
    let status = match &app.status {
        Status::Info(text) => Line::styled(text.as_str(), Style::new().fg(Color::Green)),
        Status::Error(text) => Line::styled(text.as_str(), Style::new().fg(Color::Red)),
    };
    frame.render_widget(Paragraph::new(status), status_area);
    frame.render_widget(
        Paragraph::new("↑/↓ select   ←/→ adjust (Shift ×10)   r reset to default   q quit")
            .style(Style::new().fg(Color::DarkGray)),
        keys_area,
    );
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::adapters::tune::Tuner;

    fn screen(app: &TuneApp) -> String {
        let mut terminal = Terminal::new(TestBackend::new(90, 30)).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .chunks(90)
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn shows_sections_values_help_and_status() {
        let app = TuneApp {
            path: "/tmp/config.toml".into(),
            tuner: Tuner::new("[aim]\nsensitivity = 0.3\n").unwrap(),
            selected: 0,
            status: Status::Info("Saved Sensitivity = 0.30".to_owned()),
        };

        let text = screen(&app);

        assert!(text.contains("Aim"), "{text}");
        assert!(text.contains("▶ Sensitivity"), "{text}");
        assert!(text.contains("0.30  (changed)"), "{text}");
        assert!(text.contains("Stick deflection per mouse speed"), "{text}");
        assert!(text.contains("Saved Sensitivity = 0.30"), "{text}");
    }
}
