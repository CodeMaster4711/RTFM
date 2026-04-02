mod header;
mod input;
mod markdown;
mod renderer;

use crate::backend::ollama::{spinner_task, OllamaBackend};
use crate::backend::Backend;
use crate::core::agent_mode::{AgentMode, PlanState, ToolCall, parse_tool_calls, plan_system_suffix};
use crate::core::executor::{ExecuteResult, execute};
use crate::core::session::Session;
use crate::core::types::{StreamEvent, Turn};
use crate::indexer::Index;
use crate::repl::renderer::{DiffLine, diff_for_create, diff_for_edit, render_consent, render_full, render_plan_draft};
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

fn diff_lines_for_call(call: &ToolCall) -> Vec<DiffLine> {
    match call {
        ToolCall::CreateFile { content, .. } => diff_for_create(content),
        ToolCall::WriteFile { content, .. } => diff_for_create(content),
        ToolCall::EditFile { search, replace, .. } => diff_for_edit(search, replace),
        ToolCall::ApplyDiff { diff, .. } => diff
            .lines()
            .map(|l| {
                if l.starts_with('+') {
                    DiffLine::Add(l.to_owned())
                } else if l.starts_with('-') {
                    DiffLine::Remove(l.to_owned())
                } else {
                    DiffLine::Context(l.to_owned())
                }
            })
            .collect(),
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

fn dispatch(
    turns: Vec<Turn>,
    backend: Arc<OllamaBackend>,
    stream_tx: mpsc::Sender<StreamEvent>,
    spinner_tx: mpsc::Sender<StreamEvent>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        tokio::spawn(spinner_task(spinner_tx));
        backend.stream_completion(turns, stream_tx).await;
    })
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
    let system_prompt = index.as_ref().map(|idx| idx.system_prompt());
    let mut session = Session::new(system_prompt);
    let mut input_buf = String::new();
    let mut state = AppState::Idle;
    let mut spinner_frame: Option<usize> = None;
    let mut menu_selected: Option<usize> = None;
    let mut mode = AgentMode::Normal;
    let mut plan_state: Option<PlanState> = None;

    let root = env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));

    let (stream_tx, mut stream_rx) = mpsc::channel::<StreamEvent>(256);
    let mut term_events = EventStream::new();
    let mut stream_handle: Option<JoinHandle<()>> = None;

    render_full(&mut stdout);
    renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, None, plan_state.as_ref());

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

                // Plan review keyhandling — intercept y/e/n when awaiting approval
                if let Some(PlanState::AwaitingApproval(plan_text)) = &plan_state {
                    match key.code {
                        KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                            plan_state = None;
                            renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, Some(&session), None);
                            continue;
                        }
                        KeyCode::Char('e') | KeyCode::Char('E') => {
                            input_buf = plan_text.clone();
                            plan_state = None;
                            renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, Some(&session), None);
                            continue;
                        }
                        KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Char('a') | KeyCode::Char('A') => {
                            let auto = matches!(key.code, KeyCode::Char('a') | KeyCode::Char('A'));
                            if auto {
                                mode = AgentMode::AcceptAll;
                            }
                            plan_state = Some(PlanState::Executing);

                            session.push_user("Plan approved. Execute all steps.".to_owned());
                            messages.push(Message {
                                role: Role::User,
                                content: "Plan approved. Execute all steps.".to_owned(),
                            });
                            messages.push(Message { role: Role::Assistant, content: String::new() });
                            state = AppState::Streaming;
                            spinner_frame = Some(0);

                            renderer::render_layout(&mut stdout, &messages, &input_buf, spinner_frame, &model, None, mode, None, plan_state.as_ref());

                            let tx = stream_tx.clone();
                            let spinner_tx = stream_tx.clone();
                            let turns = session.turns_for_request();
                            let b = Arc::clone(&backend);
                            stream_handle = Some(dispatch(turns, b, tx, spinner_tx));
                            continue;
                        }
                        _ => continue,
                    }
                }

                if is_shift_tab(&key) {
                    mode = mode.next();
                    plan_state = None;
                    renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected, mode, None, None);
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
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected, mode, None, plan_state.as_ref());
                    }

                    (KeyCode::Down, _) if menu_open && !filtered.is_empty() => {
                        menu_selected = Some(match menu_selected {
                            None => 0,
                            Some(n) => (n + 1) % filtered.len(),
                        });
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected, mode, None, plan_state.as_ref());
                    }

                    (KeyCode::Tab, _) if menu_open && !filtered.is_empty() => {
                        let idx = menu_selected.unwrap_or(0);
                        input_buf = filtered[idx % filtered.len()].0.to_owned();
                        menu_selected = None;
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, None, plan_state.as_ref());
                    }

                    (KeyCode::Esc, _) if menu_open => {
                        menu_selected = None;
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, None, plan_state.as_ref());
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
                                plan_state = None;
                                renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, None, None);
                                continue;
                            }
                            "/model" => {
                                messages.push(Message {
                                    role: Role::Assistant,
                                    content: format!("model: {model}"),
                                });
                                input_buf.clear();
                                renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, None, None);
                                continue;
                            }
                            _ => {}
                        }

                        let user_content = match index.as_ref() {
                            Some(idx) => {
                                let ctx = idx.context_block(&trimmed);
                                if ctx.is_empty() { trimmed.clone() } else { format!("{ctx}\n{trimmed}") }
                            }
                            None => trimmed.clone(),
                        };

                        let turns = if mode == AgentMode::Plan {
                            plan_state = Some(PlanState::Drafting);
                            session.push_user(user_content);
                            let mut t = session.turns_for_request();
                            if let Some(last) = t.last_mut() {
                                last.content.push_str(&format!("\n\n{}", plan_system_suffix()));
                            }
                            t
                        } else {
                            session.push_user(user_content);
                            session.turns_for_request()
                        };

                        messages.push(Message { role: Role::User, content: trimmed });
                        messages.push(Message { role: Role::Assistant, content: String::new() });
                        input_buf.clear();
                        state = AppState::Streaming;
                        spinner_frame = Some(0);

                        renderer::render_layout(&mut stdout, &messages, &input_buf, spinner_frame, &model, None, mode, None, plan_state.as_ref());

                        let tx = stream_tx.clone();
                        let spinner_tx = stream_tx.clone();
                        let b = Arc::clone(&backend);
                        stream_handle = Some(dispatch(turns, b, tx, spinner_tx));
                    }

                    (KeyCode::Backspace, _) => {
                        input_buf.pop();
                        if !input_buf.starts_with('/') {
                            menu_selected = None;
                        }
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected, mode, None, plan_state.as_ref());
                    }

                    (KeyCode::Char(c), _) => {
                        input_buf.push(c);
                        if !input_buf.starts_with('/') {
                            menu_selected = None;
                        }
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, menu_selected, mode, None, plan_state.as_ref());
                    }

                    _ => {}
                }
            }

            maybe_stream = stream_rx.recv(), if matches!(state, AppState::Streaming) => {
                match maybe_stream {
                    Some(StreamEvent::SpinnerTick(frame)) => {
                        spinner_frame = Some(frame);
                        renderer::render_layout(&mut stdout, &messages, &input_buf, spinner_frame, &model, None, mode, None, plan_state.as_ref());
                    }
                    Some(StreamEvent::Token(token)) => {
                        if let Some(last) = messages.last_mut() {
                            last.content.push_str(&token);
                        }
                        if matches!(plan_state, Some(PlanState::Drafting)) {
                            let partial = messages.last().map(|m| m.content.as_str()).unwrap_or("");
                            render_plan_draft(&mut stdout, partial);
                        } else {
                            renderer::render_layout(&mut stdout, &messages, &input_buf, spinner_frame, &model, None, mode, None, plan_state.as_ref());
                        }
                    }
                    Some(StreamEvent::Done(usage)) => {
                        if let Some(handle) = stream_handle.take() {
                            handle.abort();
                        }

                        let response = messages.last().map(|m| m.content.clone()).unwrap_or_default();
                        session.record_usage(usage);
                        state = AppState::Idle;
                        spinner_frame = None;

                        match &plan_state {
                            Some(PlanState::Drafting) => {
                                // do not push to session — wait for approval
                                plan_state = Some(PlanState::AwaitingApproval(response));
                                renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, Some(&session), plan_state.as_ref());
                            }
                            Some(PlanState::Executing) => {
                                session.push_assistant(response.clone());
                                plan_state = None;
                                renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, Some(&session), None);
                                let had_tools = execute_tool_calls(&response, &mut messages, &mut session, &mut stdout, &model, mode, &root);
                                maybe_dispatch_summary(&session, &backend, &stream_tx);
                                if had_tools {
                                    messages.push(Message { role: Role::Assistant, content: String::new() });
                                    state = AppState::Streaming;
                                    spinner_frame = Some(0);
                                    renderer::render_layout(&mut stdout, &messages, &input_buf, spinner_frame, &model, None, mode, None, None);
                                    let tx = stream_tx.clone();
                                    let spinner_tx = stream_tx.clone();
                                    let turns = session.turns_for_request();
                                    let b = Arc::clone(&backend);
                                    stream_handle = Some(dispatch(turns, b, tx, spinner_tx));
                                }
                            }
                            _ => {
                                session.push_assistant(response.clone());
                                renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, Some(&session), None);
                                let had_tools = if mode != AgentMode::Plan {
                                    execute_tool_calls(&response, &mut messages, &mut session, &mut stdout, &model, mode, &root)
                                } else {
                                    false
                                };
                                maybe_dispatch_summary(&session, &backend, &stream_tx);
                                if had_tools {
                                    messages.push(Message { role: Role::Assistant, content: String::new() });
                                    state = AppState::Streaming;
                                    spinner_frame = Some(0);
                                    renderer::render_layout(&mut stdout, &messages, &input_buf, spinner_frame, &model, None, mode, None, None);
                                    let tx = stream_tx.clone();
                                    let spinner_tx = stream_tx.clone();
                                    let turns = session.turns_for_request();
                                    let b = Arc::clone(&backend);
                                    stream_handle = Some(dispatch(turns, b, tx, spinner_tx));
                                }
                            }
                        }
                    }
                    Some(StreamEvent::SummaryDone(text)) => {
                        session.apply_summary(text);
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, Some(&session), plan_state.as_ref());
                    }
                    Some(StreamEvent::Error(e)) => {
                        if let Some(handle) = stream_handle.take() {
                            handle.abort();
                        }
                        if let Some(last) = messages.last_mut() {
                            last.content = format!("error: {e}");
                        }
                        plan_state = None;
                        state = AppState::Idle;
                        spinner_frame = None;
                        renderer::render_layout(&mut stdout, &messages, &input_buf, None, &model, None, mode, None, None);
                    }
                    None => {}
                }
            }
        }
    }

    if let Some(handle) = stream_handle.take() {
        handle.abort();
    }

    execute!(stdout, cursor::Show, terminal::LeaveAlternateScreen).unwrap();
    terminal::disable_raw_mode().unwrap();
}

fn execute_tool_calls(
    response: &str,
    messages: &mut Vec<Message>,
    session: &mut Session,
    stdout: &mut io::Stdout,
    model: &str,
    mode: AgentMode,
    root: &std::path::Path,
) -> bool {
    let tool_calls = parse_tool_calls(response);
    let mut any_executed = false;

    for call in tool_calls {
        let approved = match mode {
            AgentMode::AcceptAll => true,
            _ => consent_in_screen(stdout, &call),
        };

        render_full(stdout);
        renderer::render_layout(stdout, messages, "", None, model, None, mode, Some(session), None);

        if approved {
            let feedback = match execute(&call, root) {
                ExecuteResult::Ok(msg) => msg,
                ExecuteResult::Err(msg) => format!("error: {msg}"),
            };
            messages.push(Message { role: Role::Assistant, content: feedback.clone() });
            session.push_user(feedback);
            renderer::render_layout(stdout, messages, "", None, model, None, mode, Some(session), None);
            any_executed = true;
        }
    }

    any_executed
}

fn maybe_dispatch_summary(
    session: &Session,
    backend: &Arc<OllamaBackend>,
    tx: &mpsc::Sender<StreamEvent>,
) {
    if !session.needs_summary() {
        return;
    }
    let turns = session.turns_for_summary();
    if turns.is_empty() {
        return;
    }
    let mut summary_turns = turns;
    summary_turns.push(crate::core::types::Turn::user(
        "Summarize this conversation in under 100 words.".to_owned(),
    ));
    let b = Arc::clone(backend);
    let tx = tx.clone();
    tokio::spawn(async move {
        match b.complete(summary_turns).await {
            Ok(text) => { let _ = tx.send(StreamEvent::SummaryDone(text)).await; }
            Err(_) => {}
        }
    });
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
