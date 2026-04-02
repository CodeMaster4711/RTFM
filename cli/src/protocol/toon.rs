use serde_json::{Value, json};
use toon_format::{decode_default, encode_default, ToonError};

pub struct ContextBlock {
    pub path: String,
    pub signatures: Vec<String>,
}

pub struct FileBlock {
    pub path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub content: String,
}

pub fn encode_context(blocks: &[ContextBlock]) -> Result<String, ToonError> {
    let entries: Vec<Value> = blocks
        .iter()
        .map(|b| {
            json!({
                "path": b.path,
                "signatures": b.signatures,
            })
        })
        .collect();

    encode_default(&json!({ "context": entries }))
}

pub fn encode_file_block(block: &FileBlock) -> Result<String, ToonError> {
    encode_default(&json!({
        "path": block.path,
        "start": block.start_line,
        "end": block.end_line,
        "content": block.content,
    }))
}

pub fn encode_tree(paths: &[String]) -> Result<String, ToonError> {
    encode_default(&json!({ "tree": paths }))
}

pub fn decode(input: &str) -> Result<Value, ToonError> {
    decode_default(input)
}
