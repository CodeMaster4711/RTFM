use crossterm::style::{Attribute, Color, ContentStyle};
use syntect::easy::HighlightLines;
use syntect::highlighting::ThemeSet;
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

#[derive(Clone)]
pub struct Segment {
    pub text: String,
    pub style: ContentStyle,
}

#[derive(Clone)]
pub struct StyledLine {
    pub segments: Vec<Segment>,
    pub indent: usize,
}

impl StyledLine {
    fn plain(text: impl Into<String>, indent: usize) -> Self {
        Self {
            segments: vec![Segment { text: text.into(), style: ContentStyle::default() }],
            indent,
        }
    }

    fn empty() -> Self {
        Self { segments: vec![], indent: 0 }
    }

    pub fn char_width(&self) -> usize {
        self.indent + self.segments.iter().map(|s| s.text.chars().count()).sum::<usize>()
    }
}

fn ansi_color(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb { r, g, b }
}

fn highlight_code(code: &str, lang: &str, ss: &SyntaxSet, ts: &ThemeSet) -> Vec<StyledLine> {
    let syntax = ss
        .find_syntax_by_token(lang)
        .unwrap_or_else(|| ss.find_syntax_plain_text());
    let theme = &ts.themes["base16-ocean.dark"];
    let mut h = HighlightLines::new(syntax, theme);
    let mut lines = Vec::new();

    for line in LinesWithEndings::from(code) {
        let ranges = h.highlight_line(line, ss).unwrap_or_default();
        let segments = ranges
            .into_iter()
            .map(|(style, text)| {
                let fg = style.foreground;
                let mut cs = ContentStyle::new();
                cs.foreground_color = Some(ansi_color(fg.r, fg.g, fg.b));
                if style.font_style.contains(syntect::highlighting::FontStyle::BOLD) {
                    cs.attributes.set(Attribute::Bold);
                }
                if style.font_style.contains(syntect::highlighting::FontStyle::ITALIC) {
                    cs.attributes.set(Attribute::Italic);
                }
                Segment { text: text.trim_end_matches('\n').to_owned(), style: cs }
            })
            .filter(|s| !s.text.is_empty())
            .collect();
        lines.push(StyledLine { segments, indent: 0 });
    }
    lines
}

pub fn parse(text: &str) -> Vec<StyledLine> {
    let ss = SyntaxSet::load_defaults_newlines();
    let ts = ThemeSet::load_defaults();

    let mut result: Vec<StyledLine> = Vec::new();
    let mut in_code_block = false;
    let mut code_lang = String::new();
    let mut code_buf = String::new();

    for raw_line in text.lines() {
        if raw_line.starts_with("```") {
            if in_code_block {
                let highlighted = highlight_code(&code_buf, &code_lang, &ss, &ts);
                result.extend(highlighted);
                result.push(StyledLine::empty());
                code_buf.clear();
                code_lang.clear();
                in_code_block = false;
            } else {
                code_lang = raw_line.trim_start_matches('`').trim().to_owned();
                in_code_block = true;
            }
            continue;
        }

        if in_code_block {
            code_buf.push_str(raw_line);
            code_buf.push('\n');
            continue;
        }

        if raw_line.is_empty() {
            result.push(StyledLine::empty());
            continue;
        }

        if let Some(heading) = raw_line.strip_prefix("### ") {
            let mut cs = ContentStyle::new();
            cs.attributes.set(Attribute::Bold);
            cs.foreground_color = Some(Color::White);
            result.push(StyledLine {
                segments: vec![Segment { text: heading.to_owned(), style: cs }],
                indent: 0,
            });
            result.push(StyledLine::empty());
            continue;
        }

        if let Some(heading) = raw_line.strip_prefix("## ") {
            let mut cs = ContentStyle::new();
            cs.attributes.set(Attribute::Bold);
            cs.attributes.set(Attribute::Underlined);
            cs.foreground_color = Some(Color::White);
            result.push(StyledLine {
                segments: vec![Segment { text: heading.to_owned(), style: cs }],
                indent: 0,
            });
            result.push(StyledLine::empty());
            continue;
        }

        if let Some(heading) = raw_line.strip_prefix("# ") {
            let mut cs = ContentStyle::new();
            cs.attributes.set(Attribute::Bold);
            cs.attributes.set(Attribute::Underlined);
            cs.foreground_color = Some(Color::White);
            result.push(StyledLine {
                segments: vec![Segment { text: heading.to_owned(), style: cs }],
                indent: 0,
            });
            result.push(StyledLine::empty());
            continue;
        }

        let (indent, stripped) = if let Some(s) = raw_line.strip_prefix("  - ").or(raw_line.strip_prefix("  * ")) {
            (4, format!("• {s}"))
        } else if let Some(s) = raw_line.strip_prefix("- ").or(raw_line.strip_prefix("* ")) {
            (2, format!("• {s}"))
        } else {
            (0, raw_line.to_owned())
        };

        result.push(parse_inline(&stripped, indent));
    }

    if in_code_block && !code_buf.is_empty() {
        result.extend(highlight_code(&code_buf, &code_lang, &ss, &ts));
    }

    result
}

fn parse_inline(text: &str, indent: usize) -> StyledLine {
    let mut segments: Vec<Segment> = Vec::new();
    let mut chars = text.chars().peekable();
    let mut buf = String::new();

    while let Some(ch) = chars.next() {
        if ch == '`' {
            if !buf.is_empty() {
                segments.push(Segment { text: buf.clone(), style: ContentStyle::default() });
                buf.clear();
            }
            let mut code = String::new();
            for c in chars.by_ref() {
                if c == '`' {
                    break;
                }
                code.push(c);
            }
            let mut cs = ContentStyle::new();
            cs.foreground_color = Some(Color::Yellow);
            segments.push(Segment { text: code, style: cs });
            continue;
        }

        if ch == '*' || ch == '_' {
            let next_is_same = chars.peek() == Some(&ch);
            if next_is_same {
                chars.next();
                if !buf.is_empty() {
                    segments.push(Segment { text: buf.clone(), style: ContentStyle::default() });
                    buf.clear();
                }
                let marker = ch;
                let mut bold_text = String::new();
                let mut prev = ' ';
                for c in chars.by_ref() {
                    if (c == marker) && prev == marker {
                        bold_text.pop();
                        break;
                    }
                    bold_text.push(c);
                    prev = c;
                }
                let mut cs = ContentStyle::new();
                cs.attributes.set(Attribute::Bold);
                segments.push(Segment { text: bold_text, style: cs });
                continue;
            }
        }

        buf.push(ch);
    }

    if !buf.is_empty() {
        segments.push(Segment { text: buf, style: ContentStyle::default() });
    }

    StyledLine { segments, indent }
}

pub fn wrap_styled(lines: Vec<StyledLine>, width: usize) -> Vec<StyledLine> {
    if width == 0 {
        return lines;
    }
    let mut result = Vec::new();
    for line in lines {
        if line.segments.is_empty() {
            result.push(line);
            continue;
        }
        let indent = line.indent;
        let available = width.saturating_sub(indent);
        if line.char_width() <= width {
            result.push(line);
            continue;
        }
        let mut current_segments: Vec<Segment> = Vec::new();
        let mut current_width = 0usize;

        for seg in line.segments {
            let words: Vec<&str> = seg.text.split(' ').collect();
            for (wi, word) in words.iter().enumerate() {
                let word_len = word.chars().count();
                let space = if wi > 0 { 1 } else { 0 };
                if current_width + space + word_len > available && current_width > 0 {
                    result.push(StyledLine { segments: current_segments.clone(), indent });
                    current_segments.clear();
                    current_width = 0;
                }
                let prefix = if current_width > 0 { " ".to_owned() } else { String::new() };
                let text = format!("{prefix}{word}");
                current_width += prefix.chars().count() + word_len;
                if let Some(last) = current_segments.last_mut() {
                    if last.style.foreground_color == seg.style.foreground_color
                        && last.style.attributes == seg.style.attributes
                    {
                        last.text.push_str(&text);
                        continue;
                    }
                }
                current_segments.push(Segment { text, style: seg.style.clone() });
            }
        }
        if !current_segments.is_empty() {
            result.push(StyledLine { segments: current_segments, indent });
        }
    }
    result
}
