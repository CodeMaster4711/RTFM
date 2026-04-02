use crate::core::agent_mode::AgentMode;
use crate::repl::header::{LOGO_HEIGHT, LOGO_LINES, TAGLINE, VERSION};
use crate::repl::markdown::{self, StyledLine};
use crate::repl::{Message, Role};
use crossterm::{
    cursor,
    execute,
    style::{self, ContentStyle, Print, PrintStyledContent, StyledContent, Stylize},
    terminal::{self, ClearType},
};
use std::io::{self, Write};

const DIVIDER_CHAR: char = '─';
const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub const COMMANDS: &[(&str, &str)] = &[
    ("/clear", "clear chat history"),
    ("/model", "show current model"),
    ("/exit", "exit rtfm"),
    ("/quit", "exit rtfm"),
];

#[allow(dead_code)]
pub struct Layout {
    pub cols: u16,
    pub rows: u16,
    pub header_rows: u16,
    pub footer_rows: u16,
    pub chat_start: u16,
    pub chat_end: u16,
}

impl Layout {
    pub fn compute(menu_open: bool) -> Self {
        let (cols, rows) = terminal::size().unwrap_or((80, 24));
        let header_rows = LOGO_HEIGHT + 3;
        let menu_height = if menu_open { COMMANDS.len() as u16 + 1 } else { 0 };
        let footer_rows = 3 + menu_height;
        let chat_start = header_rows;
        let chat_end = rows.saturating_sub(footer_rows);
        Self { cols, rows, header_rows, footer_rows, chat_start, chat_end }
    }

    pub fn chat_height(&self) -> usize {
        self.chat_end.saturating_sub(self.chat_start) as usize
    }
}

pub fn render_layout(
    stdout: &mut io::Stdout,
    messages: &[Message],
    input: &str,
    spinner_frame: Option<usize>,
    model: &str,
    menu_selected: Option<usize>,
    mode: AgentMode,
) {
    let filtered = filtered_commands(input);
    let menu_open = !filtered.is_empty() && input.starts_with('/');
    let l = Layout::compute(menu_open);

    execute!(stdout, terminal::Clear(ClearType::All)).unwrap();

    render_header(stdout, &l, model);
    render_messages(stdout, &l, messages, spinner_frame);
    render_footer(stdout, &l, input, spinner_frame, menu_open, &filtered, menu_selected, mode);

    stdout.flush().unwrap();
}

fn render_header(stdout: &mut io::Stdout, l: &Layout, model: &str) {
    let cols = l.cols as usize;

    for (i, line) in LOGO_LINES.iter().enumerate() {
        execute!(stdout, cursor::MoveTo(2, i as u16), Print(line)).unwrap();
    }

    execute!(stdout, cursor::MoveTo(2, LOGO_HEIGHT), Print(TAGLINE)).unwrap();

    let version_str = format!("v{}  {}", VERSION, model);
    let tag_col = cols.saturating_sub(version_str.chars().count() + 2);
    execute!(
        stdout,
        cursor::MoveTo(tag_col as u16, LOGO_HEIGHT),
        Print(style::style(&version_str).dark_grey()),
    )
    .unwrap();

    let divider: String = std::iter::repeat(DIVIDER_CHAR).take(cols).collect();
    execute!(
        stdout,
        cursor::MoveTo(0, LOGO_HEIGHT + 1),
        Print(style::style(&divider).dark_grey()),
    )
    .unwrap();
}

fn render_messages(
    stdout: &mut io::Stdout,
    l: &Layout,
    messages: &[Message],
    spinner_frame: Option<usize>,
) {
    let cols = l.cols as usize;
    let chat_height = l.chat_height();
    let lines = build_display_lines(messages, cols, chat_height, spinner_frame);

    for (i, line) in lines.iter().enumerate() {
        let row = l.chat_start + i as u16;
        execute!(stdout, cursor::MoveTo(0, row)).unwrap();
        render_styled_line(stdout, line);
    }
}

fn render_styled_line(stdout: &mut io::Stdout, line: &DisplayLine) {
    match line {
        DisplayLine::User(text) => {
            execute!(stdout, Print(style::style(text).bold())).unwrap();
        }
        DisplayLine::Styled(styled) => {
            let indent = " ".repeat(styled.indent + 2);
            if !indent.is_empty() {
                execute!(stdout, Print(&indent)).unwrap();
            }
            for seg in &styled.segments {
                let sc: StyledContent<String> =
                    StyledContent::new(seg.style.clone(), seg.text.clone());
                execute!(stdout, PrintStyledContent(sc)).unwrap();
            }
        }
        DisplayLine::Spinner(text) => {
            execute!(stdout, Print(style::style(text).dark_grey())).unwrap();
        }
        DisplayLine::Empty => {}
    }
}

fn render_footer(
    stdout: &mut io::Stdout,
    l: &Layout,
    input: &str,
    spinner_frame: Option<usize>,
    menu_open: bool,
    filtered: &[(&str, &str)],
    menu_selected: Option<usize>,
    mode: AgentMode,
) {
    let cols = l.cols as usize;
    let divider_row = l.chat_end;
    let input_row = divider_row + 1;
    let mode_row = divider_row + 2;

    let divider: String = std::iter::repeat(DIVIDER_CHAR).take(cols).collect();
    execute!(
        stdout,
        cursor::MoveTo(0, divider_row),
        Print(style::style(&divider).dark_grey()),
    )
    .unwrap();

    if spinner_frame.is_some() {
        execute!(
            stdout,
            cursor::MoveTo(2, input_row),
            Print(style::style("...").dark_grey()),
        )
        .unwrap();
    } else {
        execute!(stdout, cursor::MoveTo(2, input_row), Print(input)).unwrap();
        let cursor_col = 2 + input.chars().count() as u16;
        execute!(
            stdout,
            cursor::MoveTo(cursor_col, input_row),
            Print(style::style(" ").negative()),
        )
        .unwrap();
    }

    let mode_label = format!("  {} [shift+tab]", mode.label());
    execute!(
        stdout,
        cursor::MoveTo(0, mode_row),
        Print(style::style(&mode_label).dark_grey()),
    )
    .unwrap();

    if menu_open && !filtered.is_empty() {
        let menu_start = mode_row + 1;
        let sep: String = std::iter::repeat(DIVIDER_CHAR).take(cols).collect();
        execute!(
            stdout,
            cursor::MoveTo(0, menu_start),
            Print(style::style(&sep).dark_grey()),
        )
        .unwrap();

        for (i, (cmd, desc)) in filtered.iter().enumerate() {
            let row = menu_start + 1 + i as u16;
            let selected = menu_selected.map_or(false, |s| s == i);
            let line = format!("  {cmd:<12}  {desc}");
            execute!(stdout, cursor::MoveTo(0, row)).unwrap();
            if selected {
                execute!(stdout, Print(style::style(&line).negative())).unwrap();
            } else {
                execute!(stdout, Print(style::style(&line).dark_grey())).unwrap();
            }
        }
    }
}

pub fn filtered_commands(input: &str) -> Vec<(&'static str, &'static str)> {
    if !input.starts_with('/') {
        return vec![];
    }
    COMMANDS
        .iter()
        .filter(|(cmd, _)| input == "/" || cmd.starts_with(input))
        .map(|&(cmd, desc)| (cmd, desc))
        .collect()
}

enum DisplayLine {
    User(String),
    Styled(StyledLine),
    Spinner(String),
    Empty,
}

fn build_display_lines(
    messages: &[Message],
    cols: usize,
    max_lines: usize,
    spinner_frame: Option<usize>,
) -> Vec<DisplayLine> {
    let mut lines: Vec<DisplayLine> = Vec::new();
    let content_width = cols.saturating_sub(4);

    for (idx, msg) in messages.iter().enumerate() {
        let is_user = matches!(msg.role, Role::User);
        let is_last = idx == messages.len() - 1;

        if !is_user && msg.content.is_empty() && is_last {
            if let Some(frame) = spinner_frame {
                let spinner = SPINNER_FRAMES[frame % SPINNER_FRAMES.len()];
                lines.push(DisplayLine::Spinner(format!("  {spinner}")));
                lines.push(DisplayLine::Empty);
            }
            continue;
        }

        if is_user {
            let user_width = content_width;
            for word_line in msg.content.lines() {
                let chunks = simple_wrap(word_line, user_width);
                for chunk in chunks {
                    let pad = cols.saturating_sub(chunk.chars().count() + 4);
                    lines.push(DisplayLine::User(format!("{}{}", " ".repeat(pad), chunk)));
                }
            }
        } else {
            let styled = markdown::parse(&msg.content);
            let wrapped = markdown::wrap_styled(styled, content_width);
            let total = wrapped.len();
            for (i, mut sl) in wrapped.into_iter().enumerate() {
                let is_last_line = is_last && i == total - 1;
                if is_last_line {
                    if let Some(frame) = spinner_frame {
                        let spinner = SPINNER_FRAMES[frame % SPINNER_FRAMES.len()];
                        sl.segments.push(crate::repl::markdown::Segment {
                            text: format!(" {spinner}"),
                            style: ContentStyle::default(),
                        });
                    }
                }
                lines.push(DisplayLine::Styled(sl));
            }
        }

        lines.push(DisplayLine::Empty);
    }

    if lines.len() > max_lines {
        let skip = lines.len() - max_lines;
        lines.into_iter().skip(skip).collect()
    } else {
        lines
    }
}

fn simple_wrap(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![text.to_owned()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if current.chars().count() + 1 + word.chars().count() <= width {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(current.clone());
            current = word.to_owned();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}
