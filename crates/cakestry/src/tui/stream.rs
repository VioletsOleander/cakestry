use std::cmp;

use async_openai::types::responses::WebSearchToolCallAction;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::widgets::Widget;
use unicode_width::UnicodeWidthStr;

use crate::state::State;
use crate::state::session::turn::{
    InvocationContent, InvocationResult, Record, Response, ResponseContent, ResponseStatus, Turn,
};
use crate::state::session::{InteractionMode, Phase, Session};
use crate::tui::tick::tick_icon;

mod textwrap;
mod widget;

use textwrap::wrap_line;
use widget::{Paragraph, Prompt, Scroll, Separator};

const MIN_WIDTH: u16 = 3;

/// Range in absolute y coordinates, with inclusive start and exclusive end.
#[derive(Clone, Copy)]
struct Range {
    start: usize,
    end: usize,
}

struct StreamRenderer<'a, 'b> {
    viewport: Range,
    widget: Range,
    area: Rect,
    frame: &'a mut Frame<'b>,
    tick_icon: &'static str,
}

impl Range {
    fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }
}

impl<'a, 'b> StreamRenderer<'a, 'b> {
    fn new(state: &State, area: Rect, frame: &'a mut Frame<'b>) -> Self {
        let scroll = state.session().scroll;

        Self {
            viewport: Range::new(scroll.value, scroll.value + area.height as usize),
            widget: Range::new(0, 0),
            area,
            frame,
            tick_icon: tick_icon(state.tick),
        }
    }

    /// Return (scroll, offset, height) or None.
    fn params(&self) -> Option<(u16, u16, u16)> {
        get_visible_range(self.viewport, self.widget).map(|visible| {
            (
                (visible.start - self.widget.start) as u16,
                (visible.start - self.viewport.start) as u16,
                (visible.end - visible.start) as u16,
            )
        })
    }

    fn offset(&mut self, delta: usize) -> &Self {
        self.widget.start = self.widget.end;
        self.widget.end += delta;

        self
    }

    fn scroll_limit(&self) -> usize {
        self.widget.start
    }

    fn render_turns(&mut self, session: &Session) {
        if let Some((last_turn, history_turns)) = session.turns.split_last() {
            for turn in history_turns {
                self.render_turn(turn, false);
            }

            self.render_turn(last_turn, !matches!(session.phase, Phase::Ready));
        }
    }

    fn render_turn(&mut self, turn: &Turn, is_active: bool) {
        self.render_prompt_paragraph(&turn.prompt, Color::Blue);
        self.render_separator();

        for record in &turn.records {
            match record {
                Record::Model(response) => {
                    self.render_response(response, is_response_active(response, turn, is_active));
                }
                Record::Tool(result) => self.render_invocation_result(result),
            }
        }
    }

    fn render_response(&mut self, response: &Response, is_active: bool) {
        match &response.content {
            ResponseContent::Reason { content, summary } => {
                if is_active {
                    let text = match content {
                        Some(content) if !content.is_empty() => {
                            format!("{} Thinking\n{content}", self.tick_icon)
                        }
                        _ => format!("{} Thinking", self.tick_icon),
                    };

                    self.render_paragraph(&text);
                    self.render_separator();
                } else if !summary.is_empty() {
                    let text = summary.join("\n");

                    self.render_paragraph(&text);
                    self.render_separator();
                } else if let Some(content) = content
                    && !content.is_empty()
                {
                    self.render_paragraph(content);
                    self.render_separator();
                }
            }
            ResponseContent::Answer(content) => {
                if !content.is_empty() {
                    self.render_paragraph(content);
                    self.render_separator();
                }
            }
            ResponseContent::Invoke(InvocationContent::Function {
                name, arguments, ..
            }) => {
                let content = if is_active {
                    format!("{} Call: {name} with arguments {arguments}", self.tick_icon)
                } else {
                    format!("Call: {name} with arguments {arguments}")
                };

                self.render_paragraph(&content);
                self.render_separator();
            }
            ResponseContent::Invoke(InvocationContent::WebSearch { action }) => {
                let label = format_websearch_action(action.as_ref());
                let content = if is_active {
                    format!("{} {label}", self.tick_icon)
                } else {
                    label
                };

                self.render_paragraph(&content);
                self.render_separator();
            }
        }
    }

    fn render_invocation_result(&mut self, result: &InvocationResult) {
        let content = format!("Result: {}", result.content);

        self.render_paragraph(&content);
        self.render_separator();
    }

    fn render_prompt_buffer(&mut self, session: &Session) {
        let width = self.area.width as usize - 2;
        let prompt_buffer = &session.prompt_buffer;

        let line_wraps: Vec<_> = prompt_buffer
            .lines()
            .iter()
            .map(|line| wrap_line(line, width))
            .collect();

        let cursor = prompt_buffer.cursor();

        // `try_fold` must return Err, otherwise it means the buffer cursor char is not
        // located in the buffer cursor line, which implies code logic error.
        let (cursor_line, cursor_char): (usize, usize) = line_wraps[cursor.line]
            .iter()
            .try_fold(
                (
                    // Number of visual lines before the buffer cursor line.
                    line_wraps
                        .iter()
                        .take(cursor.line)
                        .map(|wrap| wrap.len())
                        .sum(),
                    // Number of actual bytes before the buffer cursor char.
                    0,
                ),
                |(cursor_line, num_bytes), &wrap| {
                    let wrap_end = num_bytes + wrap.len();

                    if cursor.char > wrap_end {
                        // If the actual cursor char is beyond the current wrap, goto next wrap.
                        Ok((cursor_line + 1, wrap_end))
                    } else {
                        // If the actual cursor char is in current wrap, compute visual cursor char
                        // in this wrap (the visual length of the preifx string) and return it.
                        let cursor_char = wrap[..(cursor.char - num_bytes)].width();

                        Err((cursor_line, cursor_char))
                    }
                },
            )
            .unwrap_err();

        let lines: Vec<_> = line_wraps.into_iter().flatten().collect();

        if let Some((scroll, offset, height)) = self.offset(lines.len()).params() {
            let area = Rect::new(self.area.x, self.area.y + offset, self.area.width, height);
            let [prompt_area, paragraph_area] =
                Layout::horizontal([Constraint::Length(1), Constraint::Fill(1)])
                    .spacing(1)
                    .areas(area);

            Prompt::new(Style::default().fg(Color::Green))
                .scroll(scroll)
                .render(prompt_area, self.frame.buffer_mut());

            Paragraph::new(lines)
                .scroll(scroll)
                .render(paragraph_area, self.frame.buffer_mut());

            if matches!(session.interaction_mode, InteractionMode::Prompt)
                && let Some(y_offset) = (cursor_line as u16).checked_sub(scroll)
                && y_offset < area.height
                && let x_offset = cursor_char as u16 + 2 // 2 for prefix width
                && x_offset < area.width
            {
                self.frame
                    .set_cursor_position((area.x + x_offset, area.y + y_offset))
            }
        }
    }

    fn render_prompt_paragraph(&mut self, content: &str, color: Color) {
        let lines = wrap_content(content, self.area.width as usize - 2); // Leave 2 for prompt width.

        if let Some((scroll, offset, height)) = self.offset(lines.len()).params() {
            let area = Rect::new(self.area.x, self.area.y + offset, self.area.width, height);
            let [prompt_area, paragraph_area] =
                Layout::horizontal([Constraint::Length(1), Constraint::Fill(1)])
                    .spacing(1)
                    .areas(area);

            Prompt::new(Style::default().fg(color))
                .scroll(scroll)
                .render(prompt_area, self.frame.buffer_mut());

            Paragraph::new(lines)
                .scroll(scroll)
                .render(paragraph_area, self.frame.buffer_mut());
        }
    }

    fn render_paragraph(&mut self, content: &str) {
        let lines = wrap_content(content, self.area.width as usize);

        if let Some((scroll, offset, height)) = self.offset(lines.len()).params() {
            let area = Rect::new(self.area.x, self.area.y + offset, self.area.width, height);
            Paragraph::new(lines)
                .scroll(scroll)
                .render(area, self.frame.buffer_mut());
        }
    }

    fn render_separator(&mut self) {
        if let Some((scroll, offset, height)) = self.offset(1).params() {
            let area = Rect::new(self.area.x, self.area.y + offset, self.area.width, height);
            Separator::new(" ")
                .scroll(scroll)
                .render(area, self.frame.buffer_mut());
        }
    }
}

pub fn render_stream(state: &mut State, area: Rect, frame: &mut Frame) {
    if area.width < MIN_WIDTH {
        return;
    }

    let mut renderer = StreamRenderer::new(state, area, frame);

    renderer.render_turns(state.session());
    renderer.render_prompt_buffer(state.session());

    state
        .session_mut()
        .scroll
        .set_limit(renderer.scroll_limit());
}

fn is_response_active(response: &Response, turn: &Turn, is_active_turn: bool) -> bool {
    match &response.content {
        ResponseContent::Invoke(InvocationContent::Function { call_id, .. }) => {
            matches!(response.status, ResponseStatus::InProgress)
                || (is_active_turn && !has_invocation_result(turn, call_id))
        }
        _ => matches!(response.status, ResponseStatus::InProgress),
    }
}

fn has_invocation_result(turn: &Turn, call_id: &str) -> bool {
    turn.records.iter().any(|record| {
        matches!(record, Record::Tool(InvocationResult { call_id: id, .. }) if id == call_id)
    })
}

fn format_websearch_action(action: Option<&WebSearchToolCallAction>) -> String {
    match action {
        None => "WebSearch".to_owned(),
        Some(WebSearchToolCallAction::Search(search)) => match &search.queries {
            Some(queries) if !queries.is_empty() => {
                format!("WebSearch: {}", queries.join(", "))
            }
            _ => "WebSearch".to_owned(),
        },
        Some(WebSearchToolCallAction::OpenPage(open)) => match &open.url {
            Some(url) => format!("OpenPage: {url}"),
            None => "OpenPage".to_owned(),
        },
        Some(WebSearchToolCallAction::Find(find) | WebSearchToolCallAction::FindInPage(find)) => {
            match &find.url {
                Some(url) => format!("FindInPage: {} in {url}", find.pattern),
                None => format!("FindInPage: {}", find.pattern),
            }
        }
    }
}

fn get_visible_range(viewport: Range, widget: Range) -> Option<Range> {
    if widget.end <= viewport.start || widget.start >= viewport.end {
        // Widget lies above or below the viewport.
        None
    } else {
        // Widget overlaps with the viewport.
        let start = cmp::max(viewport.start, widget.start);
        let end = cmp::min(viewport.end, widget.end);

        Some(Range::new(start, end))
    }
}

fn wrap_content(content: &str, width: usize) -> Vec<&str> {
    content
        .lines()
        .flat_map(|line| wrap_line(line, width))
        .collect()
}
