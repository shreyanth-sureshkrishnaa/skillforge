mod config;
mod skill;
mod transfer;
mod ui;

use config::{AppConfig, compact_path, expand_tilde};
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode};
use ratatui::widgets::ListState;
use skill::{SkillEntry, SyncState, scan_skills};
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use transfer::{Direction, create_skill_scaffold, remove_from_global, transfer_skill};
use ui::{
    ActivePane, ConfirmAction, FilterMode, InputMode, OnboardingState, StatusKind, SyncStats,
    UiState, render_onboarding, render_ui,
};

struct OnboardingApp {
    candidates: Vec<(PathBuf, usize)>,
    selected_idx: usize,
    custom_input: String,
    typing_custom: bool,
    error_msg: String,
}

impl OnboardingApp {
    fn new() -> Self {
        Self {
            candidates: AppConfig::discover_candidate_libraries(),
            selected_idx: 0,
            custom_input: String::new(),
            typing_custom: false,
            error_msg: String::new(),
        }
    }

    fn handle_key(&mut self, code: KeyCode) -> Option<Result<AppConfig, ()>> {
        match code {
            KeyCode::Esc => return Some(Err(())),
            KeyCode::Tab => {
                self.typing_custom = !self.typing_custom;
                self.error_msg.clear();
            }
            KeyCode::Char('/') if !self.typing_custom => {
                self.typing_custom = true;
                self.error_msg.clear();
            }
            KeyCode::Up | KeyCode::Char('k') if !self.typing_custom => {
                if self.selected_idx > 0 {
                    self.selected_idx -= 1;
                }
            }
            KeyCode::Down | KeyCode::Char('j') if !self.typing_custom => {
                if self.selected_idx + 1 < self.candidates.len() {
                    self.selected_idx += 1;
                }
            }
            KeyCode::Backspace if self.typing_custom => {
                self.custom_input.pop();
            }
            KeyCode::Char(c) if self.typing_custom => {
                self.custom_input.push(c);
            }
            KeyCode::Enter => {
                let chosen_path = if self.typing_custom {
                    if self.custom_input.trim().is_empty() {
                        self.error_msg = "Enter a valid directory path.".to_string();
                        return None;
                    }
                    expand_tilde(&self.custom_input)
                } else if let Some((path, _)) = self.candidates.get(self.selected_idx) {
                    path.clone()
                } else {
                    self.error_msg = "Select or enter a directory.".to_string();
                    return None;
                };

                if let Err(e) = fs::create_dir_all(&chosen_path) {
                    self.error_msg = format!("Cannot create directory: {e}");
                    return None;
                }

                let cfg = AppConfig {
                    collection_dir: chosen_path,
                    ..AppConfig::default()
                };
                if let Err(e) = cfg.save() {
                    self.error_msg = e;
                    return None;
                }
                return Some(Ok(cfg));
            }
            _ => {}
        }
        None
    }
}

struct App {
    config: AppConfig,
    skills: Vec<SkillEntry>,
    selected_ids: BTreeSet<String>,
    active_pane: ActivePane,
    library_list_state: ListState,
    global_list_state: ListState,
    inspector_scroll: u16,
    filter_mode: FilterMode,
    search_query: String,
    input_mode: InputMode,
    input_buffer: String,
    draft_slug: String,
    status_message: String,
    status_kind: StatusKind,
    confirm_action: Option<ConfirmAction>,
    pending_editor_path: Option<PathBuf>,
}

impl App {
    fn from_config(config: AppConfig) -> Self {
        let mut app = Self {
            config,
            skills: Vec::new(),
            selected_ids: BTreeSet::new(),
            active_pane: ActivePane::Library,
            library_list_state: ListState::default(),
            global_list_state: ListState::default(),
            inspector_scroll: 0,
            filter_mode: FilterMode::All,
            search_query: String::new(),
            input_mode: InputMode::Normal,
            input_buffer: String::new(),
            draft_slug: String::new(),
            status_message: "ready".to_string(),
            status_kind: StatusKind::Info,
            confirm_action: None,
            pending_editor_path: None,
        };
        app.refresh_skills();
        app
    }

    fn set_status(&mut self, msg: impl Into<String>, kind: StatusKind) {
        self.status_message = msg.into();
        self.status_kind = kind;
    }

    fn refresh_skills(&mut self) {
        self.skills = scan_skills(
            &self.config.collection_dir,
            &self.config.global_skills_dir,
            &self.selected_ids,
        );
        self.clamp_selections();
    }

    fn clamp_selections(&mut self) {
        let lib_len = self.library_indices().len();
        clamp_list_selection(&mut self.library_list_state, lib_len);

        let glob_len = self.global_indices().len();
        clamp_list_selection(&mut self.global_list_state, glob_len);
    }

    fn sync_stats(&self) -> SyncStats {
        let mut stats = SyncStats {
            synced: 0,
            modified: 0,
            library_only: 0,
            global_only: 0,
        };
        for s in &self.skills {
            match s.sync_state {
                SyncState::Synced => stats.synced += 1,
                SyncState::Modified => stats.modified += 1,
                SyncState::CollectionOnly => stats.library_only += 1,
                SyncState::GlobalOnly => stats.global_only += 1,
            }
        }
        stats
    }

    fn matches_filters(&self, s: &SkillEntry) -> bool {
        let filter_ok = match self.filter_mode {
            FilterMode::All => true,
            FilterMode::Modified => s.sync_state == SyncState::Modified,
            FilterMode::Unsynced => s.sync_state != SyncState::Synced,
            FilterMode::Warnings => !s.warnings.is_empty(),
        };
        if !filter_ok {
            return false;
        }
        if self.search_query.is_empty() {
            return true;
        }
        let q = self.search_query.to_lowercase();
        s.id.to_lowercase().contains(&q) || s.description.to_lowercase().contains(&q)
    }

    fn library_indices(&self) -> Vec<usize> {
        self.skills
            .iter()
            .enumerate()
            .filter(|(_, s)| s.in_collection && self.matches_filters(s))
            .map(|(i, _)| i)
            .collect()
    }

    fn global_indices(&self) -> Vec<usize> {
        self.skills
            .iter()
            .enumerate()
            .filter(|(_, s)| s.in_global && self.matches_filters(s))
            .map(|(i, _)| i)
            .collect()
    }

    fn move_selection(&mut self, delta: isize) {
        if self.active_pane == ActivePane::Inspector {
            if delta > 0 {
                self.inspector_scroll = self.inspector_scroll.saturating_add(delta as u16);
            } else {
                self.inspector_scroll = self.inspector_scroll.saturating_sub((-delta) as u16);
            }
            return;
        }

        let (len, state) = match self.active_pane {
            ActivePane::Library => (self.library_indices().len(), &mut self.library_list_state),
            ActivePane::Global => (self.global_indices().len(), &mut self.global_list_state),
            ActivePane::Inspector => unreachable!(),
        };
        if len == 0 {
            state.select(None);
            return;
        }
        let current = state.selected().unwrap_or(0) as isize;
        let next = (current + delta).clamp(0, (len - 1) as isize) as usize;
        if next != current as usize {
            self.inspector_scroll = 0;
        }
        state.select(Some(next));
    }

    fn scroll_inspector(&mut self, delta: isize) {
        if delta > 0 {
            self.inspector_scroll = self.inspector_scroll.saturating_add(delta as u16);
        } else {
            self.inspector_scroll = self.inspector_scroll.saturating_sub((-delta) as u16);
        }
    }

    fn focused_skill(&self) -> Option<&SkillEntry> {
        match self.active_pane {
            ActivePane::Library => {
                let indices = self.library_indices();
                self.library_list_state
                    .selected()
                    .and_then(|idx| indices.get(idx))
                    .map(|&i| &self.skills[i])
            }
            ActivePane::Global => {
                let indices = self.global_indices();
                self.global_list_state
                    .selected()
                    .and_then(|idx| indices.get(idx))
                    .map(|&i| &self.skills[i])
            }
            ActivePane::Inspector => {
                let lib_indices = self.library_indices();
                self.library_list_state
                    .selected()
                    .and_then(|idx| lib_indices.get(idx))
                    .map(|&i| &self.skills[i])
                    .or_else(|| {
                        let glob_indices = self.global_indices();
                        self.global_list_state
                            .selected()
                            .and_then(|idx| glob_indices.get(idx))
                            .map(|&i| &self.skills[i])
                    })
            }
        }
    }

    fn focused_skill_id(&self) -> Option<String> {
        self.focused_skill().map(|s| s.id.clone())
    }

    fn toggle_mark_current(&mut self) {
        if let Some(id) = self.focused_skill_id() {
            if self.selected_ids.contains(&id) {
                self.selected_ids.remove(&id);
            } else {
                self.selected_ids.insert(id);
            }
            self.refresh_skills();
        }
    }

    fn toggle_mark_all_in_pane(&mut self) {
        let indices = match self.active_pane {
            ActivePane::Library => self.library_indices(),
            ActivePane::Global => self.global_indices(),
            ActivePane::Inspector => return,
        };
        if indices.is_empty() {
            return;
        }
        let ids: Vec<String> = indices.iter().map(|&i| self.skills[i].id.clone()).collect();
        let all_marked = ids.iter().all(|id| self.selected_ids.contains(id));
        if all_marked {
            for id in &ids {
                self.selected_ids.remove(id);
            }
        } else {
            for id in ids {
                self.selected_ids.insert(id);
            }
        }
        self.refresh_skills();
    }

    fn target_ids(&self) -> Vec<String> {
        if !self.selected_ids.is_empty() {
            return self.selected_ids.iter().cloned().collect();
        }
        self.focused_skill_id().into_iter().collect()
    }

    fn request_transfer(&mut self, dir: Direction) {
        let ids = self.target_ids();
        if ids.is_empty() {
            self.set_status("nothing selected", StatusKind::Warning);
            return;
        }

        let has_modified = ids.iter().any(|id| {
            self.skills
                .iter()
                .find(|s| &s.id == id)
                .is_some_and(|s| s.sync_state == SyncState::Modified)
        });

        if has_modified {
            self.confirm_action = Some(ConfirmAction::OverwriteModified { dir, ids });
            self.input_mode = InputMode::Confirm;
        } else {
            self.execute_transfer(dir, &ids);
        }
    }

    fn execute_transfer(&mut self, dir: Direction, ids: &[String]) {
        let mut ok_count = 0;
        let mut last_err = None;
        for id in ids {
            match transfer_skill(
                id,
                &self.config.collection_dir,
                &self.config.global_skills_dir,
                dir,
                self.config.transfer_mode,
            ) {
                Ok(_) => ok_count += 1,
                Err(e) => last_err = Some(e),
            }
        }

        self.selected_ids.clear();
        self.refresh_skills();

        if let Some(err) = last_err {
            self.set_status(format!("err: {err}"), StatusKind::Error);
        } else {
            let verb = match dir {
                Direction::DeployToGlobal => "deployed → global",
                Direction::PullToCollection => "pulled → library",
            };
            self.set_status(format!("{verb} ({ok_count})"), StatusKind::Success);
        }
    }

    fn request_remove_global(&mut self) {
        let ids = self.target_ids();
        if ids.is_empty() {
            self.set_status("nothing selected", StatusKind::Warning);
            return;
        }
        self.confirm_action = Some(ConfirmAction::RemoveGlobal(ids));
        self.input_mode = InputMode::Confirm;
    }

    fn execute_remove_global(&mut self, ids: &[String]) {
        let mut ok_count = 0;
        let mut last_err = None;
        for id in ids {
            match remove_from_global(id, &self.config.global_skills_dir) {
                Ok(()) => ok_count += 1,
                Err(e) => last_err = Some(e),
            }
        }

        self.selected_ids.clear();
        self.refresh_skills();

        if let Some(err) = last_err {
            self.set_status(format!("err: {err}"), StatusKind::Error);
        } else {
            self.set_status(format!("removed from global ({ok_count})"), StatusKind::Success);
        }
    }

    fn cycle_pane(&mut self, forward: bool) {
        self.active_pane = match (self.active_pane, forward) {
            (ActivePane::Library, true) => ActivePane::Global,
            (ActivePane::Global, true) => ActivePane::Inspector,
            (ActivePane::Inspector, true) => ActivePane::Library,
            (ActivePane::Library, false) => ActivePane::Inspector,
            (ActivePane::Global, false) => ActivePane::Library,
            (ActivePane::Inspector, false) => ActivePane::Global,
        };
        if self.active_pane != ActivePane::Inspector {
            self.inspector_scroll = 0;
        }
    }

    fn handle_key(&mut self, code: KeyCode) -> bool {
        match self.input_mode {
            InputMode::Normal => match code {
                KeyCode::Char('q') => return true,
                KeyCode::Esc => {
                    if !self.selected_ids.is_empty() {
                        self.selected_ids.clear();
                        self.refresh_skills();
                        self.set_status("cleared selection", StatusKind::Info);
                    } else if !self.search_query.is_empty() {
                        self.search_query.clear();
                        self.clamp_selections();
                        self.set_status("cleared search", StatusKind::Info);
                    } else if self.filter_mode != FilterMode::All {
                        self.filter_mode = FilterMode::All;
                        self.clamp_selections();
                        self.set_status("filter: all", StatusKind::Info);
                    }
                }
                KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') => self.cycle_pane(true),
                KeyCode::BackTab | KeyCode::Left | KeyCode::Char('h') => self.cycle_pane(false),
                KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
                KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
                KeyCode::Char('J') | KeyCode::PageDown => self.scroll_inspector(6),
                KeyCode::Char('K') | KeyCode::PageUp => self.scroll_inspector(-6),
                KeyCode::Char(' ') => self.toggle_mark_current(),
                KeyCode::Char('a') => self.toggle_mark_all_in_pane(),
                KeyCode::Enter => match self.active_pane {
                    ActivePane::Library => self.request_transfer(Direction::DeployToGlobal),
                    ActivePane::Global => self.request_transfer(Direction::PullToCollection),
                    ActivePane::Inspector => {}
                },
                KeyCode::Char('d') => self.request_transfer(Direction::DeployToGlobal),
                KeyCode::Char('p') => self.request_transfer(Direction::PullToCollection),
                KeyCode::Char('x') if self.active_pane == ActivePane::Global => {
                    self.request_remove_global();
                }
                KeyCode::Char('e') => {
                    if let Some(sk) = self.focused_skill() {
                        let dir = match self.active_pane {
                            ActivePane::Global => sk.global_path.as_ref().or(sk.collection_path.as_ref()),
                            ActivePane::Library | ActivePane::Inspector => {
                                sk.collection_path.as_ref().or(sk.global_path.as_ref())
                            }
                        };
                        if let Some(d) = dir {
                            self.pending_editor_path = Some(d.join("SKILL.md"));
                        }
                    } else {
                        self.set_status("no skill selected", StatusKind::Warning);
                    }
                }
                KeyCode::Char('f') => {
                    self.filter_mode = self.filter_mode.next();
                    self.inspector_scroll = 0;
                    self.clamp_selections();
                    self.set_status(
                        format!("filter: {}", self.filter_mode.label()),
                        StatusKind::Info,
                    );
                }
                KeyCode::Char('m') => {
                    self.config.transfer_mode = self.config.transfer_mode.toggle();
                    if let Err(e) = self.config.save() {
                        self.set_status(e, StatusKind::Error);
                    } else {
                        self.set_status(
                            format!("mode → {}", self.config.transfer_mode.label()),
                            StatusKind::Info,
                        );
                    }
                }
                KeyCode::Char('/') => {
                    self.input_mode = InputMode::Search;
                    self.input_buffer = self.search_query.clone();
                }
                KeyCode::Char('n') => {
                    self.input_mode = InputMode::NewSkillName;
                    self.input_buffer.clear();
                    self.draft_slug.clear();
                }
                KeyCode::Char('c') => {
                    self.input_mode = InputMode::SetCollectionPath;
                    self.input_buffer = compact_path(&self.config.collection_dir);
                }
                KeyCode::Char('r') => {
                    self.refresh_skills();
                    self.set_status("refreshed", StatusKind::Info);
                }
                KeyCode::Char('?') => {
                    self.input_mode = InputMode::Help;
                }
                _ => {}
            },
            InputMode::Search => match code {
                KeyCode::Esc => {
                    self.search_query.clear();
                    self.input_buffer.clear();
                    self.input_mode = InputMode::Normal;
                    self.clamp_selections();
                    self.set_status("search cleared", StatusKind::Info);
                }
                KeyCode::Enter => {
                    self.search_query = self.input_buffer.trim().to_string();
                    self.input_buffer.clear();
                    self.input_mode = InputMode::Normal;
                    self.clamp_selections();
                }
                KeyCode::Backspace => {
                    self.input_buffer.pop();
                    self.search_query = self.input_buffer.trim().to_string();
                    self.clamp_selections();
                }
                KeyCode::Char(c) => {
                    self.input_buffer.push(c);
                    self.search_query = self.input_buffer.trim().to_string();
                    self.clamp_selections();
                }
                _ => {}
            },
            InputMode::NewSkillName => match code {
                KeyCode::Esc => {
                    self.input_buffer.clear();
                    self.input_mode = InputMode::Normal;
                }
                KeyCode::Enter => {
                    self.draft_slug = self.input_buffer.trim().to_string();
                    self.input_buffer.clear();
                    self.input_mode = InputMode::NewSkillDesc;
                }
                KeyCode::Backspace => {
                    self.input_buffer.pop();
                }
                KeyCode::Char(c) => {
                    self.input_buffer.push(c);
                }
                _ => {}
            },
            InputMode::NewSkillDesc => match code {
                KeyCode::Esc => {
                    self.input_buffer.clear();
                    self.draft_slug.clear();
                    self.input_mode = InputMode::Normal;
                }
                KeyCode::Enter => {
                    let desc = self.input_buffer.clone();
                    let slug = self.draft_slug.clone();
                    self.input_buffer.clear();
                    self.draft_slug.clear();
                    self.input_mode = InputMode::Normal;

                    match create_skill_scaffold(&self.config.collection_dir, &slug, &desc) {
                        Ok(_) => {
                            self.refresh_skills();
                            self.set_status(format!("created {slug}"), StatusKind::Success);
                        }
                        Err(e) => {
                            self.set_status(e, StatusKind::Error);
                        }
                    }
                }
                KeyCode::Backspace => {
                    self.input_buffer.pop();
                }
                KeyCode::Char(c) => {
                    self.input_buffer.push(c);
                }
                _ => {}
            },
            InputMode::SetCollectionPath => match code {
                KeyCode::Esc => {
                    self.input_buffer.clear();
                    self.input_mode = InputMode::Normal;
                }
                KeyCode::Enter => {
                    if !self.input_buffer.trim().is_empty() {
                        let expanded = expand_tilde(&self.input_buffer);
                        if let Err(e) = fs::create_dir_all(&expanded) {
                            self.set_status(format!("err: {e}"), StatusKind::Error);
                        } else {
                            self.config.collection_dir = expanded;
                            if let Err(e) = self.config.save() {
                                self.set_status(e, StatusKind::Error);
                            } else {
                                self.refresh_skills();
                                self.set_status("library updated", StatusKind::Success);
                            }
                        }
                    }
                    self.input_buffer.clear();
                    self.input_mode = InputMode::Normal;
                }
                KeyCode::Backspace => {
                    self.input_buffer.pop();
                }
                KeyCode::Char(c) => {
                    self.input_buffer.push(c);
                }
                _ => {}
            },
            InputMode::Confirm => match code {
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                    let action = self.confirm_action.take();
                    self.input_mode = InputMode::Normal;
                    if let Some(act) = action {
                        match act {
                            ConfirmAction::RemoveGlobal(ids) => self.execute_remove_global(&ids),
                            ConfirmAction::OverwriteModified { dir, ids } => {
                                self.execute_transfer(dir, &ids)
                            }
                        }
                    }
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    self.confirm_action = None;
                    self.input_mode = InputMode::Normal;
                    self.set_status("cancelled", StatusKind::Info);
                }
                _ => {}
            },
            InputMode::Help => match code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('?') | KeyCode::Char('q') => {
                    self.input_mode = InputMode::Normal;
                }
                _ => {}
            },
        }
        false
    }
}

fn clamp_list_selection(state: &mut ListState, len: usize) {
    if len == 0 {
        state.select(None);
    } else if let Some(idx) = state.selected() {
        if idx >= len {
            state.select(Some(len - 1));
        }
    } else {
        state.select(Some(0));
    }
}

fn open_in_editor(path: &PathBuf) -> Result<(), String> {
    let editor = std::env::var("VISUAL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("EDITOR").ok().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| "vi".to_string());

    let status = Command::new(&editor)
        .arg(path)
        .status()
        .map_err(|e| format!("Failed launching '{editor}': {e}"))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!("Editor exited with status {status}"))
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let existing_cfg = AppConfig::load_existing().map_err(io::Error::other)?;

    ratatui::run(|terminal| {
        let config = match existing_cfg {
            Some(cfg) => cfg,
            None => {
                let mut onboarding = OnboardingApp::new();
                loop {
                    let state = OnboardingState {
                        candidates: &onboarding.candidates,
                        selected_idx: onboarding.selected_idx,
                        custom_input: &onboarding.custom_input,
                        typing_custom: onboarding.typing_custom,
                        error_msg: &onboarding.error_msg,
                    };
                    terminal.draw(|frame| render_onboarding(frame, &state))?;

                    if event::poll(Duration::from_millis(120))?
                        && let Event::Key(key) = event::read()?
                        && key.kind == KeyEventKind::Press
                        && let Some(outcome) = onboarding.handle_key(key.code)
                    {
                        match outcome {
                            Ok(cfg) => break cfg,
                            Err(()) => return Ok(()),
                        }
                    }
                }
            }
        };

        let mut app = App::from_config(config);

        loop {
            if let Some(editor_path) = app.pending_editor_path.take() {
                disable_raw_mode()?;
                execute!(io::stdout(), LeaveAlternateScreen)?;
                let edit_res = open_in_editor(&editor_path);
                execute!(io::stdout(), EnterAlternateScreen)?;
                enable_raw_mode()?;
                terminal.clear()?;

                app.refresh_skills();
                match edit_res {
                    Ok(()) => app.set_status("edited SKILL.md", StatusKind::Success),
                    Err(e) => app.set_status(e, StatusKind::Error),
                }
            }

            {
                let lib_idx = app.library_indices();
                let glob_idx = app.global_indices();
                let library_skills: Vec<&SkillEntry> =
                    lib_idx.iter().map(|&i| &app.skills[i]).collect();
                let global_skills: Vec<&SkillEntry> =
                    glob_idx.iter().map(|&i| &app.skills[i]).collect();
                let stats = app.sync_stats();

                let mut ui_state = UiState {
                    config: &app.config,
                    active_pane: app.active_pane,
                    library_skills,
                    global_skills,
                    library_list_state: &mut app.library_list_state,
                    global_list_state: &mut app.global_list_state,
                    inspector_scroll: app.inspector_scroll,
                    selected_count: app.selected_ids.len(),
                    stats,
                    filter_mode: app.filter_mode,
                    search_query: &app.search_query,
                    input_mode: app.input_mode,
                    input_buffer: &app.input_buffer,
                    draft_slug: &app.draft_slug,
                    status_message: &app.status_message,
                    status_kind: app.status_kind,
                    confirm_action: app.confirm_action.as_ref(),
                };
                terminal.draw(|frame| render_ui(frame, &mut ui_state))?;
            }

            if event::poll(Duration::from_millis(120))?
                && let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
                && app.handle_key(key.code)
            {
                break;
            }
        }
        Ok(())
    })
}
