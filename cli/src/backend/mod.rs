pub mod ollama;

use crate::core::types::{StreamEvent, Turn};
use tokio::sync::mpsc;

pub trait Backend: Send + Sync {
    fn stream_completion(
        &self,
        turns: Vec<Turn>,
        tx: mpsc::Sender<StreamEvent>,
    ) -> impl std::future::Future<Output = ()> + Send;

    fn complete(
        &self,
        turns: Vec<Turn>,
    ) -> impl std::future::Future<Output = Result<String, String>> + Send;

    fn list_models(&self) -> impl std::future::Future<Output = Result<Vec<String>, String>> + Send;
}
