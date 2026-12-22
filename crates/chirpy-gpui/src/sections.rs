//! A grid in sections, of which only the rows in view are laid out: the
//! emoji and sticker pickers, where every category is one scroll away
//! instead of behind a tab of its own.

use std::cell::Cell;
use std::hash::{Hash as _, Hasher as _};

use gpui::{ListAlignment, ListOffset, ListState, Pixels};

/// How far past the grid's edges rows stay laid out.
const OVERDRAW: f32 = 200.;

/// The cells of a row before the grid has been measured.
pub(crate) const FIRST_COLUMNS: usize = 8;

/// One row of the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    /// A section's name.
    Header(usize),
    /// A section's cells `from..to`; none of them for a section that holds
    /// nothing, whose row says so.
    Cells {
        section: usize,
        from: usize,
        to: usize,
    },
}

/// The rows of sections holding `lens` cells each, `columns` to a row.
pub(crate) fn rows(lens: &[usize], columns: usize, headers: bool) -> Vec<Row> {
    let columns = columns.max(1);
    let mut rows = Vec::new();
    for (section, &len) in lens.iter().enumerate() {
        if headers {
            rows.push(Row::Header(section));
        }
        if len == 0 && headers {
            rows.push(Row::Cells {
                section,
                from: 0,
                to: 0,
            });
        }
        rows.extend((0..len).step_by(columns).map(|from| Row::Cells {
            section,
            from,
            to: (from + columns).min(len),
        }));
    }
    rows
}

/// The scrolling of one such grid.
pub(crate) struct Sections {
    pub(crate) list: ListState,
    /// What the list was last laid out for: a different grid starts over.
    shape: Cell<u64>,
    /// Whether that grid had headers and how many columns, which decide
    /// whether a changed grid keeps its place.
    kept: Cell<(bool, usize)>,
    /// The section to bring to the top at the next layout.
    wanted: Cell<Option<usize>>,
}

impl Default for Sections {
    fn default() -> Self {
        Self {
            list: ListState::new(0, ListAlignment::Top, gpui::px(OVERDRAW)),
            shape: Cell::new(0),
            kept: Cell::new((false, 0)),
            wanted: Cell::new(None),
        }
    }
}

impl Sections {
    /// Brings a section to the top the next time the grid is laid out.
    pub(crate) fn show(&self, section: usize) {
        self.wanted.set(Some(section));
    }

    /// How many cells fit a row, once the grid has been drawn.
    pub(crate) fn columns(&self, cell: Pixels, gap: Pixels) -> Option<usize> {
        let width = self.list.viewport_bounds().size.width;
        (width > gpui::px(0.)).then(|| (((width + gap) / (cell + gap)).floor() as usize).max(1))
    }

    /// The rows to draw. A grid that changed starts at its top, except that
    /// sections gaining or losing a cell keep the place they were read at.
    pub(crate) fn lay_out(&self, lens: &[usize], columns: usize, headers: bool) -> Vec<Row> {
        let rows = rows(lens, columns, headers);
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (lens, columns, headers).hash(&mut hasher);
        let shape = hasher.finish();
        if self.shape.replace(shape) != shape {
            let place = self.list.logical_scroll_top();
            self.list.reset(rows.len());
            if self.kept.replace((headers, columns)) == (true, columns) && headers {
                self.list.scroll_to(place);
            }
        }
        if let Some(section) = self.wanted.take()
            && let Some(item_ix) = rows
                .iter()
                .position(|row| matches!(row, Row::Header(at) if *at == section))
        {
            self.list.scroll_to(ListOffset {
                item_ix,
                offset_in_item: gpui::px(0.),
            });
        }
        rows
    }

    /// The section at the top of the grid.
    pub(crate) fn top(&self, rows: &[Row]) -> Option<usize> {
        match rows.get(self.list.logical_scroll_top().item_ix)? {
            Row::Header(section) | Row::Cells { section, .. } => Some(*section),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_follow_each_other_under_their_names() {
        assert_eq!(
            rows(&[3, 0, 5], 4, true),
            [
                Row::Header(0),
                Row::Cells {
                    section: 0,
                    from: 0,
                    to: 3
                },
                Row::Header(1),
                // Nothing in it: one row, which says so.
                Row::Cells {
                    section: 1,
                    from: 0,
                    to: 0
                },
                Row::Header(2),
                Row::Cells {
                    section: 2,
                    from: 0,
                    to: 4
                },
                Row::Cells {
                    section: 2,
                    from: 4,
                    to: 5
                },
            ]
        );
    }

    #[test]
    fn search_results_are_one_grid_without_names() {
        assert_eq!(
            rows(&[5], 4, false),
            [
                Row::Cells {
                    section: 0,
                    from: 0,
                    to: 4
                },
                Row::Cells {
                    section: 0,
                    from: 4,
                    to: 5
                },
            ]
        );
        assert!(rows(&[0], 4, false).is_empty());
        // A grid too narrow to measure still holds a cell a row.
        assert_eq!(rows(&[2], 0, false).len(), 2);
    }
}
