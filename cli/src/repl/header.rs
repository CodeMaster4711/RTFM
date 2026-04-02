use crossterm::{
    cursor,
    execute,
    style::Print,
    terminal::{self, ClearType},
};
use std::io::{self, Write};
use std::time::Duration;

pub const LOGO_LINES: &[&str] = &[
    r" ██████╗ ████████╗███████╗███╗   ███╗",
    r" ██╔══██╗╚══██╔══╝██╔════╝████╗ ████║",
    r" ██████╔╝   ██║   █████╗  ██╔████╔██║",
    r" ██╔══██╗   ██║   ██╔══╝  ██║╚██╔╝██║",
    r" ██║  ██║   ██║   ██║     ██║ ╚═╝ ██║",
    r" ╚═╝  ╚═╝   ╚═╝   ╚═╝     ╚═╝     ╚═╝",
];

pub const TAGLINE: &str = "Read The Fucking Manual";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const LOGO_HEIGHT: u16 = 6;

pub async fn render_splash(stdout: &mut io::Stdout) {
    let (cols, rows) = terminal::size().unwrap_or((80, 24));
    let start_row = rows / 2 - LOGO_HEIGHT / 2 - 1;

    execute!(stdout, terminal::Clear(ClearType::All)).unwrap();

    for (i, line) in LOGO_LINES.iter().enumerate() {
        let padded = pad_center(line, cols as usize);
        execute!(
            stdout,
            cursor::MoveTo(0, start_row + i as u16),
            Print(&padded),
        )
        .unwrap();
        stdout.flush().unwrap();
        tokio::time::sleep(Duration::from_millis(40)).await;
    }

    let tag_row = start_row + LOGO_HEIGHT + 1;
    type_out(stdout, TAGLINE, cols, tag_row).await;

    tokio::time::sleep(Duration::from_millis(500)).await;
}

async fn type_out(stdout: &mut io::Stdout, text: &str, cols: u16, row: u16) {
    let mut rendered = String::new();
    for ch in text.chars() {
        rendered.push(ch);
        let padded = pad_center(&rendered, cols as usize);
        execute!(stdout, cursor::MoveTo(0, row), Print(&padded)).unwrap();
        stdout.flush().unwrap();
        tokio::time::sleep(Duration::from_millis(45)).await;
    }
}

fn pad_center(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        return text.to_owned();
    }
    let pad = (width - len) / 2;
    format!("{}{}", " ".repeat(pad), text)
}
