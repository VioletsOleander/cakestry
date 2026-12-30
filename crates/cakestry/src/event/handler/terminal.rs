use anyhow::Result;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseEventKind};
use crossterm::terminal;

use crate::command::CommandHandler;
use crate::event::service::{ResponseEventService, TickEventService};
use crate::state::State;
use crate::state::session::turn::Turn;
use crate::state::session::{InteractionMode, Phase};

pub struct TerminalEventHandler<'a> {
    resp_service: &'a ResponseEventService,
    tick_service: &'a TickEventService,
}

impl<'a> TerminalEventHandler<'a> {
    pub fn new(resp_service: &'a ResponseEventService, tick_service: &'a TickEventService) -> Self {
        Self {
            resp_service,
            tick_service,
        }
    }

    pub fn handle(&self, event: Event, state: &mut State) -> Result<()> {
        match event {
            Event::Key(key) => match state.session().interaction_mode {
                InteractionMode::Prompt => self.handle_prompt_key(key, state),
                InteractionMode::Command => self.handle_command_key(key, state),
                InteractionMode::Scroll => self.handle_scroll_key(key, state)?,
            },
            Event::Mouse(mouse) => match mouse.kind {
                // Step size 3 is comfortable, step size 1 feels too sluggish.
                MouseEventKind::ScrollUp => scroll_up(state, 3),
                MouseEventKind::ScrollDown => scroll_down(state, 3),
                _ => (),
            },
            _ => (),
        };

        Ok(())
    }

    fn handle_prompt_key(&self, key: KeyEvent, state: &mut State) {
        match key.modifiers {
            KeyModifiers::CONTROL => match key.code {
                // CTRL-c: Exit prompt mode, enter command mode.
                KeyCode::Char('c') => {
                    state.session_mut().interaction_mode = InteractionMode::Command
                }
                // CTRL-s: Exit prompt mode, enter scroll mode.
                KeyCode::Char('s') => {
                    state.session_mut().interaction_mode = InteractionMode::Scroll
                }
                // CTRL-j: Break current line.
                KeyCode::Char('j') => state.session_mut().prompt_buffer.break_line(),
                // CTRL-w: Delete a word backward.
                KeyCode::Char('w') => state.session_mut().prompt_buffer.delete_word_backward(),
                // CTRL-u: Delete a line backward.
                KeyCode::Char('u') => state.session_mut().prompt_buffer.delete_line_backward(),
                _ => (),
            },
            KeyModifiers::SHIFT => {
                if let KeyCode::Char(ch) = key.code {
                    state.session_mut().prompt_buffer.insert_char(ch)
                }
            }
            KeyModifiers::NONE => match key.code {
                // Enter: Submit prompt.
                KeyCode::Enter => self.submit_prompt(state),
                KeyCode::Char(ch) => state.session_mut().prompt_buffer.insert_char(ch),
                KeyCode::Delete => state.session_mut().prompt_buffer.delete_char(),
                KeyCode::Backspace => state.session_mut().prompt_buffer.delete_prev_char(),
                KeyCode::Left => state.session_mut().prompt_buffer.move_cursor_left(),
                KeyCode::Right => state.session_mut().prompt_buffer.move_cursor_right(),
                KeyCode::Up => state.session_mut().prompt_buffer.move_cursor_up(),
                KeyCode::Down => state.session_mut().prompt_buffer.move_cursor_down(),
                _ => (),
            },
            _ => (),
        }
    }

    fn handle_command_key(&self, key: KeyEvent, state: &mut State) {
        match key.modifiers {
            KeyModifiers::CONTROL => match key.code {
                // CTRL-s: Exit command mode, enter scroll mode.
                KeyCode::Char('s') => {
                    state.command_buffer.clear();
                    state.session_mut().interaction_mode = InteractionMode::Scroll;
                }
                // CTRL-j: Break current line.
                KeyCode::Char('j') => state.command_buffer.break_line(),
                // CTRL-w: Delete a word backward.
                KeyCode::Char('w') => state.command_buffer.delete_word_backward(),
                // CTRL-u: Delete a line backward.
                KeyCode::Char('u') => state.command_buffer.delete_line_backward(),
                _ => (),
            },
            KeyModifiers::SHIFT if let KeyCode::Char(ch) = key.code => {
                state.command_buffer.insert_char(ch)
            }
            KeyModifiers::SHIFT => {}
            KeyModifiers::NONE => match key.code {
                // Esc: Exit command mode, enter prompt mode.
                KeyCode::Esc => {
                    state.command_buffer.clear();
                    state.session_mut().interaction_mode = InteractionMode::Prompt;
                }
                // Enter: Submit command.
                KeyCode::Enter => self.submit_command(state),
                // Backspace: Delete prev char or back to prompt mode.
                KeyCode::Backspace => {
                    if state.command_buffer.is_empty() {
                        state.session_mut().interaction_mode = InteractionMode::Prompt;
                    } else {
                        state.command_buffer.delete_prev_char();
                    }
                }
                KeyCode::Char(ch) => state.command_buffer.insert_char(ch),
                KeyCode::Delete => state.command_buffer.delete_char(),
                KeyCode::Left => state.command_buffer.move_cursor_left(),
                KeyCode::Right => state.command_buffer.move_cursor_right(),
                _ => (),
            },
            _ => (),
        }
    }

    fn handle_scroll_key(&self, key: KeyEvent, state: &mut State) -> Result<()> {
        match key.modifiers {
            KeyModifiers::CONTROL => match key.code {
                // CTRL-c: Exit scroll mode, enter command mode.
                KeyCode::Char('c') => {
                    state.session_mut().interaction_mode = InteractionMode::Command
                }
                // CTRL-u: Scroll up half screen.
                KeyCode::Char('u') => scroll_up(state, (terminal::size()?.1 / 2) as usize),
                // CTRL-d: Scroll down half screen.
                KeyCode::Char('d') => scroll_down(state, (terminal::size()?.1 / 2) as usize),
                // Ctrl-y: Scroll up 1/4 screen.
                KeyCode::Char('y') => scroll_up(state, (terminal::size()?.1 / 4) as usize),
                // Ctrl-e: Scroll down 1/4 screen.
                KeyCode::Char('e') => scroll_down(state, (terminal::size()?.1 / 4) as usize),
                // Ctrl-k: Scroll up 1 line.
                KeyCode::Char('k') => scroll_up(state, 1),
                // Ctrl-j: Scroll down 1 line.
                KeyCode::Char('j') => scroll_down(state, 1),
                _ => (),
            },
            KeyModifiers::NONE => match key.code {
                // Esc: Exit scroll mode, back to prompt mode.
                KeyCode::Esc => state.session_mut().interaction_mode = InteractionMode::Prompt,
                // i: Exit scroll mode, back to prompt mode.
                KeyCode::Char('i') => {
                    state.session_mut().interaction_mode = InteractionMode::Prompt
                }
                // Up: Scroll up one line.
                KeyCode::Up => scroll_up(state, 1),
                // Down: Scroll down one line.
                KeyCode::Down => scroll_down(state, 1),
                _ => (),
            },
            _ => (),
        };

        Ok(())
    }

    fn submit_prompt(&self, state: &mut State) {
        let session = state.session_mut();

        if matches!(session.phase, Phase::Standby)
            && let Some(prompt) = session.prompt_buffer.take_content()
        {
            session.turns.push(Turn::new(prompt));
            session.phase = Phase::Streaming {
                pending_tools: 0,
                staged_results: Vec::new(),
            };

            self.resp_service.create_responses(
                state.session().into(),
                state.enabled_tools(),
                state.model().to_owned(),
            );
            self.tick_service.enqueue();
        }
    }

    fn submit_command(&self, state: &mut State) {
        if let Some(command) = state.command_buffer.take_content() {
            CommandHandler::handle(command, state);
        }
    }
}

fn scroll_up(state: &mut State, delta: usize) {
    state.session_mut().scroll.up(delta);
}

fn scroll_down(state: &mut State, delta: usize) {
    state.session_mut().scroll.down(delta);
}
