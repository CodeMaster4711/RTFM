mod header;
mod input;
mod ollama;
mod renderer;

use crossterm::{
    cursor,
    event::{Event, EventStream, KeyCode, KeyModifiers},
    execute,
    terminal::{self, ClearType},
};
use futures_util::StreamExt;
use reqwest::Client;
use std::io;
use tokio::sync::mpsc;

pub struct Message {
    pub role: Role,
    pub content: String,
}

#[allow(dead_code)]
pub enum Role {
    User,
    Assistant,
}

enum AppState {
    Idle,
    Streaming,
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

    let client = Client::new();
    let model = resolve_model(&client).await;

    let mut messages: Vec<Message> = Vec::new();
    let mut ollama_history: Vec<ollama::OllamaMessage> = Vec::new();
    let mut input_buf = String::new();
    let mut state = AppState::Idle;

    let (stream_tx, mut stream_rx) = mpsc::channel::<ollama::StreamEvent>(256);
    let mut term_events = EventStream::new();

    renderer::render_layout(&mut stdout, &messages, &input_buf, false);

    loop {
        tokio::select! {
            maybe_event = term_events.next() => {
                let Some(Ok(Event::Key(key))) = maybe_event else { continue };

                if matches!(state, AppState::Streaming) {
                    if key.code == KeyCode::Char('c') && key.modifiers == KeyModifiers::CONTROL {
                        break;
                    }
                    continue;
                }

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

                        ollama_history.push(ollama::OllamaMessage {
                            role: "user",
                            content: trimmed.clone(),
                        });
                        messages.push(Message {
                            role: Role::User,
                            content: trimmed,
                        });
                        messages.push(Message {
                            role: Role::Assistant,
                            content: String::new(),
                        });
                        input_buf.clear();
                        state = AppState::Streaming;

                        renderer::render_layout(&mut stdout, &messages, &input_buf, true);

                        let tx = stream_tx.clone();
                        let c = client.clone();
                        let m = model.clone();
                        let h = ollama_history.clone();
                        tokio::spawn(ollama::stream_chat(c, m, h, tx));
                    }
                    (KeyCode::Backspace, _) => {
                        input_buf.pop();
                        renderer::render_layout(&mut stdout, &messages, &input_buf, false);
                    }
                    (KeyCode::Char(c), _) => {
                        input_buf.push(c);
                        renderer::render_layout(&mut stdout, &messages, &input_buf, false);
                    }
                    _ => {}
                }
            }

            maybe_stream = stream_rx.recv(), if matches!(state, AppState::Streaming) => {
                match maybe_stream {
                    Some(ollama::StreamEvent::Token(token)) => {
                        if let Some(last) = messages.last_mut() {
                            last.content.push_str(&token);
                        }
                        renderer::render_layout(&mut stdout, &messages, &input_buf, true);
                    }
                    Some(ollama::StreamEvent::Done) => {
                        if let Some(last) = messages.last() {
                            ollama_history.push(ollama::OllamaMessage {
                                role: "assistant",
                                content: last.content.clone(),
                            });
                        }
                        state = AppState::Idle;
                        renderer::render_layout(&mut stdout, &messages, &input_buf, false);
                    }
                    Some(ollama::StreamEvent::Error(e)) => {
                        if let Some(last) = messages.last_mut() {
                            last.content = format!("error: {e}");
                        }
                        state = AppState::Idle;
                        renderer::render_layout(&mut stdout, &messages, &input_buf, false);
                    }
                    None => {}
                }
            }
        }
    }

    execute!(stdout, cursor::Show, terminal::LeaveAlternateScreen).unwrap();
    terminal::disable_raw_mode().unwrap();
}

async fn resolve_model(client: &Client) -> String {
    match ollama::list_models(client).await {
        Ok(models) if !models.is_empty() => models.into_iter().next().unwrap(),
        _ => "llama3".to_owned(),
    }
}
