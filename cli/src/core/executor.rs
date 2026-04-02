use crate::core::agent_mode::ToolCall;
use std::fs;
use std::path::Path;

pub enum ExecuteResult {
    Ok(String),
    Err(String),
}

pub fn execute(call: &ToolCall, root: &Path) -> ExecuteResult {
    match call {
        ToolCall::CreateFile { path, content } => {
            let target = root.join(path);
            if let Some(parent) = target.parent() {
                if let Err(e) = fs::create_dir_all(parent) {
                    return ExecuteResult::Err(format!("mkdir failed: {e}"));
                }
            }
            match fs::write(&target, content) {
                Ok(_) => ExecuteResult::Ok(format!("created {path}")),
                Err(e) => ExecuteResult::Err(format!("write failed: {e}")),
            }
        }
        ToolCall::WriteFile { path, content } => {
            let target = root.join(path);
            match fs::write(&target, content) {
                Ok(_) => ExecuteResult::Ok(format!("wrote {path}")),
                Err(e) => ExecuteResult::Err(format!("write failed: {e}")),
            }
        }
        ToolCall::EditFile { path, search, replace } => {
            let target = root.join(path);
            let original = match fs::read_to_string(&target) {
                Ok(s) => s,
                Err(e) => return ExecuteResult::Err(format!("read failed: {e}")),
            };
            if !original.contains(search.as_str()) {
                return ExecuteResult::Err(format!("search string not found in {path}"));
            }
            let updated = original.replacen(search.as_str(), replace.as_str(), 1);
            match fs::write(&target, updated) {
                Ok(_) => ExecuteResult::Ok(format!("edited {path}")),
                Err(e) => ExecuteResult::Err(format!("write failed: {e}")),
            }
        }
        ToolCall::ApplyDiff { path, diff } => {
            let target = root.join(path);
            let original = match fs::read_to_string(&target) {
                Ok(s) => s,
                Err(e) => return ExecuteResult::Err(format!("read failed: {e}")),
            };
            let patch = match diffy::Patch::from_str(diff) {
                Ok(p) => p,
                Err(e) => return ExecuteResult::Err(format!("invalid diff: {e}")),
            };
            match diffy::apply(&original, &patch) {
                Ok(patched) => match fs::write(&target, patched) {
                    Ok(_) => ExecuteResult::Ok(format!("patched {path}")),
                    Err(e) => ExecuteResult::Err(format!("write failed: {e}")),
                },
                Err(e) => ExecuteResult::Err(format!("apply failed: {e}")),
            }
        }
        ToolCall::ReadFile { path } => {
            let target = root.join(path);
            match fs::read_to_string(&target) {
                Ok(content) => ExecuteResult::Ok(content),
                Err(e) => ExecuteResult::Err(format!("read failed: {e}")),
            }
        }
        ToolCall::RunShell { command } => {
            let output = std::process::Command::new("sh")
                .arg("-c")
                .arg(command)
                .current_dir(root)
                .output();
            match output {
                Ok(o) => {
                    let stdout = String::from_utf8_lossy(&o.stdout).into_owned();
                    let stderr = String::from_utf8_lossy(&o.stderr).into_owned();
                    if o.status.success() {
                        ExecuteResult::Ok(stdout)
                    } else {
                        ExecuteResult::Err(format!("{stdout}{stderr}"))
                    }
                }
                Err(e) => ExecuteResult::Err(format!("exec failed: {e}")),
            }
        }
    }
}
