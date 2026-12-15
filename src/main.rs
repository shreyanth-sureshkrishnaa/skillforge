mod config;
mod skill;
mod transfer;
mod ui;

use config::{AppConfig, compact_path, expand_tilde};
use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::widgets::ListState;
use skill::{SkillEntry, scan_skills};
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;
use transfer::{Direction, create_skill_scaffold, remove_from_global, transfer_skill};
use ui::{ActivePane, InputMode, OnboardingState, UiState, render_onboarding, render_ui};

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

                let mut cfg = AppConfig::default();
                cfg.collection_dir = chosen_path;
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
    search_query: String,
    input_mode: InputMode,
    input_buffer: String,
    draft_slug: String,
    status_message: String,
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
            search_query: String::new(),
            input_mode: InputMode::Normal,
            input_buffer: String::new(),
            draft_slug: String::new(),
            status_message: String::new(),
        };
        app.refresh_skills();
        app
    }

    fn refresh_skills(&mut self) {
        self.skills = scan_skills(
            &self.config.collection_dir,
            &self.config.global_skills_dir,
            &self.selected_ids,
        );
        let lib_len = self.library_indices().len();
        clamp_list_selection(&mut self.library_list_state, lib_len);

        let glob_len = self.global_indices().len();
        clamp_list_selection(&mut self.global_list_state, glob_len);
    }

    fn matches_search(&self, s: &SkillEntry) -> bool {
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
            .filter(|(_, s)| s.in_collection && self.matches_search(s))
            .map(|(i, _)| i)
            .collect()
    }

    fn global_indices(&self) -> Vec<usize> {
        self.skills
            .iter()
            .enumerate()
            .filter(|(_, s)| s.in_global && self.matches_search(s))
            .map(|(i, _)| i)
            .collect()
    }

    fn move_selection(&mut self, delta: isize) {
        let (len, state) = match self.active_pane {
            ActivePane::Library => (self.library_indices().len(), &mut self.library_list_state),
            ActivePane::Global => (self.global_indices().len(), &mut self.global_list_state),
        };
        if len == 0 {
            state.select(None);
            return;
        }
        let current = state.selected().unwrap_or(0) as isize;
        let next = (current + delta).clamp(0, (len - 1) as isize) as usize;
        state.select(Some(next));
    }

    fn focused_skill_id(&self) -> Option<String> {
        match self.active_pane {
            ActivePane::Library => {
                let indices = self.library_indices();
                self.library_list_state
                    .selected()
                    .and_then(|idx| indices.get(idx))
                    .map(|&i| self.skills[i].id.clone())
            }
            ActivePane::Global => {
                let indices = self.global_indices();
                self.global_list_state
                    .selected()
                    .and_then(|idx| indices.get(idx))
                    .map(|&i| self.skills[i].id.clone())
            }
        }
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

    fn target_ids(&self) -> Vec<String> {
        if !self.selected_ids.is_empty() {
            return self.selected_ids.iter().cloned().collect();
        }
        self.focused_skill_id().into_iter().collect()
    }

    fn run_transfer(&mut self, dir: Direction) {
        let ids = self.target_ids();
        if ids.is_empty() {
            self.status_message = "nothing selected".to_string();
            return;
        }

        let mut ok_count = 0;
        let mut last_err = None;
        for id in &ids {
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
            self.status_message = format!("err: {err}");
        } else {
            let verb = match dir {
                Direction::DeployToGlobal => "deployed → global",
                Direction::PullToCollection => "pulled → library",
            };
            self.status_message = format!("{verb} ({ok_count})");
        }
    }

    fn run_remove_global(&mut self) {
        let ids = self.target_ids();
        if ids.is_empty() {
            return;
        }

        let mut ok_count = 0;
        let mut last_err = None;
        for id in &ids {
            match remove_from_global(id, &self.config.global_skills_dir) {
                Ok(()) => ok_count += 1,
                Err(e) => last_err = Some(e),
            }
        }

        self.selected_ids.clear();
        self.refresh_skills();

        if let Some(err) = last_err {
            self.status_message = format!("err: {err}");
        } else {
            self.status_message = format!("removed from global ({ok_count})");
        }
    }

    fn handle_key(&mut self, code: KeyCode) -> bool {
        match self.input_mode {
            InputMode::Normal => match code {
                KeyCode::Char('q') => return true,
                KeyCode::Tab | KeyCode::Left | KeyCode::Right | KeyCode::Char('h') | KeyCode::Char('l') => {
                    self.active_pane = match self.active_pane {
                        ActivePane::Library => ActivePane::Global,
                        ActivePane::Global => ActivePane::Library,
                    };
                }
                KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
                KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
                KeyCode::Char(' ') => self.toggle_mark_current(),
                KeyCode::Enter => match self.active_pane {
                    ActivePane::Library => self.run_transfer(Direction::DeployToGlobal),
                    ActivePane::Global => self.run_transfer(Direction::PullToCollection),
                },
                KeyCode::Char('d') => self.run_transfer(Direction::DeployToGlobal),
                KeyCode::Char('p') => self.run_transfer(Direction::PullToCollection),
                KeyCode::Char('x') if self.active_pane == ActivePane::Global => {
                    self.run_remove_global();
                }
                KeyCode::Char('m') => {
                    self.config.transfer_mode = self.config.transfer_mode.toggle();
                    if let Err(e) = self.config.save() {
                        self.status_message = e;
                    } else {
                        self.status_message.clear();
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
                    self.status_message = "refreshed".to_string();
                }
                _ => {}
            },
            InputMode::Search => match code {
                KeyCode::Esc => {
                    self.search_query.clear();
                    self.input_buffer.clear();
                    self.input_mode = InputMode::Normal;
                    self.refresh_skills();
                }
                KeyCode::Enter => {
                    self.search_query = self.input_buffer.trim().to_string();
                    self.input_buffer.clear();
                    self.input_mode = InputMode::Normal;
                    self.refresh_skills();
                }
                KeyCode::Backspace => {
                    self.input_buffer.pop();
                }
                KeyCode::Char(c) => {
                    self.input_buffer.push(c);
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
                            self.status_message = format!("created {slug}");
                        }
                        Err(e) => {
                            self.status_message = e;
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
                            self.status_message = format!("err: {e}");
                        } else {
                            self.config.collection_dir = expanded;
                            if let Err(e) = self.config.save() {
                                self.status_message = e;
                            } else {
                                self.refresh_skills();
                                self.status_message = "library updated".to_string();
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let existing_cfg = AppConfig::load_existing().map_err(std::io::Error::other)?;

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
        app.status_message = "ready".to_string();

        loop {
            {
                let lib_idx = app.library_indices();
                let glob_idx = app.global_indices();
                let library_skills: Vec<&SkillEntry> =
                    lib_idx.iter().map(|&i| &app.skills[i]).collect();
                let global_skills: Vec<&SkillEntry> =
                    glob_idx.iter().map(|&i| &app.skills[i]).collect();

                let mut ui_state = UiState {
                    config: &app.config,
                    active_pane: app.active_pane,
                    library_skills,
                    global_skills,
                    library_list_state: &mut app.library_list_state,
                    global_list_state: &mut app.global_list_state,
                    search_query: &app.search_query,
                    input_mode: app.input_mode,
                    input_buffer: &app.input_buffer,
                    draft_slug: &app.draft_slug,
                    status_message: &app.status_message,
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