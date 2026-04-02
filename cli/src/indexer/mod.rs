pub mod crawler;
pub mod extractor;

use extractor::{Lang, extract_signatures};
use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const BM25_K1: f32 = 1.2;
const BM25_B: f32 = 0.75;
const SCORE_THRESHOLD: f32 = 0.5;
const MAX_CONTEXT_ENTRIES: usize = 10;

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
            IMPORTANT: Always call read_file before edit_file or apply_diff. \
            The search string in edit_file must be an exact verbatim substring of the file.",
        );
        prompt
    }

    pub fn context_block(&self, query: &str) -> String {
        let mut scored = self.score_entries(query);
        if scored.is_empty() {
            return String::new();
        }
        scored.truncate(MAX_CONTEXT_ENTRIES);
        let mut out = String::from("[context]\n");
        for (entry, score) in &scored {
            let rel = entry.path.strip_prefix(&self.root).unwrap_or(&entry.path);
            if *score >= SCORE_THRESHOLD && !entry.signatures.is_empty() {
                out.push_str(&format!("  {}: {}\n", rel.display(), entry.signatures.join(", ")));
            } else {
                out.push_str(&format!("  {}\n", rel.display()));
            }
        }
        out.push_str("[/context]\n");
        out
    }

    fn score_entries(&self, query: &str) -> Vec<(&FileEntry, f32)> {
        let query_terms = tokenize(query);
        if query_terms.is_empty() {
            return Vec::new();
        }

        let n = self.files.len() as f32;
        let avg_len: f32 = if self.files.is_empty() {
            1.0
        } else {
            self.files.iter().map(|f| entry_terms(f).len() as f32).sum::<f32>() / n
        };

        let mut scored: Vec<(&FileEntry, f32)> = self
            .files
            .iter()
            .filter_map(|entry| {
                let doc_terms = entry_terms(entry);
                let doc_len = doc_terms.len() as f32;
                let score: f32 = query_terms
                    .iter()
                    .map(|qt| {
                        let tf = doc_terms.iter().filter(|t| t.contains(qt.as_str())).count() as f32;
                        if tf == 0.0 {
                            return 0.0;
                        }
                        let df = self
                            .files
                            .iter()
                            .filter(|f| entry_terms(f).iter().any(|t| t.contains(qt.as_str())))
                            .count() as f32;
                        let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
                        let tf_norm =
                            tf * (BM25_K1 + 1.0) / (tf + BM25_K1 * (1.0 - BM25_B + BM25_B * doc_len / avg_len));
                        idf * tf_norm
                    })
                    .sum();
                if score > 0.0 { Some((entry, score)) } else { None }
            })
            .collect();

        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored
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

fn tokenize(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.len() > 1)
        .map(|s| s.to_lowercase())
        .collect()
}

fn entry_terms(entry: &FileEntry) -> Vec<String> {
    let mut terms = tokenize(&entry.path.to_string_lossy());
    for sig in &entry.signatures {
        terms.extend(tokenize(sig));
    }
    terms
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
