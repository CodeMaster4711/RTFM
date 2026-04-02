pub mod crawler;
pub mod extractor;

use extractor::{Lang, extract_signatures};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub path: PathBuf,
    pub language: Lang,
    pub signatures: Vec<String>,
}

pub struct Index {
    pub root: PathBuf,
    pub files: Vec<FileEntry>,
}

impl Index {
    pub fn build(root: &Path) -> Self {
        let paths = crawler::crawl(root);
        let files = paths
            .into_iter()
            .filter_map(|path| {
                let lang = Lang::from_path(&path)?;
                let source = std::fs::read_to_string(&path).ok()?;
                let signatures = extract_signatures(&source, &lang);
                Some(FileEntry { path, language: lang, signatures })
            })
            .collect();

        Self { root: root.to_owned(), files }
    }

    pub fn file_tree(&self) -> Vec<String> {
        self.files
            .iter()
            .map(|f| {
                f.path
                    .strip_prefix(&self.root)
                    .unwrap_or(&f.path)
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    pub fn system_prompt(&self) -> String {
        let mut prompt = format!(
            "You are RTFM, a coding assistant. Working directory: {}\n\n",
            self.root.display()
        );
        prompt.push_str("files:\n");
        prompt.push_str(&self.compact_tree());
        prompt.push('\n');
        prompt.push_str(
            "tools: create_file(path,content) write_file(path,content) \
            edit_file(path,search,replace) apply_diff(path,diff) read_file(path) run_shell(command)\n\
            Wrap each call: <tool>{\"tool\":\"name\",\"args\":{...}}</tool>\n\
            Output: JSON-Only. No Prose.",
        );
        prompt
    }

    fn compact_tree(&self) -> String {
        let mut by_dir: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for entry in &self.files {
            let rel = entry.path.strip_prefix(&self.root).unwrap_or(&entry.path);
            let dir = rel
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let stem = rel
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| rel.to_string_lossy().into_owned());
            by_dir.entry(dir).or_default().push(stem);
        }
        let mut out = String::new();
        for (dir, stems) in &by_dir {
            if dir.is_empty() {
                out.push_str(&format!("  {}\n", stems.join(", ")));
            } else {
                out.push_str(&format!("  {dir}/: {}\n", stems.join(", ")));
            }
        }
        out
    }
}

pub fn prompt_index_consent(root: &Path) -> bool {
    let path_display = root.display();
    print!("index {path_display}? [y/N] ");
    io::stdout().flush().unwrap_or(());

    let mut input = String::new();
    match io::stdin().read_line(&mut input) {
        Ok(_) => matches!(input.trim().to_lowercase().as_str(), "y" | "yes"),
        Err(_) => false,
    }
}
