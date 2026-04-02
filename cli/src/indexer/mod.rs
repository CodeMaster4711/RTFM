pub mod crawler;
pub mod extractor;

use extractor::{Lang, extract_signatures};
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
