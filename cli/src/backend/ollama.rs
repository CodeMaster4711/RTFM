use crate::backend::Backend;
use crate::core::types::{Role, StreamEvent, TokenUsage, Turn};
use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

const BASE_URL: &str = "http://localhost:11434";

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<OllamaMessage>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    stop: Option<Vec<&'static str>>,
}

#[derive(Serialize)]
struct OllamaMessage {
    role: &'static str,
    content: String,
}

#[derive(Deserialize)]
struct ChatChunk {
    message: ChunkMessage,
    done: bool,
    #[serde(default)]
    prompt_eval_count: u64,
    #[serde(default)]
    eval_count: u64,
}

#[derive(Deserialize)]
struct ChunkMessage {
    content: String,
}

#[derive(Deserialize)]
struct ChatResponse {
    message: ChunkMessage,
}

#[derive(Deserialize)]
struct ModelsResponse {
    models: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    name: String,
}

fn role_str(role: Role) -> &'static str {
    match role {
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::System => "system",
    }
}

pub struct OllamaBackend {
    client: Client,
    model: String,
}

impl OllamaBackend {
    pub fn new(client: Client, model: String) -> Self {
        Self { client, model }
    }

    pub fn model(&self) -> &str {
        &self.model
    }
}

impl Backend for OllamaBackend {
    async fn stream_completion(&self, turns: Vec<Turn>, tx: mpsc::Sender<StreamEvent>) {
        let messages = turns
            .into_iter()
            .map(|t| OllamaMessage { role: role_str(t.role), content: t.content })
            .collect();

        let body = ChatRequest { model: &self.model, messages, stream: true, stop: None };

        let response = match self
            .client
            .post(format!("{BASE_URL}/api/chat"))
            .json(&body)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let _ = tx.send(StreamEvent::Error(e.to_string())).await;
                return;
            }
        };

        if !response.status().is_success() {
            let status = response.status();
            let _ = tx.send(StreamEvent::Error(format!("ollama returned {status}"))).await;
            return;
        }

        let mut stream = response.bytes_stream();

        while let Some(chunk) = stream.next().await {
            let bytes = match chunk {
                Ok(b) => b,
                Err(e) => {
                    let _ = tx.send(StreamEvent::Error(e.to_string())).await;
                    return;
                }
            };

            for line in bytes.split(|&b| b == b'\n') {
                if line.is_empty() {
                    continue;
                }
                match serde_json::from_slice::<ChatChunk>(line) {
                    Ok(parsed) => {
                        if !parsed.message.content.is_empty() {
                            let _ = tx.send(StreamEvent::Token(parsed.message.content)).await;
                        }
                        if parsed.done {
                            let usage = TokenUsage {
                                prompt_tokens: parsed.prompt_eval_count,
                                completion_tokens: parsed.eval_count,
                            };
                            let _ = tx.send(StreamEvent::Done(usage)).await;
                            return;
                        }
                    }
                    Err(_) => continue,
                }
            }
        }

        let _ = tx.send(StreamEvent::Done(TokenUsage::default())).await;
    }

    async fn complete(&self, turns: Vec<Turn>) -> Result<String, String> {
        let messages = turns
            .into_iter()
            .map(|t| OllamaMessage { role: role_str(t.role), content: t.content })
            .collect();

        let body = ChatRequest { model: &self.model, messages, stream: false, stop: None };

        let res = self
            .client
            .post(format!("{BASE_URL}/api/chat"))
            .json(&body)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if !res.status().is_success() {
            return Err(format!("ollama returned {}", res.status()));
        }

        let parsed: ChatResponse = res.json().await.map_err(|e| e.to_string())?;
        Ok(parsed.message.content)
    }

    async fn list_models(&self) -> Result<Vec<String>, String> {
        let res = self
            .client
            .get(format!("{BASE_URL}/api/tags"))
            .send()
            .await
            .map_err(|e| e.to_string())?;

        let body: ModelsResponse = res.json().await.map_err(|e| e.to_string())?;
        Ok(body.models.into_iter().map(|m| m.name).collect())
    }
}

pub async fn spinner_task(tx: mpsc::Sender<StreamEvent>) {
    let mut frame: usize = 0;
    loop {
        if tx.send(StreamEvent::SpinnerTick(frame)).await.is_err() {
            return;
        }
        frame = frame.wrapping_add(1);
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    }
}
