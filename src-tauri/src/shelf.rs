//! The file shelf. It keeps paths only and never moves or copies the files.

use std::{path::Path, process::Command};

use serde::Serialize;
use tauri::State;

use crate::{
    AppState,
    error::{Error, Result},
    win::{shell_icon, shell_open},
};

#[derive(Debug, Serialize)]
pub struct ShelfItem {
    path: String,
    name: String,
    folder: bool,
    /// The file was moved or deleted since it was added.
    missing: bool,
}

pub fn display_name(path: &str) -> String {
    Path::new(path).file_name().map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

#[tauri::command(async)]
pub fn list_shelf(state: State<AppState>) -> Result<Vec<ShelfItem>> {
    let items = state.db.shelf_list()?.into_iter().map(|path| {
        let info = std::fs::metadata(&path);
        ShelfItem {
            name: display_name(&path),
            folder: info.as_ref().is_ok_and(|m| m.is_dir()),
            missing: info.is_err(),
            path,
        }
    });
    Ok(items.collect())
}

#[tauri::command(async)]
pub fn add_to_shelf(state: State<AppState>, paths: Vec<String>) -> Result<()> {
    state.db.shelf_add(&paths)
}

#[tauri::command(async)]
pub fn remove_from_shelf(state: State<AppState>, path: String) -> Result<()> {
    state.db.shelf_remove(&path)
}

#[tauri::command(async)]
pub fn clear_shelf(state: State<AppState>) -> Result<()> {
    state.db.shelf_clear()
}

#[tauri::command(async)]
pub fn open_path(path: String) -> Result<()> {
    if !Path::new(&path).exists() {
        return Err(Error::msg("That file is no longer there"));
    }
    shell_open(&path)
}

#[tauri::command(async)]
pub fn reveal_path(path: String) -> Result<()> {
    use std::os::windows::process::CommandExt;
    // Explorer parses this argument itself, so it needs its own quoting.
    Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn()?;
    Ok(())
}

/// A picture preview for images and videos, otherwise the file's icon.
#[tauri::command(async)]
pub fn file_icon(state: State<AppState>, path: String) -> Result<String> {
    state.shell.run(move || shell_icon(&path, 96, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fall_back_to_the_path() {
        assert_eq!(display_name("C:\\Users\\me\\notes.txt"), "notes.txt");
        assert_eq!(display_name("C:\\"), "C:\\");
    }
}
