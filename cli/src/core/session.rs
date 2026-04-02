use crate::core::types::{Role, TokenUsage, Turn};

const MAX_TURNS: usize = 40;
const SUMMARY_THRESHOLD: usize = 20;
const RECENT_WINDOW: usize = 5;

pub struct Session {
    turns: Vec<Turn>,
    system_prompt: Option<String>,
    pub last_usage: TokenUsage,
    pub total_usage: TokenUsage,
}

impl Session {
    pub fn new(system_prompt: Option<String>) -> Self {
        Self {
            turns: Vec::new(),
            system_prompt,
            last_usage: TokenUsage::default(),
            total_usage: TokenUsage::default(),
        }
    }

    pub fn record_usage(&mut self, usage: TokenUsage) {
        self.last_usage = usage;
        self.total_usage.prompt_tokens += usage.prompt_tokens;
        self.total_usage.completion_tokens += usage.completion_tokens;
    }

    pub fn push_user(&mut self, content: String) {
        self.turns.push(Turn::user(content));
        self.trim();
    }

    pub fn push_assistant(&mut self, content: String) {
        self.turns.push(Turn::assistant(content));
    }

    pub fn clear(&mut self) {
        self.turns.clear();
    }

    pub fn turns_for_request(&self) -> Vec<Turn> {
        match &self.system_prompt {
            None => self.turns.clone(),
            Some(prompt) => {
                let mut full = Vec::with_capacity(self.turns.len() + 1);
                full.push(Turn::system(prompt.clone()));
                full.extend_from_slice(&self.turns);
                full
            }
        }
    }

    pub fn needs_summary(&self) -> bool {
        self.turns.len() > SUMMARY_THRESHOLD * 2
    }

    pub fn turns_for_summary(&self) -> Vec<Turn> {
        let keep_from = self.turns.len().saturating_sub(RECENT_WINDOW);
        self.turns[..keep_from].to_vec()
    }

    pub fn apply_summary(&mut self, text: String) {
        let keep_from = self.turns.len().saturating_sub(RECENT_WINDOW);
        let summary_turn = Turn::assistant(format!("[summary] {text}"));
        self.turns.splice(..keep_from, [summary_turn]);
    }

    pub fn prompt_token_estimate(&self) -> u64 {
        self.turns.iter().map(|t| (t.content.len() / 4) as u64).sum()
    }

    pub fn last_assistant_content(&self) -> Option<&str> {
        self.turns
            .iter()
            .rev()
            .find(|t| t.role == Role::Assistant)
            .map(|t| t.content.as_str())
    }

    fn trim(&mut self) {
        if self.turns.len() > MAX_TURNS * 2 {
            let drop = self.turns.len() - MAX_TURNS * 2;
            self.turns.drain(..drop);
        }
    }
}
