use crate::config::{AppConfig, compact_path};
use crate::skill::{SkillEntry, SyncState};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction as LayoutDir, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Padding, Paragraph, Wrap};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivePane {
    Library,
    Global,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Search,
    NewSkillName,
    NewSkillDesc,
    SetCollectionPath,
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
    pub search_query: &'a str,
    pub input_mode: InputMode,
    pub input_buffer: &'a str,
    pub draft_slug: &'a str,
    pub status_message: &'a str,
}

pub fn render_onboarding(frame: &mut Frame, state: &OnboardingState<'_>) {
    let area = frame.area();
    let card_w = area.width.saturating_sub(6).clamp(42, 68);
    let card_h = (state.candidates.len() as u16 + 12).min(area.height.saturating_sub(2));
    let x = area.x + (area.width.saturating_sub(card_w)) / 2;
    let y = area.y + (area.height.saturating_sub(card_h)) / 2;
    let rect = Rect::new(x, y, card_w, card_h);

    let mut lines = vec![
        Line::from(vec![
            Span::styled(
                "skillforge",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("  ·  first-time setup", Style::default().fg(Color::DarkGray)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "Select your agent skills library folder:",
            Style::default().fg(Color::White),
        )),
        Line::from(Span::styled(
            "Skills will sync between this library and ~/.config/opencode/skills/",
            Style::default().fg(Color::DarkGray),
        )),
        Line::from(""),
    ];

    for (idx, (path, count)) in state.candidates.iter().enumerate() {
        let is_selected = !state.typing_custom && idx == state.selected_idx;
        let pointer = if is_selected { "▸ " } else { "  " };
        let path_style = if is_selected {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };

        let meta = if *count > 0 {
            format!("  ({count} skills)")
        } else if path.exists() {
            "  (empty)".to_string()
        } else {
            "  (create new)".to_string()
        };

        lines.push(Line::from(vec![
            Span::styled(pointer, Style::default().fg(Color::Cyan)),
            Span::styled(compact_path(path), path_style),
            Span::styled(meta, Style::default().fg(Color::DarkGray)),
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
        Span::styled(custom_pointer, Style::default().fg(Color::Cyan)),
        Span::styled(
            custom_label,
            if state.typing_custom {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::DarkGray)
            },
        ),
    ]));

    if !state.error_msg.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            state.error_msg,
            Style::default().fg(Color::Red),
        )));
    }

    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("↑/↓", Style::default().fg(Color::Cyan)),
        Span::styled(" choose   ", Style::default().fg(Color::DarkGray)),
        Span::styled("Tab", Style::default().fg(Color::Cyan)),
        Span::styled(" custom path   ", Style::default().fg(Color::DarkGray)),
        Span::styled("Enter", Style::default().fg(Color::Cyan)),
        Span::styled(" confirm   ", Style::default().fg(Color::DarkGray)),
        Span::styled("Esc", Style::default().fg(Color::Cyan)),
        Span::styled(" quit", Style::default().fg(Color::DarkGray)),
    ]));

    let card = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::DarkGray))
                .padding(Padding::new(2, 2, 1, 1)),
        )
        .wrap(Wrap { trim: false });

    frame.render_widget(card, rect);
}

pub fn render_ui(frame: &mut Frame, state: &mut UiState<'_>) {
    let area = frame.area();
    let root = Layout::default()
        .direction(LayoutDir::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Min(8),
            Constraint::Length(2),
        ])
        .split(area);

    render_top_bar(frame, root[0], state);
    render_main_panes(frame, root[1], state);
    render_footer(frame, root[2], state);

    if matches!(
        state.input_mode,
        InputMode::Search
            | InputMode::NewSkillName
            | InputMode::NewSkillDesc
            | InputMode::SetCollectionPath
    ) {
        render_prompt_modal(frame, area, state);
    }
}

fn render_top_bar(frame: &mut Frame, area: Rect, state: &UiState<'_>) {
    let cols = Layout::default()
        .direction(LayoutDir::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(area);

    let mut left_spans = vec![
        Span::styled(
            " skillforge",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ·  ", Style::default().fg(Color::DarkGray)),
        Span::styled(
            format!("mode:{}", state.config.transfer_mode.label()),
            Style::default().fg(Color::Yellow),
        ),
    ];

    if !state.search_query.is_empty() {
        left_spans.push(Span::styled("  ·  ", Style::default().fg(Color::DarkGray)));
        left_spans.push(Span::styled(
            format!("/{}", state.search_query),
            Style::default().fg(Color::Cyan),
        ));
    }

    if !state.status_message.is_empty() {
        left_spans.push(Span::styled("  ·  ", Style::default().fg(Color::DarkGray)));
        left_spans.push(Span::styled(
            state.status_message,
            Style::default().fg(Color::Green),
        ));
    }

    let right_line = Line::from(vec![
        Span::styled("library ", Style::default().fg(Color::DarkGray)),
        Span::styled(
            compact_path(&state.config.collection_dir),
            Style::default().fg(Color::White),
        ),
        Span::styled("  →  global ", Style::default().fg(Color::DarkGray)),
        Span::styled("~/.config/opencode/skills ", Style::default().fg(Color::White)),
    ])
    .right_aligned();

    let left_block = Paragraph::new(Line::from(left_spans)).block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(Color::DarkGray)),
    );
    let right_block = Paragraph::new(right_line).block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(Color::DarkGray)),
    );

    frame.render_widget(left_block, cols[0]);
    frame.render_widget(right_block, cols[1]);
}


fn render_skill_column<'a>(
    title: &str,
    subtitle: &'a str,
    skills: &[&'a SkillEntry],
    is_focused: bool,
) -> List<'a> {
    let items: Vec<ListItem<'a>> = skills
        .iter()
        .map(|s| {
            let (dot, dot_color) = match s.sync_state {
                SyncState::Synced => ("●", Color::Green),
                SyncState::Modified => ("◐", Color::Yellow),
                SyncState::CollectionOnly => ("○", Color::Cyan),
                SyncState::GlobalOnly => ("◆", Color::Magenta),
            };
            let pin = if s.selected { "✓ " } else { "" };
            let warn = if s.warnings.is_empty() { "" } else { " !" };

            let line = Line::from(vec![
                Span::styled(format!(" {dot} "), Style::default().fg(dot_color)),
                Span::styled(pin, Style::default().fg(Color::Cyan)),
                Span::styled(
                    &s.id,
                    Style::default().fg(if is_focused { Color::White } else { Color::Gray }),
                ),
                Span::styled(warn, Style::default().fg(Color::Red)),
            ]);
            ListItem::new(line)
        })
        .collect();

    let header_color = if is_focused {
        Color::Cyan
    } else {
        Color::DarkGray
    };

    let header_line = Line::from(vec![
        Span::styled(
            format!(" {title}"),
            Style::default()
                .fg(header_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" ({}) ", skills.len()),
            Style::default().fg(Color::DarkGray),
        ),
        Span::styled(subtitle, Style::default().fg(Color::DarkGray)),
    ]);

    List::new(items)
        .block(
            Block::default()
                .borders(Borders::RIGHT)
                .border_style(Style::default().fg(Color::DarkGray))
                .title(header_line)
                .padding(Padding::new(0, 1, 1, 0)),
        )
        .highlight_symbol(if is_focused { "▸" } else { " " })
        .highlight_style(if is_focused {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        })
}

fn render_main_panes(frame: &mut Frame, area: Rect, state: &mut UiState<'_>) {
    let panes = Layout::default()
        .direction(LayoutDir::Horizontal)
        .constraints([
            Constraint::Percentage(27),
            Constraint::Percentage(27),
            Constraint::Percentage(46),
        ])
        .split(area);

    let lib_focused = state.active_pane == ActivePane::Library;
    let glob_focused = state.active_pane == ActivePane::Global;

    let lib_subtitle = compact_path(&state.config.collection_dir);
    let lib_list = render_skill_column(
        "LIBRARY",
        &lib_subtitle,
        &state.library_skills,
        lib_focused,
    );
    let glob_list = render_skill_column(
        "GLOBAL",
        "opencode",
        &state.global_skills,
        glob_focused,
    );

    frame.render_stateful_widget(lib_list, panes[0], state.library_list_state);
    frame.render_stateful_widget(glob_list, panes[1], state.global_list_state);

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
    };

    let mut lines = Vec::new();
    if let Some(sk) = selected_skill {
        let loc_tag = match (sk.in_collection, sk.in_global) {
            (true, true) if sk.is_symlink_global => "synced · symlink",
            (true, true) => "in library & global",
            (true, false) => "in library only",
            (false, true) => "in global only",
            (false, false) => "",
        };

        lines.push(Line::from(vec![
            Span::styled(
                &sk.id,
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("   {loc_tag}"), Style::default().fg(Color::Cyan)),
            Span::styled(
                format!("   {}L", sk.line_count),
                Style::default().fg(Color::DarkGray),
            ),
        ]));

        if !sk.description.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                &sk.description,
                Style::default().fg(Color::Gray),
            )));
        }

        if !sk.supporting_files.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(vec![
                Span::styled("assets  ", Style::default().fg(Color::DarkGray)),
                Span::styled(
                    sk.supporting_files.join(" · "),
                    Style::default().fg(Color::White),
                ),
            ]));
        }

        for w in &sk.warnings {
            lines.push(Line::from(vec![
                Span::styled("! ", Style::default().fg(Color::Red)),
                Span::styled(w, Style::default().fg(Color::Red)),
            ]));
        }

        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "SKILL.md",
            Style::default().fg(Color::DarkGray),
        )));
        lines.push(Line::from(""));

        for pl in &sk.preview_lines {
            lines.push(Line::from(Span::styled(
                pl.as_str(),
                Style::default().fg(Color::White),
            )));
        }
    } else {
        let hint = match state.active_pane {
            ActivePane::Library => {
                "Your library is empty. Press 'n' to create a skill or 'c' to change library path."
            }
            ActivePane::Global => {
                "No skills deployed globally yet. Press Tab to switch to Library and Enter to deploy."
            }
        };
        lines.push(Line::from(Span::styled(
            hint,
            Style::default().fg(Color::DarkGray),
        )));
    }

    let detail = Paragraph::new(lines)
        .block(Block::default().padding(Padding::new(2, 2, 1, 0)))
        .wrap(Wrap { trim: false });

    frame.render_widget(detail, panes[2]);
}

fn render_footer(frame: &mut Frame, area: Rect, state: &UiState<'_>) {
    let primary_action = match state.active_pane {
        ActivePane::Library => ("Enter/d", " deploy → global  "),
        ActivePane::Global => ("Enter/p", " pull → library  "),
    };

    let mut spans = vec![
        Span::styled(" Tab/←→", Style::default().fg(Color::Cyan)),
        Span::styled(" pane  ", Style::default().fg(Color::DarkGray)),
        Span::styled("↑↓", Style::default().fg(Color::Cyan)),
        Span::styled(" nav  ", Style::default().fg(Color::DarkGray)),
        Span::styled("Space", Style::default().fg(Color::Cyan)),
        Span::styled(" mark  ", Style::default().fg(Color::DarkGray)),
        Span::styled(primary_action.0, Style::default().fg(Color::Green)),
        Span::styled(primary_action.1, Style::default().fg(Color::DarkGray)),
    ];

    if state.active_pane == ActivePane::Global {
        spans.push(Span::styled("x", Style::default().fg(Color::Red)));
        spans.push(Span::styled(" remove  ", Style::default().fg(Color::DarkGray)));
    }

    spans.extend([
        Span::styled("m", Style::default().fg(Color::Cyan)),
        Span::styled(" copy/link  ", Style::default().fg(Color::DarkGray)),
        Span::styled("/", Style::default().fg(Color::Cyan)),
        Span::styled(" search  ", Style::default().fg(Color::DarkGray)),
        Span::styled("n", Style::default().fg(Color::Cyan)),
        Span::styled(" new  ", Style::default().fg(Color::DarkGray)),
        Span::styled("c", Style::default().fg(Color::Cyan)),
        Span::styled(" library  ", Style::default().fg(Color::DarkGray)),
        Span::styled("q", Style::default().fg(Color::Cyan)),
        Span::styled(" quit", Style::default().fg(Color::DarkGray)),
    ]);

    let bar = Paragraph::new(Line::from(spans)).block(
        Block::default()
            .borders(Borders::TOP)
            .border_style(Style::default().fg(Color::DarkGray)),
    );
    frame.render_widget(bar, area);
}

fn render_prompt_modal(frame: &mut Frame, area: Rect, state: &UiState<'_>) {
    let popup_w = area.width.saturating_sub(8).clamp(36, 68);
    let popup_h = 6;
    let x = area.x + (area.width.saturating_sub(popup_w)) / 2;
    let y = area.y + (area.height.saturating_sub(popup_h)) / 2;
    let rect = Rect::new(x, y, popup_w, popup_h);

    frame.render_widget(Clear, rect);

    let (title, hint) = match state.input_mode {
        InputMode::Search => ("Search", "Enter to filter · Esc to clear"),
        InputMode::NewSkillName => ("New skill slug", "Lowercase [a-z0-9-] · Enter for description"),
        InputMode::NewSkillDesc => (
            &*format!("Description · {}", state.draft_slug),
            "Enter to create in library · Esc to cancel",
        ),
        InputMode::SetCollectionPath => (
            "Library folder",
            "Enter path (supports ~/) · saves to ~/.config/skillforge/config.toml",
        ),
        InputMode::Normal => ("", ""),
    };

    let content = vec![
        Line::from(Span::styled(
            title,
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            format!("▸ {}_", state.input_buffer),
            Style::default().fg(Color::White),
        )),
        Line::from(Span::styled(hint, Style::default().fg(Color::DarkGray))),
    ];

    let widget = Paragraph::new(content).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Cyan))
            .padding(Padding::new(2, 2, 0, 0)),
    );
    frame.render_widget(widget, rect);
}