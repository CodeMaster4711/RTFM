mod header;
mod input;
mod renderer;

use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyModifiers},
    execute,
    terminal::{self, ClearType},
};
use std::io;

pub struct Message {
    pub role: Role,
    pub content: String,
}

#[allow(dead_code)]
pub enum Role {
    User,
    Assistant,
}

pub async fn run() {
    let mut stdout = io::stdout();

    terminal::enable_raw_mode().unwrap();
    execute!(
        stdout,
        terminal::EnterAlternateScreen,
        cursor::Hide,
        terminal::Clear(ClearType::All),
    )
    .unwrap();

    header::render(&mut stdout).await;

    let mut messages: Vec<Message> = Vec::new();
    let mut input_buf = String::new();

    renderer::render_layout(&mut stdout, &messages, &input_buf);

    loop {
        if let Ok(Event::Key(key)) = event::read() {
            match (key.code, key.modifiers) {
                (KeyCode::Char('c'), KeyModifiers::CONTROL) => break,
                (KeyCode::Char('d'), KeyModifiers::CONTROL) => break,
                (KeyCode::Enter, _) => {
                    let trimmed = input_buf.trim().to_owned();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if trimmed == "/exit" || trimmed == "/quit" {
                        break;
                    }
                    messages.push(Message {
                        role: Role::User,
                        content: trimmed,
                    });
                    input_buf.clear();
                    renderer::render_layout(&mut stdout, &messages, &input_buf);
                }
                (KeyCode::Backspace, _) => {
                    input_buf.pop();
                    renderer::render_layout(&mut stdout, &messages, &input_buf);
                }
                (KeyCode::Char(c), _) => {
                    input_buf.push(c);
                    renderer::render_layout(&mut stdout, &messages, &input_buf);
                }
                _ => {}
            }
        }
    }

    execute!(
        stdout,
        cursor::Show,
        terminal::LeaveAlternateScreen,
    )
    .unwrap();
    terminal::disable_raw_mode().unwrap();
}
