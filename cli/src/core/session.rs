use crate::core::types::{Role, Turn};

const MAX_TURNS: usize = 40;

pub struct Session {
    turns: Vec<Turn>,
    system_prompt: Option<String>,
}

impl Session {
    pub fn new(system_prompt: Option<String>) -> Self {
        Self { turns: Vec::new(), system_prompt }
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
