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
use tokio::task::JoinHandle;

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

    header::render_splash(&mut stdout).await;

    let client = Client::new();
    let model = resolve_model(&client).await;

    let mut messages: Vec<Message> = Vec::new();
    let mut ollama_history: Vec<ollama::OllamaMessage> = Vec::new();
    let mut input_buf = String::new();
    let mut state = AppState::Idle;
    let mut spinner_frame: Option<usize> = None;
    let mut menu_selected: Option<usize> = None;

    let (stream_tx, mut stream_rx) = mpsc::channel::<ollama::StreamEvent>(256);
    let mut term_events = EventStream::new();
    let mut spinner_handle: Option<JoinHandle<()>> = None;

    renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None);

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

                let filtered = renderer::filtered_commands(&input_buf);
                let menu_open = input_buf.starts_with('/');

                match (key.code, key.modifiers) {
                    (KeyCode::Char('c'), KeyModifiers::CONTROL) => break,
                    (KeyCode::Char('d'), KeyModifiers::CONTROL) => break,

                    (KeyCode::Up, _) if menu_open && !filtered.is_empty() => {
                        menu_selected = Some(match menu_selected {
                            None => 0,
                            Some(0) => filtered.len() - 1,
                            Some(n) => n - 1,
                        });
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected);
                    }

                    (KeyCode::Down, _) if menu_open && !filtered.is_empty() => {
                        menu_selected = Some(match menu_selected {
                            None => 0,
                            Some(n) => (n + 1) % filtered.len(),
                        });
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected);
                    }

                    (KeyCode::Tab, _) if menu_open && !filtered.is_empty() => {
                        let idx = menu_selected.unwrap_or(0);
                        input_buf = filtered[idx % filtered.len()].0.to_owned();
                        menu_selected = None;
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None);
                    }

                    (KeyCode::Esc, _) if menu_open => {
                        menu_selected = None;
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None);
                    }

                    (KeyCode::Enter, _) => {
                        let cmd = if let Some(idx) = menu_selected {
                            if menu_open && idx < filtered.len() {
                                Some(filtered[idx].0.to_owned())
                            } else {
                                None
                            }
                        } else {
                            None
                        };

                        let trimmed = cmd.unwrap_or_else(|| input_buf.trim().to_owned());
                        menu_selected = None;

                        if trimmed.is_empty() {
                            continue;
                        }

                        match trimmed.as_str() {
                            "/exit" | "/quit" => break,
                            "/clear" => {
                                messages.clear();
                                ollama_history.clear();
                                input_buf.clear();
                                renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None);
                                continue;
                            }
                            "/model" => {
                                messages.push(Message {
                                    role: Role::Assistant,
                                    content: format!("model: {model}"),
                                });
                                input_buf.clear();
                                renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None);
                                continue;
                            }
                            _ => {}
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
                        spinner_frame = Some(0);

                        renderer::render_layout(&mut stdout, &messages, &input_buf, spinner_frame, &model, None);

                        let tx = stream_tx.clone();
                        let c = client.clone();
                        let m = model.clone();
                        let h = ollama_history.clone();
                        tokio::spawn(ollama::stream_chat(c, m, h, tx));

                        let spinner_tx = stream_tx.clone();
                        let handle = tokio::spawn(ollama::spinner_task(spinner_tx));
                        spinner_handle = Some(handle);
                    }

                    (KeyCode::Backspace, _) => {
                        input_buf.pop();
                        if !input_buf.starts_with('/') {
                            menu_selected = None;
                        }
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected);
                    }

                    (KeyCode::Char(c), _) => {
                        input_buf.push(c);
                        if !input_buf.starts_with('/') {
                            menu_selected = None;
                        }
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected);
                    }

                    _ => {}
                }
            }

            maybe_stream = stream_rx.recv(), if matches!(state, AppState::Streaming) => {
                match maybe_stream {
                    Some(ollama::StreamEvent::SpinnerTick(frame)) => {
                        spinner_frame = Some(frame);
                        renderer::render_layout(&mut stdout, &messages, &input_buf, spinner_frame, &model, None);
                    }
                    Some(ollama::StreamEvent::Token(token)) => {
                        if let Some(last) = messages.last_mut() {
                            last.content.push_str(&token);
                        }
                        renderer::render_layout(&mut stdout, &messages, &input_buf, spinner_frame, &model, None);
                    }
                    Some(ollama::StreamEvent::Done) => {
                        if let Some(handle) = spinner_handle.take() {
                            handle.abort();
                        }
                        if let Some(last) = messages.last() {
                            ollama_history.push(ollama::OllamaMessage {
                                role: "assistant",
                                content: last.content.clone(),
                            });
                        }
                        state = AppState::Idle;
                        spinner_frame = None;
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None);
                    }
                    Some(ollama::StreamEvent::Error(e)) => {
                        if let Some(handle) = spinner_handle.take() {
                            handle.abort();
                        }
                        if let Some(last) = messages.last_mut() {
                            last.content = format!("error: {e}");
                        }
                        state = AppState::Idle;
                        spinner_frame = None;
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None);
                    }
                    None => {}
                }
            }
        }
    }

    if let Some(handle) = spinner_handle.take() {
        handle.abort();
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
