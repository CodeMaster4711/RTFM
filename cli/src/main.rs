mod backend;
mod core;
mod indexer;
mod protocol;
mod repl;

use indexer::{Index, prompt_index_consent};
use std::env;

#[tokio::main]
async fn main() {
    let root = env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));

    let index = if prompt_index_consent(&root) {
        Some(Index::build(&root))
    } else {
        None
    };

    repl::run(index).await;
}
