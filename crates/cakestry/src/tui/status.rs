use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::Span;
use ratatui::widgets::Widget;

use crate::state::State;
use crate::state::session::{InteractionMode, Phase};
use crate::tui::tick::tick_icon;

mod textspan;

use textspan::TextSpan;

pub fn render_statusline(state: &State, area: Rect, frame: &mut Frame) {
    let buf = frame.buffer_mut();

    let model = state.model();
    let mode = state.session().interaction_mode;

    let mode_span = Span::from(mode_name(mode));
    let model_span = if matches!(state.session().phase, Phase::Standby) {
        Span::from(model)
    } else {
        Span::from(format!("{} {model}", tick_icon(state.tick)))
    };

    let [mode_area, model_area] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(model_span.width() as u16),
    ])
    .areas(area);

    if matches!(mode, InteractionMode::Command) {
        let command_span = TextSpan::new(
            state
                .command_buffer
                .line(0)
                .map_or("", |line| line.as_str()),
            state.command_buffer.cursor().char,
        );

        let [mode_area, command_area] = Layout::horizontal([
            Constraint::Length(mode_span.width() as u16),
            Constraint::Fill(1),
        ])
        .areas(area);

        mode_span.render(mode_area, buf);
        command_span.render(command_area, buf);
        model_span.render(model_area, buf);

        if let Some(position) = command_span.compute_cursor_position(command_area) {
            frame.set_cursor_position(position);
        }
    } else {
        mode_span.render(mode_area, buf);
        model_span.render(model_area, buf);
    }
}

fn mode_name(mode: InteractionMode) -> &'static str {
    match mode {
        InteractionMode::Prompt => "Prompt",
        InteractionMode::Command => "Command",
        InteractionMode::Scroll => "Scroll",
    }
}
