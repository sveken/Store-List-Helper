use super::{
    geometry::{self, Area},
    headings::{self, Columns, Header},
    native::Word,
};
use image::{GrayImage, imageops};

pub struct Layout {
    turn: u8,
    pitch: u32,
    rules: Vec<u32>,
    groups: Vec<Columns>,
}

pub struct Cell {
    pub group: usize,
    pub row: usize,
    pub product: Area,
    pub size: Option<Area>,
    pub code: Option<Area>,
    pub special: Option<Area>,
    pub order: Area,
}

pub struct Grid {
    pub image: GrayImage,
    pub layout: Layout,
    pub cells: Vec<Cell>,
    pub continued: bool,
    pub estimated_rows: bool,
}

impl Layout {
    fn compatible(&self, x: &[u32], pitch: u32) -> bool {
        if self.rules.len() != x.len() {
            return false;
        }
        // Feed position and page margins can change. Require all dividers
        // and the row spacing to agree after a single translation and scale.
        let last = x.len() - 1;
        let width = x[last] - x[0];
        let old_width = self.rules[last] - self.rules[0];
        let scale = width as f32 / old_width as f32;
        let matches = |reversed| {
            self.rules.iter().enumerate().all(|(i, a)| {
                let offset = if reversed {
                    x[last] - x[last - i]
                } else {
                    x[i] - x[0]
                };
                ((a - self.rules[0]) as f32 * scale - offset as f32).abs() <= pitch as f32 / 4.
            })
        };
        // Without headings a symmetric grid could just as easily be upside down.
        (0.85..=1.15).contains(&scale)
            && (self.pitch as f32 * scale - pitch as f32).abs() <= 3.
            && matches(false)
            && !matches(true)
    }

    // Refine each field at this row. On a bowed page the edges near the top
    // and bottom can be well away from their average position.
    fn cell(
        &self,
        image: &GrayImage,
        group: usize,
        row: usize,
        top: u32,
        bottom: u32,
        radius: u32,
    ) -> Result<Cell, String> {
        let cols = &self.groups[group];
        let edge = |x| geometry::refine(image, true, x, radius, top, bottom).unwrap_or(x);
        let area = |i: usize| {
            let x = edge(self.rules[i]);
            let right = edge(self.rules[i + 1]);
            let local = |n| {
                geometry::refine(
                    image,
                    false,
                    n,
                    self.pitch / 4,
                    x + 4,
                    right.saturating_sub(4),
                )
                .unwrap_or(n)
            };
            let (y, end) = if i == cols.order {
                (top, bottom)
            } else {
                (local(top), local(bottom))
            };
            let area = Area {
                x,
                y,
                w: right.saturating_sub(x),
                h: end.saturating_sub(y),
            };
            if area.w < 12 || area.h < 10 || !area.fits(image.width(), image.height()) {
                return Err("The column lines overlap.");
            }
            Ok(area)
        };
        Ok(Cell {
            row,
            group,
            order: area(cols.order)?,
            product: area(cols.product)?,
            size: cols.size.map(area).transpose()?,
            code: cols.code.map(area).transpose()?,
            special: cols.special.map(area).transpose()?,
        })
    }

    fn cells(
        &self,
        image: &GrayImage,
        top: u32,
        minimum_rows: usize,
        continued: bool,
    ) -> Result<(Vec<Cell>, bool), String> {
        let pitch = self.pitch;
        let radius = self
            .rules
            .windows(2)
            .map(|p| (p[1] - p[0]) / 2)
            .fold(40, u32::min);
        let mut cells = Vec::new();
        let mut count = None;
        let mut estimated_rows = false;
        for (group, cols) in self.groups.iter().enumerate() {
            let first = cells.len();
            let (l, r) = (self.rules[cols.order], self.rules[cols.order + 1]);
            let line = |mid| geometry::refine(image, false, mid, pitch / 5, l + 5, r - 5);
            let mut y = line(top).unwrap_or_else(|| {
                estimated_rows = true;
                top
            });
            let mut row = 0;
            while y + pitch <= image.height() + pitch / 5 {
                let bottom = match line(y + pitch) {
                    Some(bottom) => bottom,
                    None if row < minimum_rows => {
                        estimated_rows = true;
                        y + pitch
                    }
                    None => break,
                };
                if bottom >= image.height() {
                    break;
                }
                row += 1;
                cells.push(self.cell(image, group, row, y, bottom, radius)?);
                y = bottom;
            }
            if row < minimum_rows || count.is_some_and(|expected| expected != row) {
                return Err(
                    "The grid is incomplete or the row counts differ between columns.".into(),
                );
            }
            // A long break can leave a clean run in the middle of a table.
            // Don't silently discard rows if both Order borders continue.
            let extends = |area: Area, from: u32, to: u32| {
                to.saturating_sub(from) >= pitch / 2
                    && [area.x, area.x + area.w]
                        .into_iter()
                        .all(|x| geometry::refine(image, true, x, pitch / 6, from, to).is_some())
            };
            let start = cells[first].order;
            let end = cells.last().unwrap().order;
            if (continued
                && extends(
                    start,
                    start.y.saturating_sub(pitch),
                    start.y.saturating_sub(4),
                ))
                || extends(end, y + 4, (y + pitch).min(image.height()))
            {
                return Err("The Order column extends beyond the readable rows.".into());
            }
            count = Some(row);
        }
        Ok((cells, estimated_rows))
    }
}

fn flipped(axis: &[u32], dim: u32) -> Vec<u32> {
    axis.iter().rev().map(|v| dim - 1 - v).collect()
}

pub fn locate(
    raw: GrayImage,
    prior: Option<&Layout>,
    mut read: impl FnMut(&GrayImage) -> Result<Vec<Word>, String>,
) -> Result<Grid, String> {
    let image = geometry::straighten(raw);
    // Rows can be short on a page with wide margins. Once the table is
    // located, require more coverage to distinguish dividers from handwriting.
    let horizontal = geometry::rules(&image, false, 0, image.width(), 34);
    let vertical = geometry::rules(&image, true, 0, image.height(), 34);
    let other_y = flipped(&horizontal, image.height());
    let other_x = flipped(&vertical, image.width());
    let mut candidates = Vec::new();
    for (turn, rows) in [
        (0, &horizontal),
        (3, &other_x),
        (2, &other_y),
        (1, &vertical),
    ] {
        if let Some((top, pitch, n)) = geometry::row_pitch(rows) {
            let above = rows
                .iter()
                .rev()
                .copied()
                .find(|&y| y < top)
                .filter(|&y| (pitch / 2..2 * pitch).contains(&(top - y)));
            candidates.push((turn, top, pitch, n, above));
        }
    }
    candidates.sort_by_key(|&(turn, _, _, n, _)| {
        (prior.is_some_and(|p| p.turn != turn), std::cmp::Reverse(n))
    });
    let mut found_table = false;
    let mut unclear = false;
    for (turn, top, pitch, n, above) in candidates {
        let rotated = match turn {
            0 => None,
            1 => Some(imageops::rotate90(&image)),
            2 => Some(imageops::rotate180(&image)),
            _ => Some(imageops::rotate270(&image)),
        };
        let upright = rotated.as_ref().unwrap_or(&image);
        let bottom = (top + pitch * n as u32).min(upright.height());
        let x = geometry::rules(upright, true, top, bottom, 50);
        if !(3..=96).contains(&x.len()) {
            continue;
        }
        found_table = true;
        let previous = prior.filter(|p| p.compatible(&x, pitch));
        let expected = previous.map(|p| p.groups.len());
        let mut header = headings::identify(upright, &x, top, pitch, expected, &mut read)?;
        // A taller or shorter heading can fall just outside the run of
        // evenly spaced rows. Only use it with explicit column titles.
        let (first_row, rows) = if matches!(header, Header::Found(_)) {
            (top + pitch, n - 1)
        } else {
            if matches!(header, Header::Absent)
                && let Some(y) = above
            {
                header = headings::identify(upright, &x, y, top - y, expected, &mut read)?;
            }
            (top, n)
        };
        let (groups, continued) = match header {
            Header::Found(groups) => (groups, false),
            Header::Absent => {
                let Some(previous) = previous else {
                    continue;
                };
                (previous.groups.clone(), true)
            }
            Header::Unclear => {
                unclear = true;
                continue;
            }
        };
        let layout = Layout {
            turn,
            pitch,
            rules: x,
            groups,
        };
        let (cells, estimated_rows) = layout.cells(upright, first_row, rows, continued)?;
        return Ok(Grid {
            image: rotated.unwrap_or(image),
            layout,
            cells,
            continued,
            estimated_rows,
        });
    }
    if !found_table {
        Err("Could not follow the table lines.".into())
    } else if prior.is_some() && !unclear {
        Err("Could not match the columns to the previous page.".into())
    } else {
        Err("Could not verify the Order column for every block.".into())
    }
}
