use std::iter;
use std::time::{Duration, Instant};

use anyhow::Result;
use clap::Parser;
use clap::builder::Styles;
use crossbeam_channel::{Select, bounded, unbounded};

mod command;
mod config;
mod event;
mod state;
mod tui;

use config::Config;
use event::handler::{
    ResponseEventHandler, TerminalEventHandler, TickEventHandler, ToolEventHandler,
};
use event::service::{
    ResponseEventService, TerminalEventService, TickEventService, ToolEventService,
};
use state::State;
use tui::Tui;

const MAX_RENDER_DELAY: Duration = Duration::from_millis(16);

#[derive(Parser)]
#[command(version, about)]
#[command(styles = Styles::default())]
struct Args {
    /// Relative path to the config file.
    #[arg(long, default_value = ".cakestry/config.toml")]
    config_path: String,
    /// Relative path to the log file.
    #[arg(long, default_value = "cakestry.log")]
    log_path: String,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let config = Config::from_file(&args.config_path)?;

    init_subscriber(&args.log_path);

    let mut state = State::build(config)?;
    let mut tui = Tui::build()?;

    let (term_tx, term_rx) = unbounded();
    // Avoid blocking tokio async tasks, otherwise a deadlock between runtime drop and `resp_rx` drop may happen.
    let (resp_tx, resp_rx) = unbounded();
    let (tool_tx, tool_rx) = unbounded();
    let (tick_tx, tick_rx) = bounded(1);

    let term_service = TerminalEventService::build()?;
    let resp_service = ResponseEventService::build(&state, resp_tx)?;
    let tool_service = ToolEventService::new(tool_tx);
    let tick_service = TickEventService::new(tick_tx);

    let term_handler = TerminalEventHandler::new(&resp_service, &tick_service);
    let resp_handler = ResponseEventHandler::new(&resp_service, &tick_service, tool_service);
    let tool_handler = ToolEventHandler::new(&resp_service);
    let tick_handler = TickEventHandler::new();

    term_service.run(term_tx);

    let mut select = Select::new();
    let term_index = select.recv(&term_rx);
    let resp_index = select.recv(&resp_rx);
    let tick_index = select.recv(&tick_rx);
    let tool_index = select.recv(&tool_rx);

    while !state.should_exit {
        tui.render(&mut state)?;

        let first = select.select();
        let start = Instant::now();

        // Drain events as much as possible until `MAX_RENDER_DELAY` is elapsed.
        for operation in iter::once(first).chain(iter::from_fn(|| {
            if start.elapsed() < MAX_RENDER_DELAY {
                select.try_select().ok()
            } else {
                None
            }
        })) {
            match operation.index() {
                index if index == term_index => {
                    // The second error is io::Error, which is unrecoverable.
                    let event = operation.recv(&term_rx)??;
                    term_handler.handle(event, &mut state)?;
                }
                index if index == resp_index => {
                    let event = operation.recv(&resp_rx)?;
                    resp_handler.handle(event, &mut state);
                }
                index if index == tick_index => {
                    let event = operation.recv(&tick_rx)?;
                    tick_handler.handle(event, &mut state);
                }
                index if index == tool_index => {
                    let event = operation.recv(&tool_rx)?;
                    tool_handler.handle(event, &mut state);
                }
                _ => unreachable!(),
            }
        }
    }

    Ok(())
}

/// Initialize the default global tracing subscriber.
fn init_subscriber(log_path: &str) {
    let appender = tracing_appender::rolling::never(".", log_path);

    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_env("CAKESTRY_LOG"))
        .with_ansi(false)
        .with_writer(appender)
        .init();
}
