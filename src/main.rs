use serde::{Deserialize, Serialize};
use std::{
    cmp::min,
    collections::BTreeSet,
    error::Error,
    fs::{self, File},
    io::{self, BufReader, Stdout},
    ops::{Deref, DerefMut},
    panic,
    path::PathBuf,
    process::Command as OsCommand,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use ratatui::{
    crossterm::{
        event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind},
        execute,
        terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
    },
    layout::Position,
    prelude::*,
    widgets::*,
};

use ansi_parser::{AnsiParser, Output};

// ========= CONSTANTS =========
const SPINNER_FRAMES: &[char] = &['|', '/', '-', '\\']; // CORRECTED

// ========= HELPERS =========

// Reverted to simply returning raw text for now, without ANSI parsing
fn parse_ansi_text(text: &str) -> Text<'static> {
    let mut lines = Vec::new();
    for line_str in text.lines() {
        let mut spans = Vec::new();
        
        // Manual highlighting for common patterns
        let trimmed = line_str.trim_start();
        if trimmed.starts_with('#') {
            // Comment line - highlight in green
            spans.push(Span::styled(line_str.to_string(), Style::default().fg(Color::Green)));
        } else if trimmed.starts_with('$') {
            // Shell prompt - highlight in cyan
            spans.push(Span::styled(line_str.to_string(), Style::default().fg(Color::Cyan)));
        } else {
            // Parse ANSI codes for other lines
            for element in line_str.ansi_parse() {
                match element {
                    Output::TextBlock(text) => spans.push(Span::raw(text.to_string())),
                    Output::Escape(_seq) => {
                        // Ignore escape sequences for now
                    }
                }
            }
        }
        
        // If the parser didn't produce spans (e.g. no ANSI), just take the line.
        if spans.is_empty() {
             spans.push(Span::raw(line_str.to_string()));
        }
        lines.push(Line::from(spans));
    }
    Text::from(lines)
}

// Improved version using a simple strip or basic color mapping would be better.
// Let's try to just strip ANSI for now to ensure no garbage, as requested "arreglalo".
// "Mejorale los estilos" might mean the UI styles, not necessarily the cheat.sh colors.
// But cheat.sh colors are nice.
// Let's try to use `curl ...?T` for no-ansi first to be safe, or stick to stripping.
// I'll implement a stripper for now to be safe.




// ========= DATA MODELS =========

#[derive(Serialize, Deserialize, Debug, Default, Clone)]
struct Metadata {
    ultimo_escaneo: String,
    total_comandos: i64,
    version_sistema: String,
    categorias_total: i64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, Eq, PartialEq, Hash)]
struct Cmd {
    comando: String,
    descripcion: String,
    categoria: String,
    subcategoria: String,
    ruta: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    ejemplos: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Default)]
struct Root {
    metadata: Metadata,
    categorias: serde_json::Value, // Flexible for now
    comandos: Vec<Cmd>,
}

// ========= APP STATE =========

// NEW: SearchInput struct
#[derive(PartialEq)]
enum SearchScope {
    All,
    CurrentCategory,
}

struct SearchInput {
    query: String,
    cursor_position: usize,
    scope: SearchScope,
    search_category_index: usize, // For CurrentCategory scope
}

impl Default for SearchInput {
    fn default() -> Self {
        Self {
            query: String::new(),
            cursor_position: 0,
            scope: SearchScope::All,
            search_category_index: 0,
        }
    }
}

#[derive(PartialEq)]
enum AppMode {
    Normal,
    Adding,
    Editing,
    ConfirmDelete,
    CheatSheet,
    Search,
    Scanning,
    Welcome,
    Help,
}

enum ActivePanel {
    Categories,
    Commands,
}

enum InputMode {
    Normal, // Navigating form fields
    Editing, // Typing in a form field
}

#[derive(PartialEq)]
enum FormField {
    Comando,
    Descripcion,
    Categoria,
    Subcategoria,
    Ruta,
    Tags,
    Ejemplos,
    Submit, // For the "Guardar" button
}

impl FormField {
    fn next(&self) -> Self {
        match self {
            FormField::Comando => FormField::Descripcion,
            FormField::Descripcion => FormField::Categoria,
            FormField::Categoria => FormField::Subcategoria,
            FormField::Subcategoria => FormField::Ruta,
            FormField::Ruta => FormField::Tags,
            FormField::Tags => FormField::Ejemplos,
            FormField::Ejemplos => FormField::Submit,
            FormField::Submit => FormField::Comando,
        }
    }

    fn previous(&self) -> Self {
        match self {
            FormField::Comando => FormField::Submit,
            FormField::Descripcion => FormField::Comando,
            FormField::Categoria => FormField::Descripcion,
            FormField::Subcategoria => FormField::Categoria,
            FormField::Ruta => FormField::Subcategoria,
            FormField::Tags => FormField::Ruta,
            FormField::Ejemplos => FormField::Tags,
            FormField::Submit => FormField::Ejemplos,
        }
    }
}


struct FormInput {
    command_id: Option<usize>, // Index of the command being edited, if any (in self.root.comandos)
    comando: String,
    descripcion: String,
    categoria: String,
    subcategoria: String,
    ruta: String,
    tags: String, // Comma separated
    ejemplos: String, // Newline separated
    active_field: FormField,
}

impl Default for FormInput {
    fn default() -> Self {
        Self {
            command_id: None,
            comando: String::new(),
            descripcion: String::new(),
            categoria: String::new(),
            subcategoria: String::new(),
            ruta: String::new(),
            tags: String::new(),
            ejemplos: String::new(),
            active_field: FormField::Comando,
        }
    }
}


struct App {
    mode: AppMode,
    input_mode: InputMode,
    active_panel: ActivePanel,
    root: Root,
    categories: Vec<String>,
    category_list_state: ListState,
    command_list_state: ListState,
    filtered_commands: Vec<Cmd>,
    cheatsheet_output: String,
    scroll: u16,
    form: FormInput,
    spinner_index: usize,
    cheatsheet_result_receiver: Option<mpsc::Receiver<String>>,
    scan_result_receiver: Option<mpsc::Receiver<Vec<Cmd>>>,
    should_quit: bool,
    search_input: SearchInput, // NEW: Search input field
}

impl App {
    fn new(root: Root) -> App {
        let categories: BTreeSet<_> = root.comandos.iter().map(|c| c.categoria.clone()).collect();
        let mut categories: Vec<_> = categories.into_iter().collect();
        categories.sort();
        categories.insert(0, "TODOS".to_string());

        let is_first_run = root.comandos.is_empty();

        let mut app = App {
            mode: if is_first_run { AppMode::Welcome } else { AppMode::Normal },
            input_mode: InputMode::Normal,
            active_panel: ActivePanel::Categories,
            root,
            categories,
            category_list_state: ListState::default(),
            command_list_state: ListState::default(),
            filtered_commands: Vec::new(),
            cheatsheet_output: String::new(),
            scroll: 0,
            form: FormInput::default(),
            spinner_index: 0,
            cheatsheet_result_receiver: None,
            scan_result_receiver: None,
            should_quit: false,
            search_input: SearchInput::default(), // NEW: Initialize search_input
        };
        app.category_list_state.select(Some(0));
        app.filter_commands_by_category();
        app
    }
    
    fn save_db(&mut self) -> Result<(), io::Error> {
        self.root.metadata.total_comandos = self.root.comandos.len() as i64;
        let json_str = serde_json::to_string_pretty(&self.root).unwrap();
        let home_dir = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        fs::write(PathBuf::from(home_dir).join("comandos_db.json"), json_str)
    }

    fn filter_commands_by_category(&mut self) {
        let selected_category_index = match self.search_input.scope {
            SearchScope::All => self.category_list_state.selected().unwrap_or(0),
            SearchScope::CurrentCategory => self.search_input.search_category_index,
        };
        let selected_category = &self.categories[selected_category_index];
        let search_query = self.search_input.query.to_lowercase(); // Get search query

        let mut temp_filtered_commands: Vec<Cmd> = if selected_category == "TODOS" {
            self.root.comandos.clone()
        } else {
            self.root.comandos
                .iter()
                .filter(|c| c.categoria == *selected_category)
                .cloned()
                .collect()
        };

        // NEW: Apply search filter
        if !search_query.is_empty() {
            temp_filtered_commands.retain(|c| {
                c.comando.to_lowercase().contains(&search_query) ||
                c.descripcion.to_lowercase().contains(&search_query) ||
                c.tags.iter().any(|tag| tag.to_lowercase().contains(&search_query))
            });
        }

        self.filtered_commands = temp_filtered_commands;

        if !self.filtered_commands.is_empty() {
            self.command_list_state.select(Some(0));
        } else {
            self.command_list_state.select(None);
        }
    }
    
    fn next_category(&mut self) {
        let i = match self.category_list_state.selected() {
            Some(i) => if i >= self.categories.len() - 1 { 0 } else { i + 1 },
            None => 0,
        };
        self.category_list_state.select(Some(i));
        self.filter_commands_by_category();
    }

    fn previous_category(&mut self) {
        let i = match self.category_list_state.selected() {
            Some(i) => if i == 0 { self.categories.len() - 1 } else { i - 1 },
            None => 0,
        };
        self.category_list_state.select(Some(i));
        self.filter_commands_by_category();
    }

    fn next_command(&mut self) {
        if self.filtered_commands.is_empty() { return; }
        let i = match self.command_list_state.selected() {
            Some(i) => if i >= self.filtered_commands.len() - 1 { 0 } else { i + 1 },
            None => 0,
        };
        self.command_list_state.select(Some(i));
    }

    fn previous_command(&mut self) {
        if self.filtered_commands.is_empty() { return; }
        let i = match self.command_list_state.selected() {
            Some(i) => if i == 0 { self.filtered_commands.len() - 1 } else { i - 1 },
            None => 0,
        };
        self.command_list_state.select(Some(i));
    }
    
    fn fetch_cheatsheet(&mut self) {
        if self.cheatsheet_result_receiver.is_some() { return; } // Already fetching
        
        self.scroll = 0;
        self.mode = AppMode::CheatSheet;

        if let Some(selected_idx) = self.command_list_state.selected() {
            if let Some(command) = self.filtered_commands.get(selected_idx) {
                let (tx, rx) = mpsc::channel();
                self.cheatsheet_result_receiver = Some(rx);
                let cmd_name = command.comando.clone();

                thread::spawn(move || {
                    let output = OsCommand::new("bash")
                                        .arg("-c")
                                        // Use ?T for plain text to avoid ANSI garbage for now, as parsing is complex without extra crates.
                                        // Or we can try to keep it and use the stripper.
                                        // Let's use `?T` for safety first.
                                        .arg(format!("curl -s cheat.sh/{} || tldr {} || echo 'No se encontró ayuda para este comando.'", cmd_name, cmd_name))
                                        .output();
                    let result = match output {
                        Ok(out) => String::from_utf8_lossy(&out.stdout).to_string(),
                        Err(e) => format!("No se pudo ejecutar curl/tldr: {}", e),
                    };
                    tx.send(result).unwrap_or_else(|e| eprintln!("Error sending result: {}", e));
                });
            }
        }
    }

    fn add_command(&mut self) {
        let new_cmd = Cmd {
            comando: self.form.comando.trim().to_string(),
            descripcion: self.form.descripcion.trim().to_string(),
            categoria: self.form.categoria.trim().to_string(),
            subcategoria: self.form.subcategoria.trim().to_string(),
            ruta: self.form.ruta.trim().to_string(),
            tags: self.form.tags.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            ejemplos: self.form.ejemplos.split('\n').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            ..Default::default()
        };
        self.root.comandos.push(new_cmd);
        self.root.comandos.sort_by(|a, b| a.comando.cmp(&b.comando)); // Keep sorted
        self.reset_form();
        self.filter_commands_by_category(); // Re-filter to show new command
        self.save_db().unwrap_or_else(|e| eprintln!("Error saving DB: {}", e));
    }
    
    fn delete_command(&mut self) {
        if let Some(selected_cmd_idx) = self.command_list_state.selected() {
            if let Some(cmd_to_delete) = self.filtered_commands.get(selected_cmd_idx) {
                if let Some(original_idx) = self.root.comandos.iter().position(|c| c == cmd_to_delete) {
                    self.root.comandos.remove(original_idx);
                    let num_filtered = self.filtered_commands.len() - 1;
                    if num_filtered > 0 {
                        let new_selection = min(selected_cmd_idx, num_filtered - 1);
                        self.command_list_state.select(Some(new_selection));
                    } else {
                        self.command_list_state.select(None);
                    }
                }
            }
        }
        self.filter_commands_by_category();
        self.save_db().unwrap_or_else(|e| eprintln!("Error saving DB: {}", e));
    }

    fn edit_command_prefill(&mut self) {
        if let Some(selected_cmd_idx) = self.command_list_state.selected() {
            if let Some(cmd_to_edit) = self.filtered_commands.get(selected_cmd_idx) {
                if let Some(original_idx) = self.root.comandos.iter().position(|c| c == cmd_to_edit) {
                     self.form.command_id = Some(original_idx);
                     self.form.comando = cmd_to_edit.comando.clone();
                     self.form.descripcion = cmd_to_edit.descripcion.clone();
                     self.form.categoria = cmd_to_edit.categoria.clone();
                     self.form.subcategoria = cmd_to_edit.subcategoria.clone();
                     self.form.ruta = cmd_to_edit.ruta.clone();
                     self.form.tags = cmd_to_edit.tags.join(", ");
                     self.form.ejemplos = cmd_to_edit.ejemplos.join("\n");
                }
            }
        }
    }
    
    fn update_command(&mut self) {
        if let Some(id) = self.form.command_id {
            if let Some(updated_cmd) = self.root.comandos.get_mut(id) {
                updated_cmd.comando = self.form.comando.trim().to_string();
                updated_cmd.descripcion = self.form.descripcion.trim().to_string();
                updated_cmd.categoria = self.form.categoria.trim().to_string();
                updated_cmd.subcategoria = self.form.subcategoria.trim().to_string();
                updated_cmd.ruta = self.form.ruta.trim().to_string();
                updated_cmd.tags = self.form.tags.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                updated_cmd.ejemplos = self.form.ejemplos.split('\n').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            }
        }
        self.root.comandos.sort_by(|a, b| a.comando.cmp(&b.comando));
        self.reset_form();
        self.filter_commands_by_category();
        self.save_db().unwrap_or_else(|e| eprintln!("Error saving DB: {}", e));
    }

    fn reset_form(&mut self) {
        self.form = FormInput::default();
        self.input_mode = InputMode::Normal;
    }

    fn on_tick(&mut self) {
        if self.cheatsheet_result_receiver.is_some() {
             self.spinner_index = (self.spinner_index + 1) % SPINNER_FRAMES.len();
        }
    }

    fn handle_key_event(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }

        match self.mode {
            AppMode::Normal => self.handle_normal_mode(key.code),
            AppMode::CheatSheet => self.handle_cheatsheet_mode(key.code),
            AppMode::ConfirmDelete => self.handle_confirm_delete_mode(key.code),
            AppMode::Adding | AppMode::Editing => self.handle_form_mode(key),
            AppMode::Search => self.handle_search_mode(key),
            AppMode::Scanning => self.handle_scanning_mode(key.code),
            AppMode::Welcome => self.handle_welcome_mode(key.code),
            AppMode::Help => self.handle_help_mode(key.code),
        }
    }

    fn handle_normal_mode(&mut self, key_code: KeyCode) {
        match key_code {
            KeyCode::Char('q') | KeyCode::Char('Q') => self.should_quit = true,
            KeyCode::Char('a') | KeyCode::Char('A') => { self.mode = AppMode::Adding; self.reset_form(); },
            KeyCode::Char('e') | KeyCode::Char('E') => { 
                if self.command_list_state.selected().is_some() {
                    self.edit_command_prefill();
                    self.mode = AppMode::Editing;
                }
            },
            KeyCode::Char('d') | KeyCode::Char('D') => { 
                if self.command_list_state.selected().is_some() {
                    self.mode = AppMode::ConfirmDelete;
                }
            },
            KeyCode::Char('s') | KeyCode::Char('S') => { // NEW: Toggle search mode
                self.mode = AppMode::Search;
            },
            KeyCode::Char('r') | KeyCode::Char('R') => { // NEW: Manual scan
                self.start_scan();
            },
            KeyCode::Char('h') | KeyCode::Char('H') | KeyCode::Char('?') => { // NEW: Help
                self.mode = AppMode::Help;
            },
            KeyCode::Tab => {
                self.active_panel = match self.active_panel {
                    ActivePanel::Categories => ActivePanel::Commands,
                    ActivePanel::Commands => ActivePanel::Categories,
                };
            },
            KeyCode::Down | KeyCode::Char('j') => match self.active_panel {
                ActivePanel::Categories => self.next_category(),
                ActivePanel::Commands => self.next_command(),
            },
            KeyCode::Up | KeyCode::Char('k')=> match self.active_panel {
                ActivePanel::Categories => self.previous_category(),
                ActivePanel::Commands => self.previous_command(),
            },
            KeyCode::Enter => {
                if let ActivePanel::Commands = self.active_panel {
                    self.fetch_cheatsheet();
                }
            }
            _ => {} // Ignore other keys in Normal mode
        }
    }

    fn handle_cheatsheet_mode(&mut self, key_code: KeyCode) {
        match key_code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') => self.mode = AppMode::Normal,
            KeyCode::Down | KeyCode::Char('j') => self.scroll = self.scroll.saturating_add(1),
            KeyCode::Up | KeyCode::Char('k') => self.scroll = self.scroll.saturating_sub(1),
            _ => {} // Ignore other keys in CheatSheet mode
        }
    }

    fn handle_confirm_delete_mode(&mut self, key_code: KeyCode) {
        match key_code {
            KeyCode::Char('y') | KeyCode::Char('Y') => {
                self.delete_command();
                self.mode = AppMode::Normal;
            },
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                self.mode = AppMode::Normal;
            },
            _ => {} // Ignore other keys in ConfirmDelete mode
        }
    }

    // NEW: handle_search_mode function
    fn handle_search_mode(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => { // Exit search mode
                self.mode = AppMode::Normal;
                self.search_input.query.clear(); // Clear search on exit
                self.search_input.cursor_position = 0;
                self.filter_commands_by_category(); // Re-filter commands
            },
            KeyCode::Enter => { // Apply search filter and exit search mode
                self.mode = AppMode::Normal;
                self.filter_commands_by_category(); // Re-filter commands
            },
            KeyCode::Tab => { // Toggle scope
                self.search_input.scope = match self.search_input.scope {
                    SearchScope::All => {
                        self.search_input.search_category_index = self.category_list_state.selected().unwrap_or(0);
                        SearchScope::CurrentCategory
                    },
                    SearchScope::CurrentCategory => SearchScope::All,
                };
                self.filter_commands_by_category();
            },
            KeyCode::Up => { // Cycle categories up (only in CurrentCategory mode)
                if self.search_input.scope == SearchScope::CurrentCategory {
                    if self.search_input.search_category_index == 0 {
                        self.search_input.search_category_index = self.categories.len() - 1;
                    } else {
                        self.search_input.search_category_index -= 1;
                    }
                    self.filter_commands_by_category();
                }
            },
            KeyCode::Down => { // Cycle categories down (only in CurrentCategory mode)
                if self.search_input.scope == SearchScope::CurrentCategory {
                    if self.search_input.search_category_index >= self.categories.len() - 1 {
                        self.search_input.search_category_index = 0;
                    } else {
                        self.search_input.search_category_index += 1;
                    }
                    self.filter_commands_by_category();
                }
            },
            KeyCode::Backspace => {
                self.search_input.query.pop();
                self.search_input.cursor_position = self.search_input.query.len();
                self.filter_commands_by_category(); // Live filter
            },
            KeyCode::Char(c) => {
                self.search_input.query.push(c);
                self.search_input.cursor_position = self.search_input.query.len();
                self.filter_commands_by_category(); // Live filter
            },
            _ => {} // Ignore other keys in Search mode
        }
    }

    fn handle_form_mode(&mut self, key: KeyEvent) {
        match self.input_mode {
            InputMode::Normal => match key.code {
                KeyCode::Esc => {
                    self.mode = AppMode::Normal;
                    self.reset_form();
                },
                KeyCode::Tab => {
                    self.form.active_field = self.form.active_field.next();
                },
                KeyCode::BackTab => {
                     self.form.active_field = self.form.active_field.previous();
                },
                KeyCode::Enter => {
                    if self.form.active_field == FormField::Submit {
                        if self.mode == AppMode::Adding {
                            self.add_command();
                        } else {
                            self.update_command();
                        }
                        self.mode = AppMode::Normal;
                    } else {
                        self.input_mode = InputMode::Editing;
                    }
                },
                KeyCode::Char(c) => {
                     if self.form.active_field != FormField::Submit {
                         self.input_mode = InputMode::Editing;
                         self.handle_form_input(c);
                     }
                }
                _ => {}
            },
            InputMode::Editing => match key.code {
                KeyCode::Esc => {
                    self.input_mode = InputMode::Normal;
                },
                KeyCode::Enter => {
                    if self.form.active_field == FormField::Ejemplos {
                        self.handle_form_input('\n');
                    } else {
                        self.input_mode = InputMode::Normal;
                    }
                },
                KeyCode::Backspace => {
                    self.handle_form_backspace();
                },
                KeyCode::Char(c) => {
                    self.handle_form_input(c);
                },
                _ => {}
            }
        }
    }

    fn handle_form_input(&mut self, c: char) {
        match self.form.active_field {
            FormField::Comando => self.form.comando.push(c),
            FormField::Descripcion => self.form.descripcion.push(c),
            FormField::Categoria => self.form.categoria.push(c),
            FormField::Subcategoria => self.form.subcategoria.push(c),
            FormField::Ruta => self.form.ruta.push(c),
            FormField::Tags => self.form.tags.push(c),
            FormField::Ejemplos => self.form.ejemplos.push(c),
            FormField::Submit => {},
        }
    }

    fn handle_form_backspace(&mut self) {
        match self.form.active_field {
            FormField::Comando => { self.form.comando.pop(); },
            FormField::Descripcion => { self.form.descripcion.pop(); },
            FormField::Categoria => { self.form.categoria.pop(); },
            FormField::Subcategoria => { self.form.subcategoria.pop(); },
            FormField::Ruta => { self.form.ruta.pop(); },
            FormField::Tags => { self.form.tags.pop(); },
            FormField::Ejemplos => { self.form.ejemplos.pop(); },
            FormField::Submit => {},
        }
    }

    fn handle_welcome_mode(&mut self, key_code: KeyCode) {
        match key_code {
            _ => {
                // Any key starts the scan
                self.start_scan();
            }
        }
    }

    fn handle_scanning_mode(&mut self, _key_code: KeyCode) {
        // No input during scanning, just wait
    }

    fn handle_help_mode(&mut self, key_code: KeyCode) {
        match key_code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('Q') | KeyCode::Char('h') | KeyCode::Char('H') | KeyCode::Char('?') => {
                self.mode = AppMode::Normal;
            },
            _ => {}
        }
    }

    fn start_scan(&mut self) {
        if self.scan_result_receiver.is_some() {
            return; // Already scanning
        }

        self.mode = AppMode::Scanning;
        let (tx, rx) = mpsc::channel();
        self.scan_result_receiver = Some(rx);

        thread::spawn(move || {
            let path_var = std::env::var("PATH").unwrap_or_default();
            let mut new_cmds = Vec::new();

            for path in std::env::split_paths(&path_var) {
                if let Ok(entries) = fs::read_dir(path) {
                    for entry in entries.flatten() {
                        if let Ok(file_type) = entry.file_type() {
                            if file_type.is_file() {
                                if let Ok(file_name) = entry.file_name().into_string() {
                                    let (categoria, subcategoria) = categorize_command(&file_name);
                                    new_cmds.push(Cmd {
                                        comando: file_name,
                                        descripcion: "System binary detected automatically".to_string(),
                                        categoria: categoria.to_string(),
                                        subcategoria: subcategoria.to_string(),
                                        ruta: entry.path().to_string_lossy().to_string(),
                                        tags: vec!["auto".to_string(), "bin".to_string()],
                                        ..Default::default()
                                    });
                                }
                            }
                        }
                    }
                }
            }

            tx.send(new_cmds).unwrap_or_else(|e| eprintln!("Error sending scan result: {}", e));
        });
    }
}


// ========= TUI with Drop Guard =========

struct Tui {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl Tui {
    fn new(terminal: Terminal<CrosstermBackend<Stdout>>) -> Self {
        Self { terminal }
    }

    fn enter(&mut self) -> io::Result<()> {
        enable_raw_mode()?;
        execute!(self.terminal.backend_mut(), EnterAlternateScreen, EnableMouseCapture)?;
        Ok(())
    }

    fn exit(&mut self) -> io::Result<()> {
        disable_raw_mode()?;
        execute!(self.terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture)?;
        self.terminal.show_cursor()?;
        Ok(())
    }
}

impl Deref for Tui {
    type Target = Terminal<CrosstermBackend<Stdout>>;
    fn deref(&self) -> &Self::Target {
        &self.terminal
    }
}

impl DerefMut for Tui {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.terminal
    }
}

impl Drop for Tui {
    fn drop(&mut self) {
        self.exit().unwrap_or_else(|e| eprintln!("Failed to exit TUI gracefully: {}", e));
    }
}


// ========= MAIN & RUN LOOP =========

fn main() -> Result<(), Box<dyn Error>> {
    let original_hook = panic::take_hook();
    panic::set_hook(Box::new(move |panic_info| {
        let mut stdout = io::stdout();
        let _ = disable_raw_mode();
        let _ = execute!(stdout, LeaveAlternateScreen, DisableMouseCapture);
        original_hook(panic_info);
    }));

    let home_dir = std::env::var("HOME")?;
    let path = PathBuf::from(home_dir).join("comandos_db.json");
    
    // Load or create database
    let mut root: Root = if path.exists() {
        let file = File::open(&path)?;
        let reader = BufReader::new(file);
        serde_json::from_reader(reader)?
    } else {
        // Create empty database with default metadata
        Root {
            metadata: Metadata {
                ultimo_escaneo: "First run".to_string(),
                total_comandos: 0,
                version_sistema: std::env::consts::OS.to_string(),
                categorias_total: 0,
            },
            categorias: serde_json::json!({}),
            comandos: Vec::new(),
        }
    };
    
    
    let backend = CrosstermBackend::new(io::stdout());
    let terminal = Terminal::new(backend)?;
    let mut tui = Tui::new(terminal);
    tui.enter()?;
    
    // Check if first run BEFORE scanning
    let is_first_run = root.comandos.is_empty();
    
    // Only scan if NOT first run (first run will scan via welcome screen)
    if !is_first_run {
        scan_binaries(&mut root);
    }
    
    let app = App::new(root);
    let res = run_app(&mut tui, app);
    
    if let Err(err) = res {
        return Err(err.into());
    }

    Ok(())
}

fn run_app<B: Backend>(terminal: &mut Terminal<B>, mut app: App) -> io::Result<()> {
    let tick_rate = Duration::from_millis(100);
    let mut last_tick = Instant::now();

    while !app.should_quit {
        terminal.draw(|f| ui(f, &mut app))?;

        if let Some(rx) = &app.cheatsheet_result_receiver {
            if let Ok(result) = rx.try_recv() {
                app.cheatsheet_output = result;
                app.cheatsheet_result_receiver = None;
            }
        }

        if let Some(rx) = &app.scan_result_receiver {
            if let Ok(new_cmds) = rx.try_recv() {
                // Merge new commands, avoiding duplicates
                let existing_cmds: std::collections::HashSet<String> = app.root.comandos.iter().map(|c| c.comando.clone()).collect();
                for cmd in new_cmds {
                    if !existing_cmds.contains(&cmd.comando) {
                        app.root.comandos.push(cmd);
                    }
                }
                app.root.comandos.sort_by(|a, b| a.comando.cmp(&b.comando));
                
                // Rebuild categories
                let categories: BTreeSet<_> = app.root.comandos.iter().map(|c| c.categoria.clone()).collect();
                let mut categories: Vec<_> = categories.into_iter().collect();
                categories.sort();
                categories.insert(0, "TODOS".to_string());
                app.categories = categories;
                
                app.filter_commands_by_category();
                app.save_db().unwrap_or_else(|e| eprintln!("Error saving DB: {}", e));
                app.scan_result_receiver = None;
                app.mode = AppMode::Normal;
            }
        }
        
        let timeout = tick_rate.saturating_sub(last_tick.elapsed());
        if event::poll(timeout)? {
            let event = event::read()?;
            if let Event::Key(key) = event {
                app.handle_key_event(key);
            }
        }

        if last_tick.elapsed() >= tick_rate {
            app.on_tick();
            last_tick = Instant::now();
        }
    }

    Ok(())
}

// ========= UI DRAWING =========

fn ui(f: &mut Frame, app: &mut App) {
    let main_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(0), Constraint::Length(1)])
        .split(f.area());

    // NEW: If in search mode, reserve space at the top
    let main_chunks;
    if matches!(app.mode, AppMode::Search) {
        let outer_chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(3), Constraint::Min(0)]) // 3 for search bar
            .split(main_layout[0]);
        draw_search_bar(f, app, outer_chunks[0]); // Draw search bar at the top
        main_chunks = outer_chunks[1];
    } else {
        main_chunks = main_layout[0];
    }

    draw_main_view(f, app, main_chunks);

    match app.mode {
        AppMode::Adding | AppMode::Editing => draw_form_popup(f, app),
        AppMode::ConfirmDelete => draw_confirm_delete_popup(f, app),
        AppMode::CheatSheet => draw_cheatsheet_view(f, app, main_layout[0]), // Note: cheatsheet takes full main_layout[0]
        AppMode::Welcome => draw_welcome_screen(f, app, main_layout[0]),
        AppMode::Scanning => draw_scanning_screen(f, app, main_layout[0]),
        AppMode::Help => draw_help_screen(f, app, main_layout[0]),
        AppMode::Normal | AppMode::Search => {},
    }
    
    draw_help_bar(f, app, main_layout[1]);
}

fn draw_main_view(f: &mut Frame, app: &mut App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(20),
            Constraint::Percentage(40),
            Constraint::Percentage(40),
        ])
        .split(area);

    draw_category_panel(f, app, chunks[0]);
    draw_command_panel(f, app, chunks[1]);
    draw_detail_panel(f, app, chunks[2]);
}

fn get_category_icon(category: &str) -> &str {
    match category {
        "TODOS" => "📋",
        "Sistema" => "⚙️",
        "Red" => "🌐",
        "Archivos" => "📁",
        "Desarrollo" => "💻",
        "Texto" => "📝",
        "Seguridad" => "🔒",
        "Multimedia" => "🎬",
        _ => "📦",
    }
}

fn draw_category_panel(f: &mut Frame, app: &mut App, area: Rect) {
    let categories: Vec<ListItem> = app.categories.iter().map(|c| {
        let icon = get_category_icon(c);
        ListItem::new(format!("{} {}", icon, c))
    }).collect();

    let list = List::new(categories)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("Categorías")
                .border_type(BorderType::Plain)
                .style(Style::default().bg(Color::Black))
        )
        .highlight_style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD).add_modifier(Modifier::REVERSED))
        .highlight_symbol("> ");
    
    f.render_stateful_widget(list, area, &mut app.category_list_state);
}

fn draw_command_panel(f: &mut Frame, app: &mut App, area: Rect) {
    let commands: Vec<ListItem> = app
        .filtered_commands
        .iter()
        .map(|c| {
            let description_preview = if c.descripcion.chars().count() > 40 {
                let s: String = c.descripcion.chars().take(40).collect();
                format!(" - {}...", s)
            } else if c.descripcion.is_empty() {
                String::new() // Corrected: Use String::new() instead of ".to_string()"
            } else {
                format!(" - {}", &c.descripcion)
            };
            
            ListItem::new(Line::from(vec![
                Span::styled(&c.comando, Style::default().fg(Color::LightCyan)),
                Span::raw(description_preview).fg(Color::DarkGray),
            ]))
        })
        .collect();

    let list = List::new(commands)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("Comandos")
                .border_type(BorderType::Plain)
                .style(Style::default().bg(Color::Black))
        )
        .highlight_style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD).add_modifier(Modifier::REVERSED))
        .highlight_symbol("> ");

    f.render_stateful_widget(list, area, &mut app.command_list_state);
}

fn draw_detail_panel(f: &mut Frame, app: &mut App, area: Rect) {
    let details_block = Block::default().borders(Borders::ALL).title("Detalles").border_type(BorderType::Plain).style(Style::default().bg(Color::Black));

    let text = if let Some(selected_idx) = app.command_list_state.selected() {
        if let Some(cmd) = app.filtered_commands.get(selected_idx) {
            vec![
                Line::from(vec![
                    Span::raw("Comando: ").fg(Color::Yellow),
                    Span::styled(&cmd.comando, Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)),
                ]),
                Line::from(vec![
                    Span::raw("Descripción: ").fg(Color::Yellow),
                    Span::raw(&cmd.descripcion).fg(Color::LightGreen),
                ]),
                Line::from(vec![
                    Span::raw("Categoría: ").fg(Color::Yellow),
                    Span::raw(format!("{} > {}", &cmd.categoria, &cmd.subcategoria)).fg(Color::Green),
                ]),
                Line::from(vec![
                    Span::raw("Ruta: ").fg(Color::Yellow),
                    Span::raw(&cmd.ruta).fg(Color::Gray),
                ]),
                Line::from(vec![
                    Span::raw("Tags: ").fg(Color::Yellow),
                    Span::raw(cmd.tags.join(", ")).fg(Color::Magenta),
                ]),
                Line::from(Span::raw("Ejemplos:").add_modifier(Modifier::UNDERLINED).fg(Color::Yellow)),
            ]
        } else {
            vec![Line::from("Seleccione un comando")]
        }
    } else {
        vec![Line::from("Seleccione un comando")]
    };

    let paragraph = Paragraph::new(text).block(details_block).wrap(Wrap { trim: true });
    f.render_widget(paragraph, area);
}

// NEW: draw_search_bar function
fn draw_search_bar(f: &mut Frame, app: &mut App, area: Rect) {
    let input_rect = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(100)])
        .margin(1)
        .split(area)[0];

    f.render_widget(Clear, input_rect); // Clear background

    let scope_text = match app.search_input.scope {
        SearchScope::All => "[TODOS]".to_string(),
        SearchScope::CurrentCategory => {
            let cat_name = &app.categories[app.search_input.search_category_index];
            format!("[{}]", cat_name)
        },
    };

    // Fix: Use as_str() to provide a &str to Paragraph::new
    let query = Paragraph::new(app.search_input.query.as_str())
        .style(Style::default().fg(Color::Yellow).bg(Color::Black).add_modifier(Modifier::BOLD)) // Changed to Yellow for visibility
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!("Buscar en: {} - Tab: Cambiar | ↑↓: Categoría | Esc: Salir", scope_text))
                .style(Style::default().fg(Color::Cyan))
        );
    f.render_widget(query, input_rect);

    // Show cursor in search mode
    if matches!(app.mode, AppMode::Search) {
        let cursor_x = input_rect.x + 1 + app.search_input.cursor_position.min(app.search_input.query.len()) as u16;
        let cursor_y = input_rect.y + 1;
        f.set_cursor_position(Position::new(cursor_x, cursor_y));
    }
}

// Updated help bar
fn draw_help_bar(f: &mut Frame, app: &mut App, area: Rect) {
    let text = match app.mode {
        AppMode::Normal => "q: Quit | s: Search | Tab: Panel | a: Add | e: Edit | d: Delete | r: Scan | h/?: Help | Enter: Help",
        AppMode::CheatSheet => "Esc/q: Back | ↑/k: Scroll up | ↓/j: Scroll down",
        AppMode::Adding | AppMode::Editing => "Esc: Cancel/Navigate | Tab: Field | Enter: Edit/Save",
        AppMode::ConfirmDelete => "y: Confirm | n/Esc: Cancel",
        AppMode::Search => "Esc: Cancel search | Enter: Apply filter | Backspace: Delete | Char: Type",
        AppMode::Welcome => "Press any key to start scanning",
        AppMode::Scanning => "Scanning system, please wait...",
        AppMode::Help => "Esc/q/h/?: Close help",
    };
    let paragraph = Paragraph::new(text)
        .style(Style::default().bg(Color::Rgb(40, 40, 50)).fg(Color::White).add_modifier(Modifier::BOLD)) // Softer background
        .alignment(Alignment::Center);
    f.render_widget(paragraph, area);
}

fn draw_form_popup(f: &mut Frame, app: &mut App) {
    let popup_title = if let AppMode::Adding = app.mode { "Add New Command" } else { "Edit Command" };
    let size = f.area();
    
    // Fix overflow: Use saturating_sub and ensure minimum size
    let popup_width = 80.min(size.width.saturating_sub(4));
    let popup_height = 24.min(size.height.saturating_sub(4));
    let popup_x = size.width.saturating_sub(popup_width) / 2;
    let popup_y = size.height.saturating_sub(popup_height) / 2;
    let popup_area = Rect::new(popup_x, popup_y, popup_width, popup_height);

    f.render_widget(Clear, popup_area);

    let block = Block::default()
        .title(popup_title)
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(Color::LightMagenta));
    let inner_area = block.inner(popup_area);
    f.render_widget(block, popup_area);


    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints(
            [
                Constraint::Length(2), // Comando
                Constraint::Length(2), // Descripcion
                Constraint::Length(2), // Categoria
                Constraint::Length(2), // Subcategoria
                Constraint::Length(2), // Ruta
                Constraint::Length(2), // Tags
                Constraint::Length(4), // Ejemplos
                Constraint::Min(1),    // Spacer
                Constraint::Length(1), // Save button
            ]
            .as_ref(),
        )
        .split(inner_area);

    let draw_input_field = |field_name: &str, field_value: &str, is_active: bool, is_editing: bool| -> Paragraph {
        let style = if is_active {
            if is_editing {
                 Style::default().fg(Color::Black).bg(Color::Yellow)
            } else {
                 Style::default().fg(Color::Black).bg(Color::LightGreen).add_modifier(Modifier::BOLD)
            }
        } else {
            Style::default().fg(Color::White)
        };
        Paragraph::new(format!("{}:\n {}", field_name, field_value))
            .style(style)
            .block(Block::default().borders(Borders::BOTTOM).border_type(BorderType::Plain))
    };

    f.render_widget(draw_input_field("Comando", &app.form.comando, app.form.active_field == FormField::Comando, matches!(app.input_mode, InputMode::Editing)), chunks[0]);
    f.render_widget(draw_input_field("Descripción", &app.form.descripcion, app.form.active_field == FormField::Descripcion, matches!(app.input_mode, InputMode::Editing)), chunks[1]);
    f.render_widget(draw_input_field("Categoría", &app.form.categoria, app.form.active_field == FormField::Categoria, matches!(app.input_mode, InputMode::Editing)), chunks[2]);
    f.render_widget(draw_input_field("Subcategoría", &app.form.subcategoria, app.form.active_field == FormField::Subcategoria, matches!(app.input_mode, InputMode::Editing)), chunks[3]);
    f.render_widget(draw_input_field("Ruta", &app.form.ruta, app.form.active_field == FormField::Ruta, matches!(app.input_mode, InputMode::Editing)), chunks[4]);
    f.render_widget(draw_input_field("Tags (csv)", &app.form.tags, app.form.active_field == FormField::Tags, matches!(app.input_mode, InputMode::Editing)), chunks[5]);
    
    let examples_style = if app.form.active_field == FormField::Ejemplos {
        if let InputMode::Editing = app.input_mode {
             Style::default().fg(Color::Black).bg(Color::Yellow)
        } else {
             Style::default().fg(Color::Black).bg(Color::LightGreen).add_modifier(Modifier::BOLD)
        }
    } else {
        Style::default().fg(Color::White)
    };
    f.render_widget(
        Paragraph::new(format!("Ejemplos (newline):\n{}", &app.form.ejemplos))
        .style(examples_style)
        .block(Block::default().borders(Borders::BOTTOM).border_type(BorderType::Plain))
        .wrap(Wrap { trim: false }),
        chunks[6]
    );
    
    let submit_style = if app.form.active_field == FormField::Submit {
        Style::default().fg(Color::Black).bg(Color::LightBlue).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::LightBlue).add_modifier(Modifier::BOLD)
    };
    f.render_widget(
        Paragraph::new(" [ Guardar ] ")
        .style(submit_style)
        .alignment(Alignment::Center),
        chunks[8]
    );

    if let InputMode::Editing = app.input_mode {
        let (cursor_x, cursor_y) = match app.form.active_field {
            FormField::Comando => (chunks[0].x + 1 + "Comando: ".len() as u16 + app.form.comando.len() as u16, chunks[0].y + 1),
            FormField::Descripcion => (chunks[1].x + 1 + "Descripción: ".len() as u16 + app.form.descripcion.len() as u16, chunks[1].y + 1),
            FormField::Categoria => (chunks[2].x + 1 + "Categoría: ".len() as u16 + app.form.categoria.len() as u16, chunks[2].y + 1),
            FormField::Subcategoria => (chunks[3].x + 1 + "Subcategoría: ".len() as u16 + app.form.subcategoria.len() as u16, chunks[3].y + 1),
            FormField::Ruta => (chunks[4].x + 1 + "Ruta: ".len() as u16 + app.form.ruta.len() as u16, chunks[4].y + 1),
            FormField::Tags => (chunks[5].x + 1 + "Tags (csv): ".len() as u16 + app.form.tags.len() as u16, chunks[5].y + 1),
            FormField::Ejemplos => {
                let lines: Vec<&str> = app.form.ejemplos.split('\n').collect();
                let last_line_len = lines.last().map_or(0, |s| s.len());
                let x = chunks[6].x + 1 + last_line_len as u16;
                let y = chunks[6].y + 1 + (lines.len() -1) as u16;
                (x, y)
            },
            _ => (0, 0),
        };
        if cursor_x > 0 && cursor_y > 0 {
            f.set_cursor_position(Position::new(cursor_x, cursor_y));
        }
    }
}

fn draw_confirm_delete_popup(f: &mut Frame, app: &mut App) {
    let size = f.area();
    let popup_area = Rect::new(size.width / 2 - 25, size.height / 2 - 4, 50, 8);

    f.render_widget(Clear, popup_area);

    let block = Block::default()
        .title("Confirmar Eliminación")
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(Color::Red));
    let inner_area = block.inner(popup_area);
    f.render_widget(block, popup_area);

    let text = if let Some(selected) = app.command_list_state.selected() {
        vec![
            Line::from("¿Estás seguro de que quieres eliminar este comando?").fg(Color::White),
            Line::from(format!("Comando: {}", &app.filtered_commands[selected].comando)).fg(Color::White),
            Line::from(""),
            Line::from(vec![
                Span::styled(" (Y)es ", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                Span::raw("/").fg(Color::White),
                Span::styled(" (N)o ", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)),
                Span::raw("/ Esc").fg(Color::White),
            ]),
        ]
    } else {
        vec![Line::from("Error: No hay comando seleccionado.").fg(Color::Red)]
    };
    let paragraph = Paragraph::new(text).alignment(Alignment::Center);

    f.render_widget(paragraph, inner_area);
}

fn draw_cheatsheet_view(f: &mut Frame, app: &mut App, area: Rect) {
    let block = Block::default()
        .title(" CheatSheet / TLDR ")
        .borders(Borders::ALL)
        .border_type(BorderType::Thick)
        .style(Style::default().fg(Color::White).bg(Color::Black)); // Ensure background is black to avoid artifacts

    // Use Clear to remove underlying content if it's a popup, but here it takes a specific area.
    // However, to be safe against artifacts from previous frames if the area overlaps weirdly:
    f.render_widget(Clear, area); 
    
    let inner_area = block.inner(area);
    f.render_widget(block, area);

    let content = if app.cheatsheet_result_receiver.is_some() {
        let spinner_char = SPINNER_FRAMES[app.spinner_index];
        format!("Cargando... {}", spinner_char)
    } else {
        app.cheatsheet_output.clone()
    };

    let paragraph = Paragraph::new(parse_ansi_text(&content))
        .wrap(Wrap { trim: false })
        .scroll((app.scroll, 0));

    f.render_widget(paragraph, inner_area);
}

fn draw_welcome_screen(f: &mut Frame, app: &mut App, area: Rect) {
    f.render_widget(Clear, area);
    
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .style(Style::default().fg(Color::Cyan).bg(Color::Black));
    
    let inner_area = block.inner(area);
    f.render_widget(block, area);
    
    let text = vec![
        Line::from(""),
        Line::from(Span::styled("╔═══════════════════════════════════════════════╗", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))),
        Line::from(Span::styled("║     GESTOR DE COMANDOS - TUI INTERACTIVO     ║", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))),
        Line::from(Span::styled("╚═══════════════════════════════════════════════╝", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))),
        Line::from(""),
        Line::from(Span::styled("¡Bienvenido!", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))),
        Line::from(""),
        Line::from("Esta aplicación te permite:"),
        Line::from("  • Explorar comandos del sistema instalados en tu PATH"),
        Line::from("  • Buscar y filtrar comandos por categoría"),
        Line::from("  • Ver descripciones detalladas con cheat.sh/tldr"),
        Line::from("  • Agregar, editar y gestionar tus propios comandos"),
        Line::from(""),
        Line::from(Span::styled("Primera ejecución detectada.", Style::default().fg(Color::Yellow))),
        Line::from("Se escaneará tu sistema en busca de binarios..."),
        Line::from(""),
        Line::from(Span::styled("Presiona cualquier tecla para comenzar el escaneo", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))),
    ];
    
    let paragraph = Paragraph::new(text)
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true });
    
    f.render_widget(paragraph, inner_area);
}

fn draw_scanning_screen(f: &mut Frame, app: &mut App, area: Rect) {
    f.render_widget(Clear, area);
    
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .style(Style::default().fg(Color::Yellow).bg(Color::Black));
    
    let inner_area = block.inner(area);
    f.render_widget(block, area);
    
    let spinner_char = SPINNER_FRAMES[app.spinner_index];
    
    let text = vec![
        Line::from(""),
        Line::from(""),
        Line::from(""),
        Line::from(Span::styled(format!("    {} ESCANEANDO BINARIOS DEL SISTEMA {}", spinner_char, spinner_char), Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))),
        Line::from(""),
        Line::from("Buscando comandos en:"),
        Line::from("  /bin, /usr/bin, /usr/local/bin, ~/.cargo/bin, ..."),
        Line::from(""),
        Line::from(Span::styled("Por favor espera...", Style::default().fg(Color::Cyan))),
        Line::from(""),
        Line::from("Esto puede tomar unos segundos dependiendo de tu sistema."),
    ];
    
    let paragraph = Paragraph::new(text)
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true });
    
    f.render_widget(paragraph, inner_area);
}

fn draw_help_screen(f: &mut Frame, app: &mut App, area: Rect) {
    f.render_widget(Clear, area);
    
    let block = Block::default()
        .title(" AYUDA - Atajos de Teclado ")
        .borders(Borders::ALL)
        .border_type(BorderType::Thick)
        .style(Style::default().fg(Color::Green).bg(Color::Black));
    
    let inner_area = block.inner(area);
    f.render_widget(block, area);
    
    let text = vec![
        Line::from(Span::styled("GESTOR DE COMANDOS - TUI", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))),
        Line::from(""),
        Line::from("Aplicación interactiva para explorar y gestionar comandos del sistema."),
        Line::from(""),
        Line::from(Span::styled("NAVEGACIÓN:", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))),
        Line::from("  ↑/↓ o j/k    - Navegar en listas"),
        Line::from("  Tab          - Cambiar entre paneles (Categorías/Comandos)"),
        Line::from("  Enter        - Ver ayuda detallada (cheat.sh/tldr)"),
        Line::from(""),
        Line::from(Span::styled("BÚSQUEDA:", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))),
        Line::from("  s            - Abrir búsqueda"),
        Line::from("  Tab          - Cambiar alcance (Todos/Categoría actual)"),
        Line::from("  ↑/↓          - Cambiar categoría (en modo Categoría)"),
        Line::from("  Esc          - Salir de búsqueda"),
        Line::from(""),
        Line::from(Span::styled("GESTIÓN:", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))),
        Line::from("  a            - Añadir nuevo comando"),
        Line::from("  e            - Editar comando seleccionado"),
        Line::from("  d            - Eliminar comando seleccionado"),
        Line::from("  r            - Escanear sistema (buscar nuevos binarios)"),
        Line::from(""),
        Line::from(Span::styled("OTROS:", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD))),
        Line::from("  h o ?        - Mostrar esta ayuda"),
        Line::from("  q            - Salir de la aplicación"),
        Line::from(""),
        Line::from(Span::styled("Presiona Esc, q, h o ? para cerrar esta ayuda", Style::default().fg(Color::Yellow))),
    ];
    
    let paragraph = Paragraph::new(text)
        .wrap(Wrap { trim: true });
    
    f.render_widget(paragraph, inner_area);
}


// Categorize command based on name patterns
fn categorize_command(cmd_name: &str) -> (&'static str, &'static str) {
    let cmd_lower = cmd_name.to_lowercase();
    
    // Development tools
    if cmd_lower.contains("git") || cmd_lower.contains("cargo") || cmd_lower.contains("npm") || 
       cmd_lower.contains("node") || cmd_lower.contains("python") || cmd_lower.contains("ruby") ||
       cmd_lower.contains("gcc") || cmd_lower.contains("g++") || cmd_lower.contains("clang") ||
       cmd_lower.contains("make") || cmd_lower.contains("cmake") || cmd_lower.contains("rustc") ||
       cmd_lower.contains("javac") || cmd_lower.contains("java") || cmd_lower == "go" ||
       cmd_lower.contains("docker") || cmd_lower.contains("kubectl") || cmd_lower.contains("helm") {
        return ("Development", "Tools");
    }
    
    // Network tools
    if cmd_lower.contains("curl") || cmd_lower.contains("wget") || cmd_lower.contains("ssh") ||
       cmd_lower.contains("scp") || cmd_lower.contains("ftp") || cmd_lower.contains("ping") ||
       cmd_lower.contains("netstat") || cmd_lower.contains("ifconfig") || cmd_lower.contains("ip") ||
       cmd_lower.contains("nmap") || cmd_lower.contains("telnet") || cmd_lower.contains("nc") {
        return ("Network", "Connectivity");
    }
    
    // Text editors
    if cmd_lower.contains("vim") || cmd_lower.contains("nvim") || cmd_lower.contains("nano") ||
       cmd_lower.contains("emacs") || cmd_lower == "vi" || cmd_lower.contains("code") ||
       cmd_lower.contains("gedit") || cmd_lower.contains("kate") {
        return ("Editors", "Text");
    }
    
    // File management
    if cmd_lower == "ls" || cmd_lower == "cp" || cmd_lower == "mv" || cmd_lower == "rm" ||
       cmd_lower == "mkdir" || cmd_lower == "rmdir" || cmd_lower == "touch" || cmd_lower == "cat" ||
       cmd_lower == "less" || cmd_lower == "more" || cmd_lower == "head" || cmd_lower == "tail" ||
       cmd_lower.contains("find") || cmd_lower.contains("grep") || cmd_lower == "awk" || cmd_lower == "sed" ||
       cmd_lower.contains("tar") || cmd_lower.contains("zip") || cmd_lower.contains("unzip") {
        return ("Files", "Management");
    }
    
    // System administration
    if cmd_lower.contains("systemctl") || cmd_lower.contains("service") || cmd_lower.contains("sudo") ||
       cmd_lower == "su" || cmd_lower.contains("apt") || cmd_lower.contains("yum") || cmd_lower.contains("dnf") ||
       cmd_lower.contains("pacman") || cmd_lower == "top" || cmd_lower == "htop" || cmd_lower == "ps" ||
       cmd_lower.contains("kill") || cmd_lower.contains("chmod") || cmd_lower.contains("chown") {
        return ("System", "Administration");
    }
    
    // Multimedia
    if cmd_lower.contains("ffmpeg") || cmd_lower.contains("vlc") || cmd_lower.contains("mpv") ||
       cmd_lower.contains("convert") || cmd_lower.contains("gimp") || cmd_lower.contains("play") ||
       cmd_lower.contains("sox") || cmd_lower.contains("imagemagick") {
        return ("Multimedia", "Audio/Video");
    }
    
    // Database
    if cmd_lower.contains("mysql") || cmd_lower.contains("postgres") || cmd_lower.contains("psql") ||
       cmd_lower.contains("mongo") || cmd_lower.contains("redis") || cmd_lower.contains("sqlite") {
        return ("Databases", "Management");
    }
    
    // Shell utilities
    if cmd_lower == "bash" || cmd_lower == "zsh" || cmd_lower == "fish" || cmd_lower == "sh" ||
       cmd_lower == "echo" || cmd_lower == "printf" || cmd_lower.contains("export") {
        return ("Shell", "Utilities");
    }
    
    // Default category
    ("System", "Binaries")
}

fn scan_binaries(root: &mut Root) {
    let path_var = std::env::var("PATH").unwrap_or_default();
    let existing_cmds: std::collections::HashSet<String> = root.comandos.iter().map(|c| c.comando.clone()).collect();
    let mut new_cmds = Vec::new();

    for path in std::env::split_paths(&path_var) {
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                if let Ok(file_type) = entry.file_type() {
                    if file_type.is_file() {
                        if let Ok(file_name) = entry.file_name().into_string() {
                             if !existing_cmds.contains(&file_name) && !new_cmds.iter().any(|c: &Cmd| c.comando == file_name) {
                                let (categoria, subcategoria) = categorize_command(&file_name);
                                new_cmds.push(Cmd {
                                    comando: file_name.clone(),
                                    descripcion: "System binary detected automatically".to_string(),
                                    categoria: categoria.to_string(),
                                    subcategoria: subcategoria.to_string(),
                                    ruta: entry.path().to_string_lossy().to_string(),
                                    tags: vec!["auto".to_string(), "bin".to_string()],
                                    ..Default::default()
                                });
                             }
                        }
                    }
                }
            }
        }
    }
    
    root.comandos.extend(new_cmds);
    root.comandos.sort_by(|a, b| a.comando.cmp(&b.comando));
}