use futures_util::StreamExt;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

const BASE_URL: &str = "http://localhost:11434";

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: &'a [OllamaMessage],
    stream: bool,
}

#[derive(Serialize, Clone)]
pub struct OllamaMessage {
    pub role: &'static str,
    pub content: String,
}

#[derive(Deserialize)]
struct ChatChunk {
    message: ChunkMessage,
    done: bool,
}

#[derive(Deserialize)]
struct ChunkMessage {
    content: String,
}

#[derive(Debug)]
pub enum StreamEvent {
    Token(String),
    SpinnerTick(usize),
    Done,
    Error(String),
}

pub async fn stream_chat(
    client: Client,
    model: String,
    history: Vec<OllamaMessage>,
    tx: mpsc::Sender<StreamEvent>,
) {
    let body = ChatRequest {
        model: &model,
        messages: &history,
        stream: true,
    };

    let response = match client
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
        let _ = tx
            .send(StreamEvent::Error(format!("ollama returned {status}")))
            .await;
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
                        let _ = tx.send(StreamEvent::Done).await;
                        return;
                    }
                }
                Err(_) => continue,
            }
        }
    }

    let _ = tx.send(StreamEvent::Done).await;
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

pub async fn list_models(client: &Client) -> Result<Vec<String>, String> {
    #[derive(Deserialize)]
    struct ModelsResponse {
        models: Vec<ModelEntry>,
    }
    #[derive(Deserialize)]
    struct ModelEntry {
        name: String,
    }

    let res = client
        .get(format!("{BASE_URL}/api/tags"))
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let body: ModelsResponse = res.json().await.map_err(|e| e.to_string())?;
    Ok(body.models.into_iter().map(|m| m.name).collect())
}
