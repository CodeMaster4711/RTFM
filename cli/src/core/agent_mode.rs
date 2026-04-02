use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentMode {
    Normal,
    Plan,
    AcceptAll,
}

impl AgentMode {
    pub fn next(self) -> Self {
        match self {
            Self::Normal => Self::Plan,
            Self::Plan => Self::AcceptAll,
            Self::AcceptAll => Self::Normal,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Plan => "~ plan",
            Self::AcceptAll => ">> accept-all",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PlanState {
    Drafting,
    AwaitingApproval(String),
    Executing,
}

impl PlanState {
    pub fn mode_label(&self) -> &'static str {
        match self {
            Self::Drafting => "~ plan [drafting]",
            Self::AwaitingApproval(_) => "~ plan [review]",
            Self::Executing => "~ plan [executing]",
        }
    }
}

pub fn plan_system_suffix() -> &'static str {
    "Before acting, produce a concrete implementation plan. Do NOT emit any <tool> tags yet.\n\
    For each step write the real file path, the exact change, and why. Example:\n\
    1. src/main.rs: replace `foo()` with `bar(x)` — foo has no error handling\n\
    2. src/lib.rs: add `pub fn bar(x: u32) -> Result<..>` — extracted from main\n\
    Be specific. No vague steps. Wait for approval before executing."
}

#[derive(Debug, Deserialize)]
#[serde(tag = "tool", content = "args", rename_all = "snake_case")]
pub enum ToolCall {
    CreateFile { path: String, content: String },
    WriteFile { path: String, content: String },
    EditFile { path: String, search: String, replace: String },
    ApplyDiff { path: String, diff: String },
    ReadFile { path: String },
    RunShell { command: String },
}

impl ToolCall {
    pub fn description(&self) -> String {
        match self {
            Self::CreateFile { path, .. } => format!("create file: {path}"),
            Self::WriteFile { path, .. } => format!("write file: {path}"),
            Self::EditFile { path, search, .. } => {
                format!("edit file: {path} (replace: {search:.40})")
            }
            Self::ApplyDiff { path, .. } => format!("apply diff: {path}"),
            Self::ReadFile { path } => format!("read file: {path}"),
            Self::RunShell { command } => format!("run: {command}"),
        }
    }
}

pub fn parse_tool_calls(text: &str) -> Vec<ToolCall> {
    let mut calls = Vec::new();
    let mut search = text;
    while let Some(start) = search.find("<tool>") {
        let rest = &search[start + 6..];
        if let Some(end) = rest.find("</tool>") {
            let json = rest[..end].trim();
            if let Ok(call) = serde_json::from_str::<ToolCall>(json) {
                calls.push(call);
            }
            search = &rest[end + 7..];
        } else {
            break;
        }
    }
    calls
}
