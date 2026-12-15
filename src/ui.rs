use crate::config::{AppConfig, TransferMode, compact_path};
use crate::skill::{DiffDirection, SkillEntry, SyncState};
use crate::transfer::Direction;
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction as LayoutDir, Layout, Margin, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, List, ListItem, ListState, Padding, Paragraph, Scrollbar,
    ScrollbarOrientation, ScrollbarState, Wrap,
};
use std::path::PathBuf;

// ── Theme (Tokyo Night inspired) ─────────────────────────────────────────────
const ACCENT: Color = Color::Rgb(125, 207, 255);
const MINT: Color = Color::Rgb(158, 206, 106);
const AMBER: Color = Color::Rgb(224, 175, 104);
const CORAL: Color = Color::Rgb(247, 118, 142);
const LAVENDER: Color = Color::Rgb(187, 154, 247);
const TEXT_BRIGHT: Color = Color::Rgb(228, 234, 255);
const TEXT: Color = Color::Rgb(192, 202, 245);
const SUBTEXT: Color = Color::Rgb(138, 147, 186);
const MUTED: Color = Color::Rgb(86, 95, 137);
const BORDER_DIM: Color = Color::Rgb(59, 66, 97);
const BG_HIGHLIGHT: Color = Color::Rgb(41, 46, 66);
const BG_PILL: Color = Color::Rgb(31, 35, 53);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivePane {
    Library,
    Global,
    Inspector,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMode {
    All,
    Modified,
    Unsynced,
    Warnings,
}

impl FilterMode {
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Modified,
            Self::Modified => Self::Unsynced,
            Self::Unsynced => Self::Warnings,
            Self::Warnings => Self::All,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Modified => "diff",
            Self::Unsynced => "unsynced",
            Self::Warnings => "warnings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    RemoveGlobal(Vec<String>),
    OverwriteModified { dir: Direction, ids: Vec<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Search,
    NewSkillName,
    NewSkillDesc,
    SetCollectionPath,
    Confirm,
    Help,
}

pub struct SyncStats {
    pub synced: usize,
    pub modified: usize,
    pub library_only: usize,
    pub global_only: usize,
}

pub struct OnboardingState<'a> {
    pub candidates: &'a [(PathBuf, usize)],
    pub selected_idx: usize,
    pub custom_input: &'a str,
    pub typing_custom: bool,
    pub error_msg: &'a str,
}

pub struct UiState<'a> {
    pub config: &'a AppConfig,
    pub active_pane: ActivePane,
    pub library_skills: Vec<&'a SkillEntry>,
    pub global_skills: Vec<&'a SkillEntry>,
    pub library_list_state: &'a mut ListState,
    pub global_list_state: &'a mut ListState,
    pub inspector_scroll: u16,
    pub selected_count: usize,
    pub stats: SyncStats,
    pub filter_mode: FilterMode,
    pub search_query: &'a str,
    pub input_mode: InputMode,
    pub input_buffer: &'a str,
    pub draft_slug: &'a str,
    pub status_message: &'a str,
    pub status_kind: StatusKind,
    pub confirm_action: Option<&'a ConfirmAction>,
}

pub fn render_onboarding(frame: &mut Frame, state: &OnboardingState<'_>) {
    let area = frame.area();
    let card_w = area.width.saturating_sub(6).clamp(44, 72);
    let card_h = (state.candidates.len() as u16 + 14).min(area.height.saturating_sub(2));
    let x = area.x + (area.width.saturating_sub(card_w)) / 2;
    let y = area.y + (area.height.saturating_sub(card_h)) / 2;
    let rect = Rect::new(x, y, card_w, card_h);

    let mut lines = vec![
        Line::from(vec![
            Span::styled(
                " ◆ skillforge ",
                Style::default()
                    .fg(Color::Rgb(22, 24, 34))
                    .bg(ACCENT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("  first-time setup", Style::default().fg(SUBTEXT)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Select your agent skills library folder:",
            Style::default().fg(TEXT_BRIGHT).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            "Skills sync cleanly between this library and ~/.config/opencode/skills/",
            Style::default().fg(SUBTEXT),
        )),
        Line::from(""),
    ];

    for (idx, (path, count)) in state.candidates.iter().enumerate() {
        let is_selected = !state.typing_custom && idx == state.selected_idx;
        let pointer = if is_selected { "▸ " } else { "  " };
        let row_bg = if is_selected { BG_HIGHLIGHT } else { Color::Reset };
        let path_style = if is_selected {
            Style::default()
                .fg(ACCENT)
                .bg(row_bg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(TEXT)
        };

        let (meta, meta_color) = if *count > 0 {
            (format!("  ({count} skills)"), MINT)
        } else if path.exists() {
            ("  (empty)".to_string(), MUTED)
        } else {
            ("  (create new)".to_string(), AMBER)
        };

        lines.push(Line::from(vec![
            Span::styled(pointer, Style::default().fg(ACCENT).bg(row_bg)),
            Span::styled(compact_path(path), path_style),
            Span::styled(meta, Style::default().fg(meta_color).bg(row_bg)),
        ]));
    }

    lines.push(Line::from(""));

    let custom_pointer = if state.typing_custom { "▸ " } else { "  " };
    let custom_label = if state.typing_custom {
        format!("Custom path: {}_", state.custom_input)
    } else if state.custom_input.is_empty() {
        "Custom path...  (press / or Tab to type)".to_string()
    } else {
        format!("Custom path: {}", state.custom_input)
    };

    lines.push(Line::from(vec![
        Span::styled(custom_pointer, Style::default().fg(ACCENT)),
        Span::styled(
            custom_label,
            if state.typing_custom {
                Style::default().fg(AMBER).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(MUTED)
            },
        ),
    ]));

    if !state.error_msg.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            format!("! {}", state.error_msg),
            Style::default().fg(CORAL),
        )));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        key_chip("↑/↓"),
        Span::styled(" choose   ", Style::default().fg(SUBTEXT)),
        key_chip("Tab"),
        Span::styled(" custom path   ", Style::default().fg(SUBTEXT)),
        key_chip("Enter"),
        Span::styled(" confirm   ", Style::default().fg(SUBTEXT)),
        key_chip("Esc"),
        Span::styled(" quit", Style::default().fg(SUBTEXT)),
    ]));

    let card = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(ACCENT))
                .padding(Padding::new(2, 2, 1, 1)),
        )
        .wrap(Wrap { trim: false });

    frame.render_widget(card, rect);
}

pub fn render_ui(frame: &mut Frame, state: &mut UiState<'_>) {
    let area = frame.area();
    let show_search_bar = state.input_mode == InputMode::Search;

    let constraints = if show_search_bar {
        vec![
            Constraint::Length(2),
            Constraint::Min(8),
            Constraint::Length(1),
            Constraint::Length(2),
        ]
    } else {
        vec![
            Constraint::Length(2),
            Constraint::Min(8),
            Constraint::Length(2),
        ]
    };

    let root = Layout::default()
        .direction(LayoutDir::Vertical)
        .constraints(constraints)
        .split(area);

    render_top_bar(frame, root[0], state);
    render_main_panes(frame, root[1], state);

    if show_search_bar {
        render_search_bar(frame, root[2], state);
        render_footer(frame, root[3], state);
    } else {
        render_footer(frame, root[2], state);
    }

    match state.input_mode {
        InputMode::NewSkillName | InputMode::NewSkillDesc | InputMode::SetCollectionPath => {
            render_prompt_modal(frame, area, state);
        }
        InputMode::Confirm => {
            render_confirm_modal(frame, area, state);
        }
        InputMode::Help => {
            render_help_modal(frame, area);
        }
        InputMode::Normal | InputMode::Search => {}
    }
}

fn render_top_bar(frame: &mut Frame, area: Rect, state: &UiState<'_>) {
    let rows = Layout::default()
        .direction(LayoutDir::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    // Row 1: Brand + Mode + Sync Stats + Filter/Search | Paths
    let top_cols = Layout::default()
        .direction(LayoutDir::Horizontal)
        .constraints([Constraint::Percentage(58), Constraint::Percentage(42)])
        .split(rows[0]);

    let (mode_label, mode_color) = match state.config.transfer_mode {
        TransferMode::Copy => (" COPY ", AMBER),
        TransferMode::Symlink => (" SYMLINK ", LAVENDER),
    };

    let mut left_spans = vec![
        Span::styled(
            " ◆ skillforge ",
            Style::default()
                .fg(Color::Rgb(22, 24, 34))
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            mode_label,
            Style::default()
                .fg(mode_color)
                .bg(BG_PILL)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ", Style::default()),
        Span::styled(format!("● {}", state.stats.synced), Style::default().fg(MINT)),
        Span::styled("  ", Style::default()),
        Span::styled(
            format!("◐ {}", state.stats.modified),
            Style::default().fg(if state.stats.modified > 0 { AMBER } else { MUTED }),
        ),
        Span::styled("  ", Style::default()),
        Span::styled(
            format!("○ {}", state.stats.library_only),
            Style::default().fg(if state.stats.library_only > 0 {
                ACCENT
            } else {
                MUTED
            }),
        ),
        Span::styled("  ", Style::default()),
        Span::styled(
            format!("◆ {}", state.stats.global_only),
            Style::default().fg(if state.stats.global_only > 0 {
                LAVENDER
            } else {
                MUTED
            }),
        ),
    ];

    if state.filter_mode != FilterMode::All {
        left_spans.push(Span::raw("  "));
        left_spans.push(Span::styled(
            format!(" filter:{} ", state.filter_mode.label()),
            Style::default().fg(AMBER).bg(BG_PILL),
        ));
    }

    if !state.search_query.is_empty() && state.input_mode != InputMode::Search {
        left_spans.push(Span::raw("  "));
        left_spans.push(Span::styled(
            format!(" /{} ", state.search_query),
            Style::default().fg(ACCENT).bg(BG_PILL),
        ));
    }

    let right_line = Line::from(vec![
        Span::styled("library ", Style::default().fg(MUTED)),
        Span::styled(
            compact_path(&state.config.collection_dir),
            Style::default().fg(TEXT),
        ),
        Span::styled("  →  ", Style::default().fg(ACCENT)),
        Span::styled(
            compact_path(&state.config.global_skills_dir),
            Style::default().fg(TEXT),
        ),
        Span::raw(" "),
    ])
    .right_aligned();

    frame.render_widget(Paragraph::new(Line::from(left_spans)), top_cols[0]);
    frame.render_widget(Paragraph::new(right_line), top_cols[1]);

    // Row 2: Status toast + selection count | ? help
    let bot_cols = Layout::default()
        .direction(LayoutDir::Horizontal)
        .constraints([Constraint::Percentage(75), Constraint::Percentage(25)])
        .split(rows[1]);

    let (status_icon, status_color) = match state.status_kind {
        StatusKind::Info => (" · ", SUBTEXT),
        StatusKind::Success => (" ✓ ", MINT),
        StatusKind::Warning => (" ! ", AMBER),
        StatusKind::Error => (" ✗ ", CORAL),
    };

    let mut status_spans = vec![
        Span::styled(status_icon, Style::default().fg(status_color).add_modifier(Modifier::BOLD)),
        Span::styled(state.status_message, Style::default().fg(status_color)),
    ];

    if state.selected_count > 0 {
        status_spans.push(Span::raw("   "));
        status_spans.push(Span::styled(
            format!(" {} marked ", state.selected_count),
            Style::default()
                .fg(Color::Rgb(22, 24, 34))
                .bg(MINT)
                .add_modifier(Modifier::BOLD),
        ));
    }

    let help_hint = Line::from(vec![
        key_chip("?"),
        Span::styled(" help ", Style::default().fg(MUTED)),
    ])
    .right_aligned();

    frame.render_widget(Paragraph::new(Line::from(status_spans)), bot_cols[0]);
    frame.render_widget(Paragraph::new(help_hint), bot_cols[1]);
}

fn render_skill_column<'a>(
    title: &str,
    skills: &[&'a SkillEntry],
    is_focused: bool,
) -> List<'a> {
    let items: Vec<ListItem<'a>> = skills
        .iter()
        .map(|s| {
            let (dot, dot_color) = match s.sync_state {
                SyncState::Synced => ("●", MINT),
                SyncState::Modified => ("◐", AMBER),
                SyncState::CollectionOnly => ("○", ACCENT),
                SyncState::GlobalOnly => ("◆", LAVENDER),
            };

            let mut spans = vec![Span::styled(format!(" {dot} "), Style::default().fg(dot_color))];

            if s.selected {
                spans.push(Span::styled(
                    "✓ ",
                    Style::default().fg(MINT).add_modifier(Modifier::BOLD),
                ));
            }

            let name_color = if s.selected {
                MINT
            } else if is_focused {
                TEXT_BRIGHT
            } else {
                TEXT
            };
            spans.push(Span::styled(&s.id, Style::default().fg(name_color)));

            if s.is_symlink_global {
                spans.push(Span::styled(" ⇄", Style::default().fg(LAVENDER)));
            }
            if !s.warnings.is_empty() {
                spans.push(Span::styled(" !", Style::default().fg(CORAL).add_modifier(Modifier::BOLD)));
            }

            ListItem::new(Line::from(spans))
        })
        .collect();

    let border_color = if is_focused { ACCENT } else { BORDER_DIM };
    let title_color = if is_focused { ACCENT } else { SUBTEXT };
    let marker = if is_focused { "◆ " } else { "  " };

    let header_line = Line::from(vec![
        Span::styled(
            format!(" {marker}{title}"),
            Style::default()
                .fg(title_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" ({}) ", skills.len()), Style::default().fg(MUTED)),
    ]);

    List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(border_color))
                .title(header_line)
                .padding(Padding::new(0, 1, 0, 0)),
        )
        .highlight_symbol(if is_focused { "▸" } else { " " })
        .highlight_style(if is_focused {
            Style::default()
                .bg(BG_HIGHLIGHT)
                .fg(TEXT_BRIGHT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().bg(Color::Rgb(30, 33, 48)).fg(TEXT)
        })
}

fn render_main_panes(frame: &mut Frame, area: Rect, state: &mut UiState<'_>) {
    let panes = Layout::default()
        .direction(LayoutDir::Horizontal)
        .constraints([
            Constraint::Percentage(26),
            Constraint::Percentage(26),
            Constraint::Percentage(48),
        ])
        .split(area);

    let lib_focused = state.active_pane == ActivePane::Library;
    let glob_focused = state.active_pane == ActivePane::Global;
    let insp_focused = state.active_pane == ActivePane::Inspector;

    let lib_list = render_skill_column("LIBRARY", &state.library_skills, lib_focused);
    let glob_list = render_skill_column("GLOBAL", &state.global_skills, glob_focused);

    frame.render_stateful_widget(lib_list, panes[0], state.library_list_state);
    frame.render_stateful_widget(glob_list, panes[1], state.global_list_state);

    // Scrollbars for lists when needed
    render_list_scrollbar(
        frame,
        panes[0],
        state.library_skills.len(),
        state.library_list_state.selected().unwrap_or(0),
    );
    render_list_scrollbar(
        frame,
        panes[1],
        state.global_skills.len(),
        state.global_list_state.selected().unwrap_or(0),
    );

    // Selected skill: prefer the last active list (if Inspector is focused, look at Library first or whichever has selection)
    let selected_skill = match state.active_pane {
        ActivePane::Library => state
            .library_list_state
            .selected()
            .and_then(|idx| state.library_skills.get(idx))
            .copied(),
        ActivePane::Global => state
            .global_list_state
            .selected()
            .and_then(|idx| state.global_skills.get(idx))
            .copied(),
        ActivePane::Inspector => state
            .library_list_state
            .selected()
            .and_then(|idx| state.library_skills.get(idx))
            .copied()
            .or_else(|| {
                state
                    .global_list_state
                    .selected()
                    .and_then(|idx| state.global_skills.get(idx))
                    .copied()
            }),
    };

    render_inspector(frame, panes[2], selected_skill, state.inspector_scroll, insp_focused, state.active_pane);
}

fn render_list_scrollbar(frame: &mut Frame, area: Rect, total: usize, pos: usize) {
    let inner_h = area.height.saturating_sub(2) as usize;
    if total > inner_h && inner_h > 0 {
        let mut sb_state = ScrollbarState::new(total).position(pos);
        let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(Some("│"))
            .thumb_symbol("┃")
            .track_style(Style::default().fg(BORDER_DIM))
            .thumb_style(Style::default().fg(MUTED));
        frame.render_stateful_widget(scrollbar, area.inner(Margin::new(0, 1)), &mut sb_state);
    }
}

fn render_inspector(
    frame: &mut Frame,
    area: Rect,
    selected_skill: Option<&SkillEntry>,
    scroll: u16,
    is_focused: bool,
    active_pane: ActivePane,
) {
    let mut lines: Vec<Line<'_>> = Vec::new();

    if let Some(sk) = selected_skill {
        let (badge_bg, badge_fg) = match sk.sync_state {
            SyncState::Synced => (MINT, Color::Rgb(22, 24, 34)),
            SyncState::Modified => (AMBER, Color::Rgb(22, 24, 34)),
            SyncState::CollectionOnly => (ACCENT, Color::Rgb(22, 24, 34)),
            SyncState::GlobalOnly => (LAVENDER, Color::Rgb(22, 24, 34)),
        };

        let mut header_spans = vec![
            Span::styled(
                &sk.id,
                Style::default()
                    .fg(TEXT_BRIGHT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(
                format!(" {} ", sk.sync_state.badge()),
                Style::default()
                    .fg(badge_fg)
                    .bg(badge_bg)
                    .add_modifier(Modifier::BOLD),
            ),
        ];

        if sk.is_symlink_global {
            header_spans.push(Span::raw(" "));
            header_spans.push(Span::styled(
                " symlink ",
                Style::default().fg(LAVENDER).bg(BG_PILL),
            ));
        }

        if let Some(diff_dir) = sk.diff_direction {
            let diff_label = match diff_dir {
                DiffDirection::LibraryNewer => " library newer ",
                DiffDirection::GlobalNewer => " global newer ",
                DiffDirection::Diverged => " diverged ",
            };
            header_spans.push(Span::raw(" "));
            header_spans.push(Span::styled(
                diff_label,
                Style::default().fg(AMBER).bg(BG_PILL),
            ));
        }

        header_spans.push(Span::styled(
            format!("  {}L", sk.line_count),
            Style::default().fg(MUTED),
        ));

        lines.push(Line::from(header_spans));

        if let Some(ref fm_name) = sk.frontmatter_name
            && fm_name != &sk.id
        {
            lines.push(Line::from(vec![
                Span::styled("frontmatter.name  ", Style::default().fg(MUTED)),
                Span::styled(fm_name, Style::default().fg(AMBER)),
            ]));
        }

        if !sk.description.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                &sk.description,
                Style::default().fg(SUBTEXT),
            )));
        }

        if !sk.supporting_files.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(vec![
                Span::styled("assets  ", Style::default().fg(MUTED)),
                Span::styled(sk.supporting_files.join(" · "), Style::default().fg(ACCENT)),
            ]));
        }

        if !sk.warnings.is_empty() {
            lines.push(Line::from(""));
            for w in &sk.warnings {
                lines.push(Line::from(vec![
                    Span::styled("⚠ ", Style::default().fg(CORAL).add_modifier(Modifier::BOLD)),
                    Span::styled(w, Style::default().fg(CORAL)),
                ]));
            }
        }

        lines.push(Line::from(""));
        lines.push(Line::from(vec![
            Span::styled("SKILL.md ", Style::default().fg(MUTED).add_modifier(Modifier::BOLD)),
            Span::styled(
                "────────────────────────────────────────",
                Style::default().fg(BORDER_DIM),
            ),
        ]));
        lines.push(Line::from(""));

        render_markdown_lines(&sk.preview_lines, &mut lines);
    } else {
        let hint = match active_pane {
            ActivePane::Library | ActivePane::Inspector => {
                "Your library is empty.\nPress 'n' to scaffold a new skill or 'c' to change library path."
            }
            ActivePane::Global => {
                "No skills in Global.\nSwitch to Library (Tab) and press Enter or 'd' to deploy."
            }
        };
        for l in hint.lines() {
            lines.push(Line::from(Span::styled(l, Style::default().fg(SUBTEXT))));
        }
    }

    let total_lines = lines.len();
    let clamped_scroll = scroll.min(total_lines.saturating_sub(1) as u16);

    let border_color = if is_focused { ACCENT } else { BORDER_DIM };
    let title_color = if is_focused { ACCENT } else { SUBTEXT };
    let marker = if is_focused { "◆ " } else { "  " };

    let mut title_spans = vec![Span::styled(
        format!(" {marker}INSPECTOR "),
        Style::default()
            .fg(title_color)
            .add_modifier(Modifier::BOLD),
    )];

    if total_lines > 0 && clamped_scroll > 0 {
        title_spans.push(Span::styled(
            format!("↑{} ", clamped_scroll),
            Style::default().fg(MUTED),
        ));
    }

    let detail = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(border_color))
                .title(Line::from(title_spans))
                .padding(Padding::new(2, 2, 1, 0)),
        )
        .wrap(Wrap { trim: false })
        .scroll((clamped_scroll, 0));

    frame.render_widget(detail, area);

    let inner_h = area.height.saturating_sub(3) as usize;
    if total_lines > inner_h && inner_h > 0 {
        let mut sb_state = ScrollbarState::new(total_lines).position(clamped_scroll as usize);
        let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(Some("│"))
            .thumb_symbol("┃")
            .track_style(Style::default().fg(BORDER_DIM))
            .thumb_style(Style::default().fg(MUTED));
        frame.render_stateful_widget(scrollbar, area.inner(Margin::new(0, 1)), &mut sb_state);
    }
}

fn render_markdown_lines<'a>(raw_lines: &'a [String], out: &mut Vec<Line<'a>>) {
    let mut in_code_block = false;

    for raw in raw_lines {
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") {
            in_code_block = !in_code_block;
            out.push(Line::from(Span::styled(
                raw.as_str(),
                Style::default().fg(MUTED),
            )));
            continue;
        }

        if in_code_block {
            out.push(Line::from(vec![
                Span::styled("│ ", Style::default().fg(BORDER_DIM)),
                Span::styled(raw.as_str(), Style::default().fg(MINT)),
            ]));
            continue;
        }

        if trimmed.starts_with("# ") {
            out.push(Line::from(Span::styled(
                raw.as_str(),
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            )));
        } else if trimmed.starts_with("## ") || trimmed.starts_with("### ") {
            out.push(Line::from(Span::styled(
                raw.as_str(),
                Style::default().fg(LAVENDER).add_modifier(Modifier::BOLD),
            )));
        } else if trimmed == "---" || trimmed == "***" {
            out.push(Line::from(Span::styled(
                "────────────────────────────────────────",
                Style::default().fg(BORDER_DIM),
            )));
        } else if let Some(rest) = trimmed.strip_prefix("> ") {
            out.push(Line::from(vec![
                Span::styled("▎ ", Style::default().fg(ACCENT)),
                Span::styled(rest, Style::default().fg(SUBTEXT).add_modifier(Modifier::ITALIC)),
            ]));
        } else if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
            let indent_len = raw.len() - trimmed.len();
            let indent = &raw[..indent_len];
            let mut spans = vec![
                Span::raw(indent),
                Span::styled("• ", Style::default().fg(ACCENT)),
            ];
            push_inline_code_spans(rest, TEXT, &mut spans);
            out.push(Line::from(spans));
        } else {
            let mut spans = Vec::new();
            push_inline_code_spans(raw, TEXT, &mut spans);
            out.push(Line::from(spans));
        }
    }
}

fn push_inline_code_spans<'a>(text: &'a str, base_color: Color, out: &mut Vec<Span<'a>>) {
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        if start > 0 {
            out.push(Span::styled(&rest[..start], Style::default().fg(base_color)));
        }
        let after_tick = &rest[start + 1..];
        if let Some(end) = after_tick.find('`') {
            out.push(Span::styled(
                &after_tick[..end],
                Style::default().fg(AMBER).bg(BG_PILL),
            ));
            rest = &after_tick[end + 1..];
        } else {
            out.push(Span::styled(&rest[start..], Style::default().fg(base_color)));
            return;
        }
    }
    if !rest.is_empty() {
        out.push(Span::styled(rest, Style::default().fg(base_color)));
    }
}

fn render_search_bar(frame: &mut Frame, area: Rect, state: &UiState<'_>) {
    let total_matches = state.library_skills.len() + state.global_skills.len();
    let line = Line::from(vec![
        Span::styled(
            " SEARCH ",
            Style::default()
                .fg(Color::Rgb(22, 24, 34))
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" /", Style::default().fg(ACCENT)),
        Span::styled(
            format!("{}_", state.input_buffer),
            Style::default().fg(TEXT_BRIGHT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("   ({total_matches} matches)"),
            Style::default().fg(SUBTEXT),
        ),
        Span::styled("   Enter keep · Esc clear", Style::default().fg(MUTED)),
    ]);
    frame.render_widget(
        Paragraph::new(line).style(Style::default().bg(BG_PILL)),
        area,
    );
}

fn render_footer(frame: &mut Frame, area: Rect, state: &UiState<'_>) {
    let primary_action = match state.active_pane {
        ActivePane::Library => ("Enter/d", " deploy  ", MINT),
        ActivePane::Global => ("Enter/p", " pull  ", MINT),
        ActivePane::Inspector => ("J/K", " scroll  ", ACCENT),
    };

    let mut spans = vec![
        Span::raw(" "),
        key_chip("Tab"),
        Span::styled(" pane  ", Style::default().fg(SUBTEXT)),
        key_chip("Space"),
        Span::styled(" mark  ", Style::default().fg(SUBTEXT)),
        Span::styled(
            format!(" {} ", primary_action.0),
            Style::default()
                .fg(Color::Rgb(22, 24, 34))
                .bg(primary_action.2)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(primary_action.1, Style::default().fg(SUBTEXT)),
    ];

    if state.active_pane == ActivePane::Global {
        spans.push(Span::styled(
            " x ",
            Style::default()
                .fg(Color::Rgb(22, 24, 34))
                .bg(CORAL)
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(" remove  ", Style::default().fg(SUBTEXT)));
    }

    spans.extend([
        key_chip("e"),
        Span::styled(" edit  ", Style::default().fg(SUBTEXT)),
        key_chip("/"),
        Span::styled(" search  ", Style::default().fg(SUBTEXT)),
        key_chip("f"),
        Span::styled(" filter  ", Style::default().fg(SUBTEXT)),
        key_chip("m"),
        Span::styled(" mode  ", Style::default().fg(SUBTEXT)),
        key_chip("n"),
        Span::styled(" new  ", Style::default().fg(SUBTEXT)),
        key_chip("?"),
        Span::styled(" help  ", Style::default().fg(SUBTEXT)),
        key_chip("q"),
        Span::styled(" quit", Style::default().fg(SUBTEXT)),
    ]);

    let bar = Paragraph::new(Line::from(spans)).block(
        Block::default()
            .borders(Borders::TOP)
            .border_style(Style::default().fg(BORDER_DIM)),
    );
    frame.render_widget(bar, area);
}

fn render_prompt_modal(frame: &mut Frame, area: Rect, state: &UiState<'_>) {
    let popup_w = area.width.saturating_sub(8).clamp(38, 70);
    let popup_h = 6;
    let x = area.x + (area.width.saturating_sub(popup_w)) / 2;
    let y = area.y + (area.height.saturating_sub(popup_h)) / 2;
    let rect = Rect::new(x, y, popup_w, popup_h);

    frame.render_widget(Clear, rect);

    let desc_title = format!("Description · {}", state.draft_slug);
    let (title, hint) = match state.input_mode {
        InputMode::NewSkillName => ("New skill slug", "Lowercase [a-z0-9-] · Enter for description"),
        InputMode::NewSkillDesc => (desc_title.as_str(), "Enter to create in library · Esc to cancel"),
        InputMode::SetCollectionPath => (
            "Library folder",
            "Supports ~/ · saves to ~/.config/skillforge/config.toml",
        ),
        _ => ("", ""),
    };

    let content = vec![
        Line::from(Span::styled(
            title,
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            format!("▸ {}_", state.input_buffer),
            Style::default().fg(TEXT_BRIGHT),
        )),
        Line::from(Span::styled(hint, Style::default().fg(MUTED))),
    ];

    let widget = Paragraph::new(content).block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(ACCENT))
            .padding(Padding::new(2, 2, 0, 0)),
    );
    frame.render_widget(widget, rect);
}

fn render_confirm_modal(frame: &mut Frame, area: Rect, state: &UiState<'_>) {
    let Some(action) = state.confirm_action else {
        return;
    };

    let (title, accent, verb, ids) = match action {
        ConfirmAction::RemoveGlobal(ids) => ("Remove from Global?", CORAL, "delete from global", ids),
        ConfirmAction::OverwriteModified { dir, ids } => {
            let v = match dir {
                Direction::DeployToGlobal => "overwrite global copy with library",
                Direction::PullToCollection => "overwrite library copy with global",
            };
            ("Overwrite modified skill(s)?", AMBER, v, ids)
        }
    };

    let shown = ids.len().min(5);
    let extra = ids.len().saturating_sub(shown);
    let popup_w = area.width.saturating_sub(8).clamp(44, 66);
    let popup_h = (7 + shown + usize::from(extra > 0)) as u16;
    let x = area.x + (area.width.saturating_sub(popup_w)) / 2;
    let y = area.y + (area.height.saturating_sub(popup_h)) / 2;
    let rect = Rect::new(x, y, popup_w, popup_h);

    frame.render_widget(Clear, rect);

    let mut lines = vec![
        Line::from(Span::styled(
            title,
            Style::default().fg(accent).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            format!("This will {verb}:"),
            Style::default().fg(SUBTEXT),
        )),
        Line::from(""),
    ];

    for id in ids.iter().take(shown) {
        lines.push(Line::from(vec![
            Span::styled("  • ", Style::default().fg(accent)),
            Span::styled(id, Style::default().fg(TEXT_BRIGHT)),
        ]));
    }
    if extra > 0 {
        lines.push(Line::from(Span::styled(
            format!("  … and {extra} more"),
            Style::default().fg(MUTED),
        )));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        key_chip("y / Enter"),
        Span::styled(" confirm   ", Style::default().fg(SUBTEXT)),
        key_chip("n / Esc"),
        Span::styled(" cancel", Style::default().fg(SUBTEXT)),
    ]));

    let widget = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(accent))
            .padding(Padding::new(2, 2, 1, 1)),
    );
    frame.render_widget(widget, rect);
}

fn render_help_modal(frame: &mut Frame, area: Rect) {
    let popup_w = area.width.saturating_sub(6).clamp(50, 72);
    let popup_h = 19.min(area.height.saturating_sub(2));
    let x = area.x + (area.width.saturating_sub(popup_w)) / 2;
    let y = area.y + (area.height.saturating_sub(popup_h)) / 2;
    let rect = Rect::new(x, y, popup_w, popup_h);

    frame.render_widget(Clear, rect);

    let rows = [
        ("Tab / h / l", "Cycle focus: Library → Global → Inspector"),
        ("j / k / ↑ / ↓", "Move selection (or scroll in Inspector)"),
        ("J / K / PgDn/Up", "Scroll Inspector preview from any pane"),
        ("Space / a", "Mark item / toggle mark all in active pane"),
        ("Enter / d", "Deploy selected to Global"),
        ("Enter / p", "Pull selected to Library"),
        ("x", "Remove selected from Global (with confirm)"),
        ("e", "Open SKILL.md in $EDITOR"),
        ("/", "Live search across skills"),
        ("f", "Cycle filter: all → diff → unsynced → warnings"),
        ("m", "Toggle transfer mode: copy ↔ symlink"),
        ("n / c / r", "New skill / change library path / refresh"),
        ("Esc", "Clear search, filter, or marked selection"),
    ];

    let mut lines = vec![
        Line::from(vec![
            Span::styled(
                " ◆ Keyboard Shortcuts ",
                Style::default()
                    .fg(Color::Rgb(22, 24, 34))
                    .bg(ACCENT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("   press ? or Esc to close", Style::default().fg(MUTED)),
        ]),
        Line::from(""),
    ];

    for (key, desc) in rows {
        lines.push(Line::from(vec![
            Span::styled(format!(" {key:<16} "), Style::default().fg(ACCENT).bg(BG_PILL)),
            Span::raw(" "),
            Span::styled(desc, Style::default().fg(TEXT)),
        ]));
    }

    let widget = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(ACCENT))
                .padding(Padding::new(2, 2, 1, 1)),
        )
        .wrap(Wrap { trim: false });

    frame.render_widget(widget, rect);
}

fn key_chip(key: &str) -> Span<'_> {
    Span::styled(
        format!(" {key} "),
        Style::default()
            .fg(ACCENT)
            .bg(BG_PILL)
            .add_modifier(Modifier::BOLD),
    )
}