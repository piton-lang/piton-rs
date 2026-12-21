//! Where the last frame put each part, the keyboard focus and the
//! selection in the conversation.

use ratatui::layout::Rect;

/// The keyboard focus: the composer, or a view that opened on demand.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Focus {
    Composer,
    /// A list view: changes, activity, resume or the specification.
    Panel,
    /// The Guidance view.
    Inspector,
}

/// A drag selection in the conversation: absolute line and column.
#[derive(Clone, Copy, Debug)]
pub struct Drag {
    pub from: (usize, usize),
    pub to: (usize, usize),
    pub moved: bool,
}

/// Where the last frame put each part, for the mouse.
#[derive(Default, Clone)]
pub struct Areas {
    pub transcript: Rect,
    pub panel: Rect,
    pub composer: Rect,
    pub top: usize,
    /// Areas that a click runs a command in, with the command.
    pub keys: Vec<(Rect, String)>,
    /// The tabs of the open view, for the mouse.
    pub tabs: Vec<Rect>,
}

pub struct Layout {
    pub focus: Focus,
    /// The selected entry of the conversation.
    pub selected: Option<usize>,
    pub drag: Option<Drag>,
    pub areas: Areas,
    pub mouse: bool,
    /// The height of the conversation in the last frame.
    pub page: usize,
}

impl Layout {
    /// The width for a diff in the conversation.
    pub fn page_width(&self) -> usize {
        (self.areas.transcript.width as usize).max(40)
    }

    /// The absolute line and column under a point of the conversation.
    pub fn point(&self, column: u16, row: u16) -> Option<(usize, usize)> {
        let area = self.areas.transcript;
        if column < area.x || column >= area.x + area.width || row < area.y || row >= area.y + area.height {
            return None;
        }
        Some((self.areas.top + (row - area.y) as usize, (column - area.x) as usize))
    }
}

impl Default for Layout {
    fn default() -> Layout {
        Layout { focus: Focus::Composer, selected: None, drag: None, areas: Areas::default(), mouse: true, page: 20 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_maps_to_the_line_and_column_of_the_conversation() {
        let mut layout = Layout::default();
        layout.areas.transcript = Rect { x: 2, y: 3, width: 10, height: 5 };
        layout.areas.top = 100;
        assert_eq!(layout.point(4, 5), Some((102, 2)));
        assert_eq!(layout.point(1, 5), None);
        assert_eq!(layout.point(4, 8), None);
        assert_eq!(layout.page_width(), 40);
    }
}
