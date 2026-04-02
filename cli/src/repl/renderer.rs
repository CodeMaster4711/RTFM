use crate::repl::{Message, Role};
use crate::repl::header::{LOGO_LINES, LOGO_HEIGHT, TAGLINE, VERSION};
use crossterm::{
    cursor,
    execute,
    style::{self, Print, Stylize},
    terminal::{self, ClearType},
};
use std::io::{self, Write};

const DIVIDER_CHAR: char = '─';

const COMMANDS: &[(&str, &str)] = &[
    ("/exit",  "exit rtfm"),
    ("/quit",  "exit rtfm"),
    ("/clear", "clear chat history"),
    ("/model", "show current model"),
];

pub struct Layout {
    pub cols: u16,
    pub rows: u16,
    #[allow(dead_code)]
    pub header_rows: u16,
    pub footer_rows: u16,
    pub chat_start: u16,
    pub chat_end: u16,
}

impl Layout {
    pub fn compute() -> Self {
        let (cols, rows) = terminal::size().unwrap_or((80, 24));
        let header_rows = LOGO_HEIGHT + 3;
        let footer_rows = 3;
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
    streaming: bool,
    model: &str,
) {
    let l = Layout::compute();

    execute!(stdout, terminal::Clear(ClearType::All)).unwrap();

    render_header(stdout, &l, model);
    render_messages(stdout, &l, messages);
    render_footer(stdout, &l, input, streaming);

    stdout.flush().unwrap();
}

fn render_header(stdout: &mut io::Stdout, l: &Layout, model: &str) {
    let cols = l.cols as usize;

    for (i, line) in LOGO_LINES.iter().enumerate() {
        execute!(stdout, cursor::MoveTo(2, i as u16), Print(line)).unwrap();
    }

    let version_str = format!("v{}  {}  ", VERSION, model);
    let tag_col = cols.saturating_sub(version_str.chars().count() + 2);

    execute!(
        stdout,
        cursor::MoveTo(2, LOGO_HEIGHT),
        Print(TAGLINE),
    )
    .unwrap();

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

fn render_messages(stdout: &mut io::Stdout, l: &Layout, messages: &[Message]) {
    let cols = l.cols as usize;
    let chat_height = l.chat_height();
    let lines = build_message_lines(messages, cols, chat_height);

    for (i, (text, is_user)) in lines.iter().enumerate() {
        let row = l.chat_start + i as u16;
        execute!(stdout, cursor::MoveTo(0, row)).unwrap();
        if *is_user {
            execute!(stdout, Print(style::style(text).bold())).unwrap();
        } else {
            execute!(stdout, Print(text)).unwrap();
        }
    }
}

fn render_footer(stdout: &mut io::Stdout, l: &Layout, input: &str, streaming: bool) {
    let cols = l.cols as usize;
    let divider_row = l.rows - l.footer_rows;
    let input_row = divider_row + 1;
    let hint_row = divider_row + 2;

    let divider: String = std::iter::repeat(DIVIDER_CHAR).take(cols).collect();
    execute!(
        stdout,
        cursor::MoveTo(0, divider_row),
        Print(style::style(&divider).dark_grey()),
    )
    .unwrap();

    if streaming {
        execute!(
            stdout,
            cursor::MoveTo(2, input_row),
            Print(style::style("...").dark_grey()),
        )
        .unwrap();
    } else {
        execute!(
            stdout,
            cursor::MoveTo(2, input_row),
            Print(input),
        )
        .unwrap();

        let cursor_col = 2 + input.chars().count() as u16;
        execute!(
            stdout,
            cursor::MoveTo(cursor_col, input_row),
            Print(style::style(" ").negative()),
        )
        .unwrap();
    }

    if !streaming {
        if let Some(hint) = command_hint(input) {
            execute!(
                stdout,
                cursor::MoveTo(2, hint_row),
                Print(style::style(hint).dark_grey()),
            )
            .unwrap();
        }
    }
}

fn command_hint(input: &str) -> Option<String> {
    if !input.starts_with('/') {
        return None;
    }
    let matches: Vec<_> = COMMANDS
        .iter()
        .filter(|(cmd, _)| cmd.starts_with(input))
        .collect();

    if matches.is_empty() {
        return None;
    }
    let parts: Vec<String> = matches
        .iter()
        .map(|(cmd, desc)| format!("{cmd}  {desc}"))
        .collect();
    Some(parts.join("    "))
}

fn build_message_lines(
    messages: &[Message],
    cols: usize,
    max_lines: usize,
) -> Vec<(String, bool)> {
    let mut lines: Vec<(String, bool)> = Vec::new();
    let content_width = cols.saturating_sub(4);

    for msg in messages {
        let is_user = matches!(msg.role, Role::User);
        let wrapped = wrap(&msg.content, content_width);

        for chunk in &wrapped {
            if is_user {
                let pad = cols.saturating_sub(chunk.chars().count() + 4);
                lines.push((format!("{}{}", " ".repeat(pad), chunk), true));
            } else {
                lines.push((format!("  {chunk}"), false));
            }
        }
        lines.push((String::new(), false));
    }

    if lines.len() > max_lines {
        let skip = lines.len() - max_lines;
        lines[skip..].to_vec()
    } else {
        lines
    }
}

fn wrap(text: &str, width: usize) -> Vec<String> {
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
