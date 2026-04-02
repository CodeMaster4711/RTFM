use crate::core::agent_mode::{AgentMode, PlanState};
use crate::core::session::Session;
use crate::repl::header::{LOGO_HEIGHT, LOGO_LINES, TAGLINE, VERSION};
use crate::repl::markdown::{self, Segment, StyledLine};
use crate::repl::{Message, Role};
use crossterm::{
    cursor,
    execute,
    style::{self, Color, ContentStyle, Print, PrintStyledContent, StyledContent, Stylize},
    terminal::{self, ClearType},
};
use std::io::{self, Write};

const DIVIDER_CHAR: char = '─';
const SPINNER_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub const COMMANDS: &[(&str, &str)] = &[
    ("/clear", "clear chat history"),
    ("/model", "show current model"),
    ("/exit", "exit rtfm"),
    ("/quit", "exit rtfm"),
];

#[allow(dead_code)]
pub struct Layout {
    pub cols: u16,
    pub rows: u16,
    pub header_rows: u16,
    pub footer_rows: u16,
    pub chat_start: u16,
    pub chat_end: u16,
}

impl Layout {
    pub fn compute(menu_open: bool) -> Self {
        let (cols, rows) = terminal::size().unwrap_or((80, 24));
        let header_rows = LOGO_HEIGHT + 3;
        let menu_height = if menu_open { COMMANDS.len() as u16 + 1 } else { 0 };
        let footer_rows = 3 + menu_height;
        let chat_start = header_rows;
        let chat_end = rows.saturating_sub(footer_rows);
        Self { cols, rows, header_rows, footer_rows, chat_start, chat_end }
    }

    pub fn chat_height(&self) -> usize {
        self.chat_end.saturating_sub(self.chat_start) as usize
    }
}

pub fn render_layout(
    stdout: &mut io::Stdout,
    messages: &[Message],
    input: &str,
    spinner_frame: Option<usize>,
    model: &str,
    menu_selected: Option<usize>,
    mode: AgentMode,
    session: Option<&Session>,
    plan_state: Option<&PlanState>,
) {
    let filtered = filtered_commands(input);
    let menu_open = !filtered.is_empty() && input.starts_with('/');
    let l = Layout::compute(menu_open);

    render_header(stdout, &l, model);
    render_messages(stdout, &l, messages, spinner_frame);
    render_footer(stdout, &l, input, spinner_frame, menu_open, &filtered, menu_selected, mode, session, plan_state);

    if let Some(PlanState::AwaitingApproval(text)) = plan_state {
        render_plan_approval(stdout, text);
    }

    stdout.flush().unwrap();
}

pub fn render_full(stdout: &mut io::Stdout) {
    execute!(stdout, terminal::Clear(ClearType::All)).unwrap();
}

fn clear_line(stdout: &mut io::Stdout, row: u16) {
    execute!(
        stdout,
        cursor::MoveTo(0, row),
        terminal::Clear(ClearType::CurrentLine),
    )
    .unwrap();
}

fn render_header(stdout: &mut io::Stdout, l: &Layout, model: &str) {
    let cols = l.cols as usize;

    for (i, line) in LOGO_LINES.iter().enumerate() {
        clear_line(stdout, i as u16);
        execute!(stdout, cursor::MoveTo(2, i as u16), Print(line)).unwrap();
    }

    clear_line(stdout, LOGO_HEIGHT);
    execute!(stdout, cursor::MoveTo(2, LOGO_HEIGHT), Print(TAGLINE)).unwrap();

    let version_str = format!("v{}  {}", VERSION, model);
    let tag_col = cols.saturating_sub(version_str.chars().count() + 2);
    execute!(
        stdout,
        cursor::MoveTo(tag_col as u16, LOGO_HEIGHT),
        Print(style::style(&version_str).dark_grey()),
    )
    .unwrap();

    let divider: String = std::iter::repeat(DIVIDER_CHAR).take(cols).collect();
    clear_line(stdout, LOGO_HEIGHT + 1);
    execute!(
        stdout,
        cursor::MoveTo(0, LOGO_HEIGHT + 1),
        Print(style::style(&divider).dark_grey()),
    )
    .unwrap();
}

fn render_messages(
    stdout: &mut io::Stdout,
    l: &Layout,
    messages: &[Message],
    spinner_frame: Option<usize>,
) {
    let cols = l.cols as usize;
    let chat_height = l.chat_height();
    let lines = build_display_lines(messages, cols, chat_height, spinner_frame);

    for i in 0..chat_height {
        let row = l.chat_start + i as u16;
        clear_line(stdout, row);
        if let Some(line) = lines.get(i) {
            execute!(stdout, cursor::MoveTo(0, row)).unwrap();
            render_display_line(stdout, line);
        }
    }
}

fn render_display_line(stdout: &mut io::Stdout, line: &DisplayLine) {
    match line {
        DisplayLine::User(text) => {
            execute!(stdout, Print(style::style(text).bold())).unwrap();
        }
        DisplayLine::Styled(styled) => {
            let indent = " ".repeat(styled.indent + 2);
            execute!(stdout, Print(&indent)).unwrap();
            for seg in &styled.segments {
                let sc: StyledContent<String> =
                    StyledContent::new(seg.style.clone(), seg.text.clone());
                execute!(stdout, PrintStyledContent(sc)).unwrap();
            }
        }
        DisplayLine::Spinner(text) => {
            execute!(stdout, Print(style::style(text).dark_grey())).unwrap();
        }
        DisplayLine::DiffAdd(text) => {
            let mut cs = ContentStyle::new();
            cs.foreground_color = Some(Color::Green);
            let sc = StyledContent::new(cs, text.clone());
            execute!(stdout, PrintStyledContent(sc)).unwrap();
        }
        DisplayLine::DiffRemove(text) => {
            let mut cs = ContentStyle::new();
            cs.foreground_color = Some(Color::Red);
            let sc = StyledContent::new(cs, text.clone());
            execute!(stdout, PrintStyledContent(sc)).unwrap();
        }
        DisplayLine::Empty => {}
    }
}

fn render_footer(
    stdout: &mut io::Stdout,
    l: &Layout,
    input: &str,
    spinner_frame: Option<usize>,
    menu_open: bool,
    filtered: &[(&str, &str)],
    menu_selected: Option<usize>,
    mode: AgentMode,
    session: Option<&Session>,
    plan_state: Option<&PlanState>,
) {
    let cols = l.cols as usize;
    let divider_row = l.chat_end;
    let input_row = divider_row + 1;
    let mode_row = divider_row + 2;

    let divider: String = std::iter::repeat(DIVIDER_CHAR).take(cols).collect();
    clear_line(stdout, divider_row);
    execute!(
        stdout,
        cursor::MoveTo(0, divider_row),
        Print(style::style(&divider).dark_grey()),
    )
    .unwrap();

    clear_line(stdout, input_row);
    if spinner_frame.is_some() {
        execute!(
            stdout,
            cursor::MoveTo(2, input_row),
            Print(style::style("...").dark_grey()),
        )
        .unwrap();
    } else {
        execute!(stdout, cursor::MoveTo(2, input_row), Print(input)).unwrap();
        let cursor_col = 2 + input.chars().count() as u16;
        execute!(
            stdout,
            cursor::MoveTo(cursor_col, input_row),
            Print(style::style(" ").negative()),
        )
        .unwrap();
    }

    clear_line(stdout, mode_row);
    let label_text = plan_state
        .map(|ps| ps.mode_label())
        .unwrap_or_else(|| mode.label());
    let mode_label = format!("  {label_text} [shift+tab]");
    execute!(stdout, cursor::MoveTo(0, mode_row)).unwrap();
    match mode {
        AgentMode::Normal => {
            execute!(stdout, Print(style::style(&mode_label).dark_grey())).unwrap();
        }
        AgentMode::Plan => {
            execute!(stdout, Print(style::style(&mode_label).with(Color::Blue))).unwrap();
        }
        AgentMode::AcceptAll => {
            execute!(stdout, Print(style::style(&mode_label).with(Color::Red))).unwrap();
        }
    }

    if let Some(sess) = session {
        let last = &sess.last_usage;
        let total = &sess.total_usage;
        if last.total() > 0 || total.total() > 0 {
            let estimate = sess.prompt_token_estimate();
            let token_str = format!(
                "last {}t (+{}p /{}c)  total {}t  ctx ~{}",
                last.total(),
                last.prompt_tokens,
                last.completion_tokens,
                total.total(),
                estimate,
            );
            let right_col = cols.saturating_sub(token_str.chars().count() + 2);
            execute!(stdout, cursor::MoveTo(right_col as u16, mode_row)).unwrap();
            if estimate > 10_000 {
                execute!(stdout, Print(style::style(&token_str).with(Color::Red))).unwrap();
            } else if estimate > 6_000 {
                execute!(stdout, Print(style::style(&token_str).with(Color::Yellow))).unwrap();
            } else {
                execute!(stdout, Print(style::style(&token_str).dark_grey())).unwrap();
            }
        }
    }

    if menu_open && !filtered.is_empty() {
        let menu_start = mode_row + 1;
        let sep: String = std::iter::repeat(DIVIDER_CHAR).take(cols).collect();
        clear_line(stdout, menu_start);
        execute!(
            stdout,
            cursor::MoveTo(0, menu_start),
            Print(style::style(&sep).dark_grey()),
        )
        .unwrap();

        for (i, (cmd, desc)) in filtered.iter().enumerate() {
            let row = menu_start + 1 + i as u16;
            let selected = menu_selected.map_or(false, |s| s == i);
            let line = format!("  {cmd:<12}  {desc}");
            clear_line(stdout, row);
            execute!(stdout, cursor::MoveTo(0, row)).unwrap();
            if selected {
                execute!(stdout, Print(style::style(&line).negative())).unwrap();
            } else {
                execute!(stdout, Print(style::style(&line).dark_grey())).unwrap();
            }
        }
    }
}

pub fn render_consent(stdout: &mut io::Stdout, description: &str, diff_lines: &[DiffLine]) {
    let (cols, rows) = terminal::size().unwrap_or((80, 24));
    let diff_height = diff_lines.len().min(20) as u16;
    let box_height = diff_height + 4;
    let top = rows.saturating_sub(box_height + 2);
    let width = cols.saturating_sub(4);

    let divider: String = std::iter::repeat(DIVIDER_CHAR).take(width as usize).collect();

    clear_line(stdout, top);
    execute!(
        stdout,
        cursor::MoveTo(2, top),
        Print(style::style(&divider).dark_grey()),
    )
    .unwrap();

    clear_line(stdout, top + 1);
    execute!(
        stdout,
        cursor::MoveTo(2, top + 1),
        Print(style::style(description).bold()),
    )
    .unwrap();

    for (i, dl) in diff_lines.iter().take(20).enumerate() {
        let row = top + 2 + i as u16;
        clear_line(stdout, row);
        execute!(stdout, cursor::MoveTo(2, row)).unwrap();
        match dl {
            DiffLine::Add(t) => {
                let mut cs = ContentStyle::new();
                cs.foreground_color = Some(Color::Green);
                execute!(stdout, PrintStyledContent(StyledContent::new(cs, format!("+  {t}")))).unwrap();
            }
            DiffLine::Remove(t) => {
                let mut cs = ContentStyle::new();
                cs.foreground_color = Some(Color::Red);
                execute!(stdout, PrintStyledContent(StyledContent::new(cs, format!("-  {t}")))).unwrap();
            }
            DiffLine::Context(t) => {
                execute!(stdout, Print(style::style(format!("   {t}")).dark_grey())).unwrap();
            }
        }
    }

    let prompt_row = top + 2 + diff_lines.len().min(20) as u16;
    clear_line(stdout, prompt_row);
    execute!(
        stdout,
        cursor::MoveTo(2, prompt_row),
        Print(style::style("apply? [y/N] ").dark_grey()),
    )
    .unwrap();

    stdout.flush().unwrap();
}

pub fn render_plan_draft(stdout: &mut io::Stdout, partial_text: &str) {
    let (cols, rows) = terminal::size().unwrap_or((80, 24));
    let plan_lines: Vec<&str> = partial_text.lines().collect();
    let visible = plan_lines.len().min(20) as u16;
    let box_height = visible + 3;
    let top = rows.saturating_sub(box_height + 2);
    let width = cols.saturating_sub(4);
    let divider: String = std::iter::repeat(DIVIDER_CHAR).take(width as usize).collect();

    clear_line(stdout, top);
    execute!(
        stdout,
        cursor::MoveTo(2, top),
        Print(style::style(&divider).dark_grey()),
    )
    .unwrap();

    clear_line(stdout, top + 1);
    execute!(
        stdout,
        cursor::MoveTo(2, top + 1),
        Print(style::style("drafting plan...").dark_grey()),
    )
    .unwrap();

    for (i, line) in plan_lines.iter().take(20).enumerate() {
        let row = top + 2 + i as u16;
        clear_line(stdout, row);
        execute!(
            stdout,
            cursor::MoveTo(2, row),
            Print(style::style(*line).dark_grey()),
        )
        .unwrap();
    }

    stdout.flush().unwrap();
}

pub fn render_plan_approval(stdout: &mut io::Stdout, plan_text: &str) {
    let (cols, rows) = terminal::size().unwrap_or((80, 24));
    let plan_lines: Vec<&str> = plan_text.lines().collect();
    let visible = plan_lines.len().min(20) as u16;
    let box_height = visible + 4;
    let top = rows.saturating_sub(box_height + 2);
    let width = cols.saturating_sub(4);
    let divider: String = std::iter::repeat(DIVIDER_CHAR).take(width as usize).collect();

    clear_line(stdout, top);
    execute!(
        stdout,
        cursor::MoveTo(2, top),
        Print(style::style(&divider).dark_grey()),
    )
    .unwrap();

    clear_line(stdout, top + 1);
    execute!(
        stdout,
        cursor::MoveTo(2, top + 1),
        Print(style::style("plan review").bold()),
    )
    .unwrap();

    for (i, line) in plan_lines.iter().take(20).enumerate() {
        let row = top + 2 + i as u16;
        clear_line(stdout, row);
        execute!(stdout, cursor::MoveTo(2, row)).unwrap();
        let truncated = if line.len() > width as usize {
            &line[..width as usize]
        } else {
            line
        };
        if let Some(rest) = truncated.strip_prefix(|c: char| c.is_ascii_digit())
            .and_then(|s| s.strip_prefix('.'))
        {
            let num = &truncated[..truncated.len() - rest.len()];
            execute!(
                stdout,
                Print(style::style(num).with(Color::Blue).bold()),
                Print(style::style(rest).reset()),
            ).unwrap();
        } else {
            execute!(stdout, Print(style::style(truncated).reset())).unwrap();
        }
    }

    let prompt_row = top + 2 + visible;
    clear_line(stdout, prompt_row);
    execute!(
        stdout,
        cursor::MoveTo(2, prompt_row),
        Print(style::style("[y] execute  [a] auto-approve  [e] edit  [n] discard").with(Color::Blue)),
    )
    .unwrap();

    stdout.flush().unwrap();
}

pub enum DiffLine {
    Add(String),
    Remove(String),
    Context(String),
}

pub fn diff_for_create(content: &str) -> Vec<DiffLine> {
    content
        .lines()
        .map(|l| DiffLine::Add(l.to_owned()))
        .collect()
}

pub fn diff_for_edit(search: &str, replace: &str) -> Vec<DiffLine> {
    let mut lines = Vec::new();
    for l in search.lines() {
        lines.push(DiffLine::Remove(l.to_owned()));
    }
    for l in replace.lines() {
        lines.push(DiffLine::Add(l.to_owned()));
    }
    lines
}

pub fn filtered_commands(input: &str) -> Vec<(&'static str, &'static str)> {
    if !input.starts_with('/') {
        return vec![];
    }
    COMMANDS
        .iter()
        .filter(|(cmd, _)| input == "/" || cmd.starts_with(input))
        .map(|&(cmd, desc)| (cmd, desc))
        .collect()
}

enum DisplayLine {
    User(String),
    Styled(StyledLine),
    Spinner(String),
    DiffAdd(String),
    DiffRemove(String),
    Empty,
}

fn build_display_lines(
    messages: &[Message],
    cols: usize,
    max_lines: usize,
    spinner_frame: Option<usize>,
) -> Vec<DisplayLine> {
    let mut lines: Vec<DisplayLine> = Vec::new();
    let content_width = cols.saturating_sub(4);

    for (idx, msg) in messages.iter().enumerate() {
        let is_user = matches!(msg.role, Role::User);
        let is_last = idx == messages.len() - 1;

        if !is_user && msg.content.is_empty() && is_last {
            if let Some(frame) = spinner_frame {
                let spinner = SPINNER_FRAMES[frame % SPINNER_FRAMES.len()];
                lines.push(DisplayLine::Spinner(format!("  {spinner}")));
                lines.push(DisplayLine::Empty);
            }
            continue;
        }

        if is_user {
            for word_line in msg.content.lines() {
                for chunk in simple_wrap(word_line, content_width) {
                    let pad = cols.saturating_sub(chunk.chars().count() + 4);
                    lines.push(DisplayLine::User(format!("{}{}", " ".repeat(pad), chunk)));
                }
            }
        } else {
            let styled = markdown::parse(&msg.content);
            let wrapped = markdown::wrap_styled(styled, content_width);
            let total = wrapped.len();
            for (i, mut sl) in wrapped.into_iter().enumerate() {
                if is_last && i == total - 1 {
                    if let Some(frame) = spinner_frame {
                        let spinner = SPINNER_FRAMES[frame % SPINNER_FRAMES.len()];
                        sl.segments.push(Segment {
                            text: format!(" {spinner}"),
                            style: ContentStyle::default(),
                        });
                    }
                }
                lines.push(DisplayLine::Styled(sl));
            }
        }

        lines.push(DisplayLine::Empty);
    }

    if lines.len() > max_lines {
        let skip = lines.len() - max_lines;
        lines.into_iter().skip(skip).collect()
    } else {
        lines
    }
}

fn simple_wrap(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![text.to_owned()];
    }
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if current.chars().count() + 1 + word.chars().count() <= width {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(current.clone());
            current = word.to_owned();
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}
