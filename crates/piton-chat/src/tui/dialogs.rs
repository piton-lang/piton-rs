//! The dialog that is open, the menu bar, and what each tab of a dialog
//! keeps.

use std::collections::HashMap;

use super::menu::MenuState;
use super::overlay::Overlay;

#[derive(Default)]
pub struct Dialogs {
    pub overlay: Option<Overlay>,
    /// The menu bar and its open menu.
    pub menu: MenuState,
    /// The search and the selection of each tab of a dialog, by tab label.
    pub tab_memory: HashMap<String, (String, usize)>,
}

impl Dialogs {
    /// Shows a problem at a field of the open form.
    pub fn fail_form(&mut self, field: &str, why: String) {
        if let Some(Overlay::Form(form)) = &mut self.overlay {
            form.fail(Some(field), why);
        }
    }

    /// Closes the busy overlay with the title. False when the user opened
    /// another overlay.
    pub fn close_busy(&mut self, title: &str) -> bool {
        if matches!(&self.overlay, Some(Overlay::Busy(b)) if b.title == title) {
            self.overlay = None;
        }
        self.overlay.is_none()
    }

    /// Keeps the search and the selection of the tab that shows.
    pub fn remember_tab(&mut self) {
        if let Some(Overlay::Picker(picker)) = &self.overlay {
            if let Some(label) = picker.tabs.get(picker.tab) {
                self.tab_memory.insert(label.to_string(), (picker.filter.clone(), picker.selected));
            }
        }
    }

    /// Gives the tab that shows its kept search and selection.
    pub fn restore_tab(&mut self) {
        if let Some(Overlay::Picker(picker)) = &mut self.overlay {
            if let Some((filter, selected)) = picker.tabs.get(picker.tab).and_then(|label| self.tab_memory.get(*label)) {
                picker.filter = filter.clone();
                picker.selected = *selected;
            }
        }
    }
}
