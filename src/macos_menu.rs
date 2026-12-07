use std::sync::{Arc, mpsc};

use eframe::egui;
use muda::{
    accelerator::{Accelerator, Code, Key, KeyAccelerator, Modifiers},
    CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
};

pub struct MacMenu {
    _menu: Menu,
    receiver: mpsc::Receiver<MenuEvent>,
    status: CheckMenuItem,
    wrap: CheckMenuItem,
    dark: CheckMenuItem,
}

fn item(id: &str, title: &str, mods: Modifiers, key: Code) -> MenuItem {
    MenuItem::with_id(id, title, true, Some(Accelerator::new(mods, key)))
}

impl MacMenu {
    pub fn new(ctx: &egui::Context) -> muda::Result<Self> {
        let menu = Menu::new();
        let app = Submenu::with_items("Notepad", true, &[
            &PredefinedMenuItem::about(None, None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::services(None),
            &PredefinedMenuItem::separator(),
            &PredefinedMenuItem::hide(None),
            &PredefinedMenuItem::hide_others(None),
            &PredefinedMenuItem::show_all(None),
            &PredefinedMenuItem::separator(),
            &item("quit", "Quit Notepad", Modifiers::META, Code::KeyQ),
        ])?;
        let file = Submenu::with_items("File", true, &[
            &item("new", "New Tab", Modifiers::META, Code::KeyN),
            &item("open", "Open…", Modifiers::META, Code::KeyO),
            &PredefinedMenuItem::separator(),
            &item("save", "Save", Modifiers::META, Code::KeyS),
            &item("save-as", "Save As…", Modifiers::META | Modifiers::SHIFT, Code::KeyS),
            &PredefinedMenuItem::separator(),
            &item("close", "Close Tab", Modifiers::META, Code::KeyW),
        ])?;
        let edit = Submenu::with_items("Edit", true, &[
            &item("find", "Find…", Modifiers::META, Code::KeyF),
            &item("find-next", "Find Next", Modifiers::META, Code::KeyG),
            &item("replace", "Replace…", Modifiers::META | Modifiers::ALT, Code::KeyF),
            &item("goto", "Go to Line…", Modifiers::META, Code::KeyL),
            &PredefinedMenuItem::separator(),
            &item("date", "Time/Date", Modifiers::empty(), Code::F5),
        ])?;
        let status = CheckMenuItem::with_id("status", "Status Bar", true, true, None);
        let wrap = CheckMenuItem::with_id("wrap", "Word Wrap", true, true, None);
        let dark = CheckMenuItem::with_id("dark", "Dark Theme", true, false, None);
        let zoom_in = MenuItem::with_id("zoom-in", "Zoom In", true, None);
        zoom_in.set_key_accelerator(Some(KeyAccelerator::new(
            Modifiers::META,
            Key::Character("+".into()),
        )))?;
        let view = Submenu::with_items("View", true, &[
            &zoom_in,
            &item("zoom-out", "Zoom Out", Modifiers::META, Code::Minus),
            &item("zoom-reset", "Restore Default Zoom", Modifiers::META, Code::Digit0),
            &PredefinedMenuItem::separator(),
            &status,
            &wrap,
            &dark,
        ])?;
        menu.append_items(&[&app, &file, &edit, &view])?;
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            if sender.send(event).is_ok() {
                ctx.request_repaint();
            } else {
                eprintln!("Could not deliver a macOS menu event: app is no longer available");
            }
        })));
        menu.init_for_nsapp();
        Ok(Self { _menu: menu, receiver, status, wrap, dark })
    }

    pub fn next_event(&self) -> Option<MenuEvent> {
        self.receiver.try_recv().ok()
    }

    pub fn sync(&self, status: bool, wrap: bool, dark: bool) {
        self.status.set_checked(status);
        self.wrap.set_checked(wrap);
        self.dark.set_checked(dark);
    }
}
