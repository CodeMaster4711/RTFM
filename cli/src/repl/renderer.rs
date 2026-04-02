use crate::repl::{Message, Role};
use crossterm::{
    cursor,
    execute,
    style::Print,
    terminal::{self, ClearType},
};
use std::io::{self, Write};

const PROMPT: &str = "> ";
const USER_PREFIX: &str = "you  ";
const ASSISTANT_PREFIX: &str = "rtfm ";
const DIVIDER_CHAR: char = '─';

pub fn render_layout(stdout: &mut io::Stdout, messages: &[Message], input: &str, streaming: bool) {
    let (cols, rows) = terminal::size().unwrap_or((80, 24));

    execute!(stdout, terminal::Clear(ClearType::All)).unwrap();

    let divider: String = std::iter::repeat(DIVIDER_CHAR).take(cols as usize).collect();

    let header_row = 0u16;
    let footer_row = rows - 1;
    let input_row = rows - 2;
    let chat_start = header_row + 2;
    let chat_end = input_row - 1;
    let chat_height = (chat_end - chat_start) as usize;

    execute!(stdout, cursor::MoveTo(0, header_row), Print("  rtfm")).unwrap();
    execute!(stdout, cursor::MoveTo(0, header_row + 1), Print(&divider)).unwrap();

    let visible_messages = render_message_lines(messages, cols as usize, chat_height);
    for (i, line) in visible_messages.iter().enumerate() {
        execute!(
            stdout,
            cursor::MoveTo(0, chat_start + i as u16),
            Print(line),
        )
        .unwrap();
    }

    execute!(stdout, cursor::MoveTo(0, input_row), Print(&divider)).unwrap();

    let prompt_line = if streaming {
        format!("  {} thinking...", PROMPT)
    } else {
        format!("  {}{}", PROMPT, input)
    };
    execute!(stdout, cursor::MoveTo(0, footer_row), Print(&prompt_line)).unwrap();

    stdout.flush().unwrap();
}

fn render_message_lines(messages: &[Message], cols: usize, max_lines: usize) -> Vec<String> {
    let content_width = cols.saturating_sub(8);
    let mut lines: Vec<String> = Vec::new();

    for msg in messages {
        let (prefix, align_right) = match msg.role {
            Role::User => (USER_PREFIX, true),
            Role::Assistant => (ASSISTANT_PREFIX, false),
        };

        let wrapped = wrap(&msg.content, content_width);
        for (i, chunk) in wrapped.iter().enumerate() {
            let label = if i == 0 { prefix } else { "     " };
            if align_right {
                let line = format_right(label, chunk, cols);
                lines.push(line);
            } else {
                lines.push(format!("  {}  {}", label, chunk));
            }
        }
        lines.push(String::new());
    }

    if lines.len() > max_lines {
        let skip = lines.len() - max_lines;
        lines[skip..].to_vec()
    } else {
        lines
    }
}

fn format_right(label: &str, content: &str, cols: usize) -> String {
    let text = format!("{}  {}", label, content);
    let len = text.chars().count();
    if len >= cols {
        return text;
    }
    let pad = cols - len - 2;
    format!("{}{}", " ".repeat(pad), text)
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
