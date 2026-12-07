use eframe::egui::{self, text::CCursor, text::CCursorRange, Key, KeyboardShortcut, Modifiers};
use std::{path::PathBuf, time::{Duration, Instant}};

use crate::session::{self, SessionStore};

const BASE_FONT: f32 = 14.0;

struct Doc {
    text: String,
    saved: String,
    path: Option<PathBuf>,
    id: u64,
}

impl Doc {
    fn new(id: u64) -> Self {
        Self { text: String::new(), saved: String::new(), path: None, id }
    }
    fn dirty(&self) -> bool {
        self.text != self.saved
    }
    fn title(&self) -> String {
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".into());
        if self.dirty() { format!("● {name}") } else { name }
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Panel {
    None,
    Find,
    Replace,
    GoTo,
}

pub struct App {
    docs: Vec<Doc>,
    active: usize,
    next_id: u64,
    wrap: bool,
    dark: bool,
    status_bar: bool,
    zoom: f32,
    panel: Panel,
    find: String,
    replace: String,
    match_case: bool,
    goto: String,
    focus_panel: bool,
    /// Selection (char indices) to apply to the editor on the next frame.
    pending_sel: Option<(usize, usize)>,
    /// Current selection (start, end) in char indices.
    sel: (usize, usize),
    line_col: (usize, usize),
    close_prompt: Option<usize>,
    message: Option<String>,
    session_store: SessionStore,
    last_checkpoint: Option<session::Session>,
    checkpoint_due: Option<Instant>,
    checkpoint_error_reported: bool,
    #[cfg(target_os = "macos")]
    menu: crate::macos_menu::MacMenu,
}

fn sc(mods: Modifiers, key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(mods, key)
}

fn byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices().nth(char_idx).map_or(s.len(), |(b, _)| b)
}

impl App {
    pub fn new(ctx: &egui::Context) -> std::io::Result<Self> {
        let session_store = SessionStore::open_default()?;
        let session = session_store.load()?;
        let restored = session.is_some();
        let mut app = Self {
            docs: vec![],
            active: 0,
            next_id: 0,
            wrap: true,
            dark: false,
            status_bar: true,
            zoom: 1.0,
            panel: Panel::None,
            find: String::new(),
            replace: String::new(),
            match_case: false,
            goto: String::new(),
            focus_panel: false,
            pending_sel: None,
            sel: (0, 0),
            line_col: (1, 1),
            close_prompt: None,
            message: None,
            session_store,
            last_checkpoint: session.clone(),
            checkpoint_due: None,
            checkpoint_error_reported: false,
            #[cfg(target_os = "macos")]
            menu: crate::macos_menu::MacMenu::new(ctx).expect("Could not initialize the macOS menu"),
        };
        if let Some(session) = session {
            app.active = session.active;
            app.wrap = session.wrap;
            app.dark = session.dark;
            app.status_bar = session.status_bar;
            app.zoom = session.zoom;
            for cached in session.documents {
                let id = app.next_id;
                app.next_id += 1;
                if let Some((a, b)) = cached.selection {
                    let editor_id = egui::Id::new(("editor", id));
                    let mut state = egui::TextEdit::load_state(ctx, editor_id).unwrap_or_default();
                    state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
                    state.store(ctx, editor_id);
                }
                app.docs.push(Doc { text: cached.text, saved: cached.saved, path: cached.path, id });
            }
        } else {
            app.new_tab();
        }
        for arg in std::env::args().skip(1) {
            app.open_path_with_empty_tab_policy(PathBuf::from(arg), !restored);
        }
        Ok(app)
    }

    fn new_tab(&mut self) {
        self.docs.push(Doc::new(self.next_id));
        self.next_id += 1;
        self.active = self.docs.len() - 1;
    }

    fn open_path(&mut self, path: PathBuf) {
        self.open_path_with_empty_tab_policy(path, true);
    }

    fn open_path_with_empty_tab_policy(&mut self, path: PathBuf, replace_empty: bool) {
        match std::fs::read(&path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                if replace_empty && self.docs.len() == 1 && self.docs[0].path.is_none() && self.docs[0].text.is_empty() {
                    self.docs.clear();
                }
                let mut d = Doc::new(self.next_id);
                self.next_id += 1;
                d.saved = text.clone();
                d.text = text;
                d.path = Some(path);
                self.docs.push(d);
                self.active = self.docs.len() - 1;
            }
            Err(e) => self.message = Some(format!("Could not open file: {e}")),
        }
    }

    fn save(&mut self, idx: usize, force_dialog: bool) -> bool {
        let path = match (&self.docs[idx].path, force_dialog) {
            (Some(p), false) => p.clone(),
            _ => {
                let name = self
                    .docs[idx]
                    .path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Untitled.txt".into());
                match rfd::FileDialog::new().set_file_name(name).save_file() {
                    Some(p) => p,
                    None => return false,
                }
            }
        };
        match std::fs::write(&path, &self.docs[idx].text) {
            Ok(()) => {
                let d = &mut self.docs[idx];
                d.saved = d.text.clone();
                d.path = Some(path);
                true
            }
            Err(e) => {
                self.message = Some(format!("Could not save file: {e}"));
                false
            }
        }
    }

    fn remove_tab(&mut self, idx: usize) {
        self.docs.remove(idx);
        if self.docs.is_empty() {
            self.new_tab();
        } else if self.active > idx || self.active >= self.docs.len() {
            self.active = (self.active.saturating_sub(1)).min(self.docs.len() - 1);
        }
    }

    fn request_close(&mut self, idx: usize) {
        if self.docs[idx].dirty() {
            self.active = idx;
            self.close_prompt = Some(idx);
        } else {
            self.remove_tab(idx);
        }
    }

    fn session_snapshot(&self, ctx: &egui::Context) -> session::Session {
        let documents = self.docs.iter().enumerate().map(|(index, doc)| {
            let editor_id = egui::Id::new(("editor", doc.id));
            let selection = if index == self.active && self.pending_sel.is_some() {
                self.pending_sel
            } else {
                egui::TextEdit::load_state(ctx, editor_id)
                    .and_then(|state| state.cursor.char_range())
                    .map(|range| (range.primary.index.into(), range.secondary.index.into()))
            };
            let len = doc.text.chars().count();
            session::Document {
                path: doc.path.clone(),
                text: doc.text.clone(),
                saved: doc.saved.clone(),
                selection: selection.map(|(a, b)| (a.min(len), b.min(len))),
            }
        }).collect();
        session::Session::new(documents, self.active, self.wrap, self.dark, self.status_bar, self.zoom)
    }

    fn checkpoint(&mut self, ctx: &egui::Context) {
        let snapshot = self.session_snapshot(ctx);
        if self.last_checkpoint.as_ref() == Some(&snapshot) {
            self.checkpoint_due = None;
            return;
        }
        let now = Instant::now();
        let due = *self.checkpoint_due.get_or_insert(now + Duration::from_secs(2));
        if now >= due {
            match self.session_store.save(&snapshot) {
                Ok(()) => {
                    self.last_checkpoint = Some(snapshot);
                    self.checkpoint_due = None;
                    self.checkpoint_error_reported = false;
                }
                Err(error) => {
                    if !self.checkpoint_error_reported {
                        self.message = Some(format!(
                            "Could not cache your session: {error}\n\nYour documents are still open. Notepad will retry."
                        ));
                        self.checkpoint_error_reported = true;
                    }
                    self.checkpoint_due = Some(now + Duration::from_secs(10));
                }
            }
        }
        if let Some(due) = self.checkpoint_due {
            ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
        }
    }

    fn fold(&self, s: &str) -> Vec<char> {
        if self.match_case {
            s.chars().collect()
        } else {
            s.chars().flat_map(|c| c.to_lowercase().next()).collect()
        }
    }

    fn find_next(&mut self, backwards: bool) {
        if self.find.is_empty() {
            return;
        }
        let hay = self.fold(&self.docs[self.active].text);
        let nd = self.fold(&self.find);
        if nd.len() > hay.len() {
            self.message = Some(format!("Cannot find \"{}\"", self.find));
            return;
        }
        let last = hay.len() - nd.len();
        let at = |i: usize| hay[i..i + nd.len()] == nd[..];
        let (s, e) = self.sel;
        let found = if backwards {
            (0..s.min(last + 1)).rev().find(|&i| at(i)).or_else(|| (0..=last).rev().find(|&i| at(i)))
        } else {
            (e.min(last + 1)..=last).find(|&i| at(i)).or_else(|| (0..=last).find(|&i| at(i)))
        };
        match found {
            Some(i) => self.pending_sel = Some((i, i + nd.len())),
            None => self.message = Some(format!("Cannot find \"{}\"", self.find)),
        }
    }

    fn selection_matches_find(&self) -> bool {
        let (s, e) = self.sel;
        if s == e || self.find.is_empty() {
            return false;
        }
        let t = &self.docs[self.active].text;
        let sel: String = t.chars().skip(s).take(e - s).collect();
        self.fold(&sel) == self.fold(&self.find)
    }

    fn replace_one(&mut self) {
        if self.selection_matches_find() {
            let (s, e) = self.sel;
            let t = &mut self.docs[self.active].text;
            let (bs, be) = (byte_idx(t, s), byte_idx(t, e));
            t.replace_range(bs..be, &self.replace);
            let end = s + self.replace.chars().count();
            self.sel = (end, end);
            self.pending_sel = Some((end, end));
        }
        self.find_next(false);
    }

    fn replace_all(&mut self) {
        if self.find.is_empty() {
            return;
        }
        let text = self.docs[self.active].text.clone();
        let hay = self.fold(&text);
        let nd = self.fold(&self.find);
        let orig: Vec<char> = text.chars().collect();
        if nd.len() > hay.len() {
            return;
        }
        let mut out = String::new();
        let (mut i, mut n) = (0, 0);
        while i < orig.len() {
            if i + nd.len() <= hay.len() && hay[i..i + nd.len()] == nd[..] {
                out.push_str(&self.replace);
                i += nd.len();
                n += 1;
            } else {
                out.push(orig[i]);
                i += 1;
            }
        }
        self.docs[self.active].text = out;
        self.message = Some(format!("Replaced {n} occurrence(s)"));
    }

    fn goto_line(&mut self) {
        if let Ok(n) = self.goto.trim().parse::<usize>() {
            let text = &self.docs[self.active].text;
            let mut idx = 0;
            for (i, line) in text.split('\n').enumerate() {
                if i + 1 == n {
                    break;
                }
                idx += line.chars().count() + 1;
            }
            let max = text.chars().count();
            let idx = idx.min(max);
            self.pending_sel = Some((idx, idx));
            self.panel = Panel::None;
        }
    }

    fn insert_at_cursor(&mut self, s: &str) {
        let (a, b) = self.sel;
        let (a, b) = (a.min(b), a.max(b));
        let t = &mut self.docs[self.active].text;
        let (bs, be) = (byte_idx(t, a), byte_idx(t, b));
        t.replace_range(bs..be, s);
        let pos = a + s.chars().count();
        self.pending_sel = Some((pos, pos));
    }

    fn open_panel(&mut self, p: Panel) {
        self.panel = p;
        self.focus_panel = true;
        if matches!(p, Panel::Find | Panel::Replace) && self.sel.0 != self.sel.1 {
            let (a, b) = (self.sel.0.min(self.sel.1), self.sel.0.max(self.sel.1));
            let sel: String = self.docs[self.active].text.chars().skip(a).take(b - a).collect();
            if !sel.contains('\n') {
                self.find = sel;
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let cmd = Modifiers::COMMAND;
        let act = |s: KeyboardShortcut| ctx.input_mut(|i| i.consume_shortcut(&s));
        #[cfg(not(target_os = "macos"))]
        {
            let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
            if act(sc(cmd_shift, Key::S)) {
                self.save(self.active, true);
            }
            if act(sc(cmd, Key::S)) {
                self.save(self.active, false);
            }
            if act(sc(cmd, Key::N)) {
                self.new_tab();
            }
            if act(sc(cmd, Key::T)) {
                self.new_tab();
            }
            if act(sc(cmd, Key::O)) {
                if let Some(p) = rfd::FileDialog::new().pick_file() {
                    self.open_path(p);
                }
            }
            if act(sc(cmd, Key::W)) {
                self.request_close(self.active);
            }
            if act(sc(cmd, Key::F)) {
                self.open_panel(Panel::Find);
            }
            if act(sc(cmd, Key::H)) {
                self.open_panel(Panel::Replace);
            }
            if act(sc(cmd, Key::G)) {
                self.open_panel(Panel::GoTo);
            }
        }
        #[cfg(target_os = "macos")]
        if act(sc(cmd, Key::T)) {
            self.new_tab();
        }
        if act(sc(Modifiers::SHIFT, Key::F3)) {
            self.find_next(true);
        } else if act(sc(Modifiers::NONE, Key::F3)) {
            self.find_next(false);
        }
        #[cfg(not(target_os = "macos"))]
        if act(sc(Modifiers::NONE, Key::F5)) {
            let s = chrono::Local::now().format("%-I:%M %p %-m/%-d/%Y").to_string();
            self.insert_at_cursor(&s);
        }
        #[cfg(not(target_os = "macos"))]
        if act(sc(cmd, Key::Equals)) || act(sc(cmd, Key::Plus)) {
            self.zoom = (self.zoom + 0.1).min(5.0);
        }
        #[cfg(not(target_os = "macos"))]
        if act(sc(cmd, Key::Minus)) {
            self.zoom = (self.zoom - 0.1).max(0.3);
        }
        #[cfg(not(target_os = "macos"))]
        if act(sc(cmd, Key::Num0)) {
            self.zoom = 1.0;
        }
        if act(sc(Modifiers::NONE, Key::Escape)) {
            self.panel = Panel::None;
        }
        // Ctrl+Tab / Ctrl+Shift+Tab switch tabs (Ctrl, not Cmd, as on macOS apps)
        let ctrl = Modifiers::CTRL;
        if act(sc(ctrl | Modifiers::SHIFT, Key::Tab)) {
            self.active = (self.active + self.docs.len() - 1) % self.docs.len();
        } else if act(sc(ctrl, Key::Tab)) {
            self.active = (self.active + 1) % self.docs.len();
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn menu(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.add(egui::Button::new("New tab").shortcut_text("⌘N")).clicked() {
                    self.new_tab();
                    ui.close();
                }

                if ui.add(egui::Button::new("Open…").shortcut_text("⌘O")).clicked() {
                    ui.close();
                    if let Some(p) = rfd::FileDialog::new().pick_file() {
                        self.open_path(p);
                    }
                }
                if ui.add(egui::Button::new("Save").shortcut_text("⌘S")).clicked() {
                    ui.close();
                    self.save(self.active, false);
                }
                if ui.add(egui::Button::new("Save as…").shortcut_text("⇧⌘S")).clicked() {
                    ui.close();
                    self.save(self.active, true);
                }
                if ui.add(egui::Button::new("Close tab").shortcut_text("⌘W")).clicked() {
                    ui.close();
                    self.request_close(self.active);
                }
                ui.separator();
                if ui.button("Exit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                if ui.add(egui::Button::new("Find").shortcut_text("⌘F")).clicked() {
                    self.open_panel(Panel::Find);
                    ui.close();
                }
                if ui.add(egui::Button::new("Find next").shortcut_text("F3")).clicked() {
                    self.find_next(false);
                    ui.close();
                }
                if ui.add(egui::Button::new("Replace").shortcut_text("⌘H")).clicked() {
                    self.open_panel(Panel::Replace);
                    ui.close();
                }
                if ui.add(egui::Button::new("Go to line").shortcut_text("⌘G")).clicked() {
                    self.open_panel(Panel::GoTo);
                    ui.close();
                }
                if ui.add(egui::Button::new("Time/Date").shortcut_text("F5")).clicked() {
                    let s = chrono::Local::now().format("%-I:%M %p %-m/%-d/%Y").to_string();
                    self.insert_at_cursor(&s);
                    ui.close();
                }
            });
            ui.menu_button("View", |ui| {
                if ui.add(egui::Button::new("Zoom in").shortcut_text("⌘+")).clicked() {
                    self.zoom = (self.zoom + 0.1).min(5.0);
                }
                if ui.add(egui::Button::new("Zoom out").shortcut_text("⌘-")).clicked() {
                    self.zoom = (self.zoom - 0.1).max(0.3);
                }
                if ui.add(egui::Button::new("Restore default zoom").shortcut_text("⌘0")).clicked() {
                    self.zoom = 1.0;
                }
                ui.separator();
                ui.checkbox(&mut self.status_bar, "Status bar");
                ui.checkbox(&mut self.wrap, "Word wrap");
                ui.checkbox(&mut self.dark, "Dark theme");
            });
        });
    }

    #[cfg(target_os = "macos")]
    fn handle_menu(&mut self, ctx: &egui::Context) {
        while let Some(event) = self.menu.next_event() {
            match event.id.as_ref() {
                "quit" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                "new" => self.new_tab(),
                "open" => {
                    if let Some(path) = rfd::FileDialog::new().pick_file() {
                        self.open_path(path);
                    }
                }
                "save" => { self.save(self.active, false); }
                "save-as" => { self.save(self.active, true); }
                "close" => self.request_close(self.active),
                "find" => self.open_panel(Panel::Find),
                "find-next" => self.find_next(false),
                "replace" => self.open_panel(Panel::Replace),
                "goto" => self.open_panel(Panel::GoTo),
                "date" => {
                    let date = chrono::Local::now().format("%-I:%M %p %-m/%-d/%Y").to_string();
                    self.insert_at_cursor(&date);
                }
                "zoom-in" => self.zoom = (self.zoom + 0.1).min(5.0),
                "zoom-out" => self.zoom = (self.zoom - 0.1).max(0.3),
                "zoom-reset" => self.zoom = 1.0,
                "status" => self.status_bar = !self.status_bar,
                "wrap" => self.wrap = !self.wrap,
                "dark" => self.dark = !self.dark,
                id => eprintln!("Unknown macOS menu action: {id}"),
            }
        }
        self.menu.sync(self.status_bar, self.wrap, self.dark);
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let mut close = None;
        let mut new = false;
        ui.horizontal_wrapped(|ui| {
            for (i, d) in self.docs.iter().enumerate() {
                let r = ui.selectable_label(i == self.active, d.title());
                if r.clicked() {
                    self.active = i;
                }
                if r.middle_clicked() {
                    close = Some(i);
                }
                if ui.small_button("✕").clicked() {
                    close = Some(i);
                }
                ui.add_space(6.0);
            }
            if ui.button("+").clicked() {
                new = true;
            }
        });
        if new {
            self.new_tab();
        }
        if let Some(i) = close {
            self.request_close(i);
        }
    }

    fn side_panel(&mut self, ui: &mut egui::Ui) {
        if self.panel == Panel::None {
            return;
        }
        let mut go = None;
        ui.horizontal(|ui| match self.panel {
            Panel::GoTo => {
                ui.label("Line:");
                let r = ui.add(egui::TextEdit::singleline(&mut self.goto).desired_width(80.0));
                if self.focus_panel {
                    r.request_focus();
                }
                if (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) || ui.button("Go").clicked() {
                    self.goto_line();
                }
            }
            _ => {
                ui.label("Find:");
                let r = ui.add(egui::TextEdit::singleline(&mut self.find).desired_width(200.0));
                if self.focus_panel {
                    r.request_focus();
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    go = Some(ui.input(|i| i.modifiers.shift));
                    r.request_focus();
                }
                if ui.button("↑").clicked() {
                    go = Some(true);
                }
                if ui.button("↓").clicked() {
                    go = Some(false);
                }
                ui.checkbox(&mut self.match_case, "Match case");
                if self.panel == Panel::Replace {
                    ui.label("Replace:");
                    ui.add(egui::TextEdit::singleline(&mut self.replace).desired_width(160.0));
                    if ui.button("Replace").clicked() {
                        self.replace_one();
                    }
                    if ui.button("Replace all").clicked() {
                        self.replace_all();
                    }
                }
            }
        });
        self.focus_panel = false;
        if let Some(back) = go {
            self.find_next(back);
        }
    }

    fn close_dialog(&mut self, ctx: &egui::Context) {
        let Some(idx) = self.close_prompt else { return };
        let mut result = None;
        egui::Window::new("Notepad")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(format!("Do you want to save changes to {}?", self.docs[idx].title().trim_start_matches("● ")));
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        result = Some(Some(true));
                    }
                    if ui.button("Don't save").clicked() {
                        result = Some(Some(false));
                    }
                    if ui.button("Cancel").clicked() {
                        result = Some(None);
                    }
                });
            });
        match result {
            Some(Some(save)) => {
                self.close_prompt = None;
                if !save || self.save(idx, false) {
                    self.remove_tab(idx);
                }
            }
            Some(None) => self.close_prompt = None,
            None => {}
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(target_os = "macos")]
        self.handle_menu(&ctx);
        if self.dark {
            ctx.set_visuals(egui::Visuals::dark());
        } else {
            let mut visuals = egui::Visuals::light();
            visuals.window_fill = egui::Color32::WHITE;
            visuals.panel_fill = egui::Color32::WHITE;
            visuals.faint_bg_color = egui::Color32::from_rgb(248, 248, 248);
            visuals.extreme_bg_color = egui::Color32::WHITE;
            ctx.set_visuals(visuals);
        }
        self.handle_shortcuts(&ctx);

        if ctx.input(|i| i.viewport().close_requested()) {
            let snapshot = self.session_snapshot(&ctx);
            match self.session_store.save(&snapshot) {
                Ok(()) => self.last_checkpoint = Some(snapshot),
                Err(error) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    self.message = Some(format!(
                        "Could not cache your session: {error}\n\nYour documents are still open. Resolve the problem and try closing again."
                    ));
                }
            }
        }

        let title = format!("{} - Notepad", self.docs[self.active].title().trim_start_matches("● "));
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));

        #[cfg(not(target_os = "macos"))]
        egui::Panel::top("menu").show_inside(ui, |ui| self.menu(ui));
        egui::Panel::top("tabs").show_inside(ui, |ui| {
            self.tabs(ui);
            self.side_panel(ui);
        });

        if self.status_bar {
            egui::Panel::bottom("status").show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    let chars = self.docs[self.active].text.chars().count();
                    ui.label(format!("Ln {}, Col {}", self.line_col.0, self.line_col.1));
                    ui.separator();
                    let (a, b) = (self.sel.0.min(self.sel.1), self.sel.0.max(self.sel.1));
                    if a != b {
                        ui.label(format!("{} of {chars} characters", b - a));
                    } else {
                        ui.label(format!("{chars} characters"));
                    }
                    ui.separator();
                    ui.label(format!("{}%", (self.zoom * 100.0).round()));
                    ui.separator();
                    ui.label("UTF-8");
                });
            });
        }

        if let Some(m) = self.message.clone() {
            egui::Window::new("Notepad")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(&ctx, |ui| {
                    ui.label(m);
                    if ui.button("OK").clicked() {
                        self.message = None;
                    }
                });
        }
        self.close_dialog(&ctx);

        let wrap = self.wrap;
        let size = BASE_FONT * self.zoom;
        let pending = self.pending_sel.take();
        let active = self.active;
        let mut new_sel = None;
        let mut primary = None;
        egui::CentralPanel::default().show_inside(ui, |ui| {
            let doc = &mut self.docs[active];
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                let id = egui::Id::new(("editor", doc.id));
                let mut te = egui::TextEdit::multiline(&mut doc.text)
                    .id(id)
                    .font(egui::FontId::monospace(size))
                    .frame(egui::Frame::NONE)
                    .desired_width(if wrap { ui.available_width() } else { f32::INFINITY })
                    .desired_rows(30)
                    .lock_focus(true);
                if !wrap {
                    te = te.desired_width(f32::INFINITY);
                }
                let mut out = te.show(ui);
                if let Some((a, b)) = pending {
                    out.state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
                    out.state.store(ui.ctx(), id);
                    out.response.request_focus();
                    // keep match visible
                    let rect = out.galley.pos_from_cursor(CCursor::new(b));
                    ui.scroll_to_rect(rect.translate(out.galley_pos.to_vec2()), None);
                    new_sel = Some((a, b));
                } else if let Some(r) = out.cursor_range {
                    let (p, q): (usize, usize) = (r.primary.index.into(), r.secondary.index.into());
                    new_sel = Some((p.min(q), p.max(q)));
                    primary = Some(p);
                }
            });
        });

        if let Some((a, b)) = new_sel {
            self.sel = (a, b);
            let text = &self.docs[self.active].text;
            let before: Vec<char> = text.chars().take(primary.unwrap_or(a)).collect();
            let line = before.iter().filter(|&&c| c == '\n').count() + 1;
            let col = before.iter().rev().take_while(|&&c| c != '\n').count() + 1;
            self.line_col = (line, col);
        }
        self.checkpoint(&ctx);
    }
}
