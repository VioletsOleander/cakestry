const TICK_ICONS: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub fn tick_icon(tick: usize) -> &'static str {
    TICK_ICONS[tick % TICK_ICONS.len()]
}
