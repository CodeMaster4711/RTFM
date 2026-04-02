mod backend;
mod core;
mod protocol;
mod repl;

#[tokio::main]
async fn main() {
    repl::run().await;
}
