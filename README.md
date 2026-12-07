# Notepad for macOS

A Windows 11–style Notepad clone written in Rust (egui/eframe).

Features: tabs, open/save/save as, find/replace, go to line, time/date (F5), word wrap, zoom, status bar, dark/light theme, and session restoration.

    cargo run --release [file ...]

On macOS, File, Edit and View are in the system menu bar. Shortcuts include ⌘N/⌘T for a new tab, ⌘O to open, ⌘S to save, ⇧⌘S to save as, ⌘W to close a tab, ⌘F to find, ⌘G or F3 to find next, ⌥⌘F to replace, ⌘L to go to a line, and ⌘+/⌘-/⌘0 to zoom. ⌘H hides Notepad and ⌘Q quits.

Open tabs and their unsaved text are cached periodically and when Notepad closes, then restored on the next launch. Closing the app does not save changes to the original files; use Save or Save As for that. Cached text is not merged with external file changes, so saving a restored tab can overwrite changes made by another app. Closing an individual modified tab still asks whether to save it. A forced termination can lose the last few seconds of edits.

The cache is stored unencrypted in `~/Library/Application Support/Notepad/session.json` on macOS, so deleting it also deletes any unsaved cached changes. Only one Notepad instance can use the cache at a time; use tabs for multiple files. If the cache cannot be read or written, Notepad reports the error rather than silently discarding it.
