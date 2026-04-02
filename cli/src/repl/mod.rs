mod header;
mod input;
mod markdown;
mod renderer;

use crate::backend::ollama::{spinner_task, OllamaBackend};
use crate::backend::Backend;
use crate::core::agent_mode::{AgentMode, ToolCall, parse_tool_calls};
use crate::core::executor::{ExecuteResult, execute};
use crate::core::session::Session;
use crate::core::types::StreamEvent;
use crate::indexer::Index;
use crate::repl::renderer::{DiffLine, diff_for_create, diff_for_edit, render_consent, render_full};
use crossterm::{
    cursor,
    event::{Event, EventStream, KeyCode, KeyEvent, KeyModifiers},
    execute,
    terminal::{self, ClearType},
};
use futures_util::StreamExt;
use reqwest::Client;
use std::env;
use std::io;
use std::sync::Arc;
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

fn build_system_prompt(index: &Index) -> String {
    let tree = index.file_tree();
    let mut prompt = format!(
        "You are RTFM, a coding assistant. Working directory: {}\n\nProject files:\n",
        index.root.display()
    );
    for path in &tree {
        prompt.push_str("  ");
        prompt.push_str(path);
        prompt.push('\n');
    }
    prompt.push_str("\nSignatures by file:\n");
    for entry in &index.files {
        if entry.signatures.is_empty() {
            continue;
        }
        let rel = entry.path.strip_prefix(&index.root).unwrap_or(&entry.path);
        prompt.push_str(&format!("  {}: ", rel.display()));
        prompt.push_str(&entry.signatures.join(", "));
        prompt.push('\n');
    }
    prompt.push_str(
        "\nYou can perform file operations using tool calls. Wrap each call in <tool>...</tool> tags with JSON:\n\
        <tool>{\"tool\": \"create_file\", \"args\": {\"path\": \"...\", \"content\": \"...\"}}</tool>\n\
        <tool>{\"tool\": \"write_file\", \"args\": {\"path\": \"...\", \"content\": \"...\"}}</tool>\n\
        <tool>{\"tool\": \"edit_file\", \"args\": {\"path\": \"...\", \"search\": \"...\", \"replace\": \"...\"}}</tool>\n\
        <tool>{\"tool\": \"read_file\", \"args\": {\"path\": \"...\"}}</tool>\n\
        <tool>{\"tool\": \"run_shell\", \"args\": {\"command\": \"...\"}}</tool>\n\
        Always explain what you are doing before the tool call."
    );
    prompt
}

fn diff_lines_for_call(call: &ToolCall) -> Vec<DiffLine> {
    match call {
        ToolCall::CreateFile { content, .. } => diff_for_create(content),
        ToolCall::WriteFile { content, .. } => diff_for_create(content),
        ToolCall::EditFile { search, replace, .. } => diff_for_edit(search, replace),
        _ => vec![],
    }
}

fn consent_in_screen(stdout: &mut io::Stdout, call: &ToolCall) -> bool {
    let desc = call.description();
    let diff = diff_lines_for_call(call);
    render_consent(stdout, &desc, &diff);

    loop {
        match crossterm::event::read() {
            Ok(Event::Key(k)) => match k.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => return true,
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Enter => {
                    return false
                }
                _ => {}
            },
            _ => return false,
        }
    }
}

pub async fn run(index: Option<Index>) {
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
    let backend = Arc::new(OllamaBackend::new(client, model.clone()));

    let mut messages: Vec<Message> = Vec::new();
    let system_prompt = index.as_ref().map(build_system_prompt);
    let mut session = Session::new(system_prompt);
    let mut input_buf = String::new();
    let mut state = AppState::Idle;
    let mut spinner_frame: Option<usize> = None;
    let mut menu_selected: Option<usize> = None;
    let mut mode = AgentMode::Normal;

    let root = env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));

    let (stream_tx, mut stream_rx) = mpsc::channel::<StreamEvent>(256);
    let mut term_events = EventStream::new();
    let mut spinner_handle: Option<JoinHandle<()>> = None;

    render_full(&mut stdout);
    renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, None);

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

                if is_shift_tab(&key) {
                    mode = mode.next();
                    renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected, mode, None);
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
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected, mode, None);
                    }

                    (KeyCode::Down, _) if menu_open && !filtered.is_empty() => {
                        menu_selected = Some(match menu_selected {
                            None => 0,
                            Some(n) => (n + 1) % filtered.len(),
                        });
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected, mode, None);
                    }

                    (KeyCode::Tab, _) if menu_open && !filtered.is_empty() => {
                        let idx = menu_selected.unwrap_or(0);
                        input_buf = filtered[idx % filtered.len()].0.to_owned();
                        menu_selected = None;
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, None);
                    }

                    (KeyCode::Esc, _) if menu_open => {
                        menu_selected = None;
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, None);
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
                                session.clear();
                                input_buf.clear();
                                renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, None);
                                continue;
                            }
                            "/model" => {
                                messages.push(Message {
                                    role: Role::Assistant,
                                    content: format!("model: {model}"),
                                });
                                input_buf.clear();
                                renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, None);
                                continue;
                            }
                            _ => {}
                        }

                        session.push_user(trimmed.clone());
                        messages.push(Message { role: Role::User, content: trimmed });
                        messages.push(Message { role: Role::Assistant, content: String::new() });
                        input_buf.clear();
                        state = AppState::Streaming;
                        spinner_frame = Some(0);

                        renderer::render_layout(&mut stdout, &messages, &input_buf, spinner_frame, &model, None, mode, None);

                        let tx = stream_tx.clone();
                        let turns = session.turns_for_request();
                        let b = Arc::clone(&backend);
                        tokio::spawn(async move { b.stream_completion(turns, tx).await });

                        let spinner_tx = stream_tx.clone();
                        spinner_handle = Some(tokio::spawn(spinner_task(spinner_tx)));
                    }

                    (KeyCode::Backspace, _) => {
                        input_buf.pop();
                        if !input_buf.starts_with('/') {
                            menu_selected = None;
                        }
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected, mode, None);
                    }

                    (KeyCode::Char(c), _) => {
                        input_buf.push(c);
                        if !input_buf.starts_with('/') {
                            menu_selected = None;
                        }
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected, mode, None);
                    }

                    _ => {}
                }
            }

            maybe_stream = stream_rx.recv(), if matches!(state, AppState::Streaming) => {
                match maybe_stream {
                    Some(StreamEvent::SpinnerTick(frame)) => {
                        spinner_frame = Some(frame);
                        renderer::render_layout(&mut stdout, &messages, &input_buf, spinner_frame, &model, None, mode, None);
                    }
                    Some(StreamEvent::Token(token)) => {
                        if let Some(last) = messages.last_mut() {
                            last.content.push_str(&token);
                        }
                        renderer::render_layout(&mut stdout, &messages, &input_buf, spinner_frame, &model, None, mode, None);
                    }
                    Some(StreamEvent::Done(usage)) => {
                        if let Some(handle) = spinner_handle.take() {
                            handle.abort();
                        }

                        let response = messages.last().map(|m| m.content.clone()).unwrap_or_default();
                        session.push_assistant(response.clone());
                        session.record_usage(usage);

                        state = AppState::Idle;
                        spinner_frame = None;
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, Some(&session));

                        if mode != AgentMode::Plan {
                            let tool_calls = parse_tool_calls(&response);
                            for call in tool_calls {
                                let approved = match mode {
                                    AgentMode::AcceptAll => true,
                                    _ => consent_in_screen(&mut stdout, &call),
                                };

                                render_full(&mut stdout);
                                renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, Some(&session));

                                if approved {
                                    let result = execute(&call, &root);
                                    let feedback = match result {
                                        ExecuteResult::Ok(msg) => msg,
                                        ExecuteResult::Err(msg) => format!("error: {msg}"),
                                    };
                                    messages.push(Message {
                                        role: Role::Assistant,
                                        content: feedback.clone(),
                                    });
                                    session.push_assistant(feedback);
                                    renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, Some(&session));
                                }
                            }
                        }
                    }
                    Some(StreamEvent::Error(e)) => {
                        if let Some(handle) = spinner_handle.take() {
                            handle.abort();
                        }
                        if let Some(last) = messages.last_mut() {
                            last.content = format!("error: {e}");
                        }
                        state = AppState::Idle;
                        spinner_frame = None;
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, None);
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

fn is_shift_tab(key: &KeyEvent) -> bool {
    key.code == KeyCode::BackTab
        || (key.code == KeyCode::Tab && key.modifiers.contains(KeyModifiers::SHIFT))
}

async fn resolve_model(client: &Client) -> String {
    let backend = OllamaBackend::new(client.clone(), String::new());
    match backend.list_models().await {
        Ok(models) if !models.is_empty() => models.into_iter().next().unwrap(),
        _ => "llama3".to_owned(),
    }
}
