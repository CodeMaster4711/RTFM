use std::path::Path;
use tree_sitter::{Language, Parser, Query, QueryCursor, StreamingIterator};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lang {
    Rust,
    JavaScript,
    Python,
}

impl Lang {
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()? {
            "rs" => Some(Self::Rust),
            "js" | "ts" | "jsx" | "tsx" => Some(Self::JavaScript),
            "py" => Some(Self::Python),
            _ => None,
        }
    }

    fn ts_language(&self) -> Language {
        match self {
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
            Self::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Self::Python => tree_sitter_python::LANGUAGE.into(),
        }
    }

    fn tags_query(&self) -> &'static str {
        match self {
            Self::Rust => tree_sitter_rust::TAGS_QUERY,
            Self::JavaScript => tree_sitter_javascript::TAGS_QUERY,
            Self::Python => tree_sitter_python::TAGS_QUERY,
        }
    }
}

pub fn extract_signatures(source: &str, lang: &Lang) -> Vec<String> {
    let language = lang.ts_language();
    let mut parser = Parser::new();
    if parser.set_language(&language).is_err() {
        return vec![];
    }

    let tree = match parser.parse(source, None) {
        Some(t) => t,
        None => return vec![],
    };

    let query = match Query::new(&language, lang.tags_query()) {
        Ok(q) => q,
        Err(_) => return vec![],
    };

    let name_idx = match query.capture_index_for_name("name") {
        Some(i) => i,
        None => return vec![],
    };

    let mut cursor = QueryCursor::new();
    let source_bytes = source.as_bytes();
    let mut matches = cursor.matches(&query, tree.root_node(), source_bytes);

    let mut signatures = Vec::new();
    while let Some(m) = matches.next() {
        for cap in m.captures {
            if cap.index == name_idx {
                let text = cap.node.utf8_text(source_bytes).unwrap_or("");
                if !text.is_empty() {
                    signatures.push(text.to_owned());
                }
            }
        }
    }
    signatures
}
