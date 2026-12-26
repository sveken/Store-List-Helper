use super::{
    geometry::{self, Area},
    native::Word,
};
use image::{GrayImage, imageops};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Columns {
    product: usize,
    size: Option<usize>,
    code: Option<usize>,
    special: Option<usize>,
    order: usize,
}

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
}

fn headings(x: &[u32], words: &[Word]) -> Vec<String> {
    x.windows(2)
        .map(|pair| {
            let mut text = String::new();
            for word in words {
                let center = word.left + word.width * 0.5;
                if (pair[0] as f32..pair[1] as f32).contains(&center) {
                    text.extend(
                        word.text
                            .chars()
                            .filter(char::is_ascii_alphabetic)
                            .map(|c| c.to_ascii_lowercase()),
                    );
                }
            }
            text
        })
        .collect()
}

/// A quantity column always needs an explicit Order header. Never infer it
/// from column order, the presence of numbers or proximity to Need.
fn columns(names: &[String]) -> Option<Vec<Columns>> {
    let count = |title: &str| names.iter().filter(|s| *s == title).count();
    let orders = count("order");
    if orders == 0 || count("need") > orders || count("size") > orders {
        return None;
    }
    let mut groups = Vec::new();
    let mut start = 0;
    for (order, name) in names.iter().enumerate() {
        if name != "order" {
            continue;
        }
        let find = |titles: &[&str]| {
            (start..order)
                .rev()
                .find(|&i| titles.contains(&names[i].as_str()))
        };
        let size = find(&["size", "sze"]);
        let product =
            find(&["product", "item", "description", "name"]).or_else(|| size?.checked_sub(1))?;
        if product < start {
            return None;
        }
        groups.push(Columns {
            product,
            size,
            order,
            code: find(&["code", "sku"]),
            special: find(&["special", "onspecial"]),
        });
        start = order + 1;
    }
    if groups.iter().any(|c| c.special.is_some()) && groups.iter().any(|c| c.special.is_none()) {
        return None;
    }
    Some(groups)
}

impl Layout {
    fn compatible(&self, turn: u8, x: &[u32], pitch: u32) -> bool {
        self.turn == turn
            && self.pitch.abs_diff(pitch) <= 3
            && x.len() == self.rules.len()
            && self
                .rules
                .iter()
                .zip(x)
                .all(|(a, b)| a.abs_diff(*b) <= pitch / 3)
    }

    fn cells(
        &self,
        image: &GrayImage,
        top: u32,
        minimum_rows: usize,
        continued: bool,
    ) -> Result<Vec<Cell>, String> {
        let pitch = self.pitch;
        let mut cells = Vec::new();
        let mut count = None;
        for (group, cols) in self.groups.iter().enumerate() {
            let (l, r) = (self.rules[cols.order], self.rules[cols.order + 1]);
            let line = |mid| geometry::refine(image, false, mid, pitch / 5, l + 5, r - 5);
            let mut y = line(top).unwrap_or(top);
            let mut row = 0;
            while y + pitch <= image.height() + pitch / 5 {
                let bottom = match line(y + pitch) {
                    Some(bottom) => bottom,
                    None if row < minimum_rows => y + pitch,
                    None => break,
                };
                if bottom >= image.height() {
                    break;
                }
                if row > 0 || continued {
                    let area = |i: usize| {
                        let edge = |x| {
                            geometry::refine(
                                image,
                                true,
                                x,
                                (pitch / 5).min(8),
                                y.saturating_sub(pitch),
                                bottom + pitch,
                            )
                            .unwrap_or(x)
                        };
                        let x = edge(self.rules[i]);
                        let right = edge(self.rules[i + 1]);
                        let local = |n| {
                            geometry::refine(
                                image,
                                false,
                                n,
                                pitch / 4,
                                x + 4,
                                right.saturating_sub(4),
                            )
                            .unwrap_or(n)
                        };
                        let (t, b) = if i == cols.order {
                            (y, bottom)
                        } else {
                            (local(y), local(bottom))
                        };
                        Area {
                            x,
                            y: t,
                            w: right.saturating_sub(x),
                            h: b.saturating_sub(t),
                        }
                    };
                    let cell = Cell {
                        row,
                        group,
                        order: area(cols.order),
                        product: area(cols.product),
                        size: cols.size.map(area),
                        code: cols.code.map(area),
                        special: cols.special.map(area),
                    };
                    for a in [
                        Some(cell.order),
                        Some(cell.product),
                        cell.size,
                        cell.code,
                        cell.special,
                    ]
                    .into_iter()
                    .flatten()
                    {
                        if a.w < 12 || a.h < 10 || !a.fits(image.width(), image.height()) {
                            return Err("The column lines overlap. Try a clearer scan.".into());
                        }
                    }
                    cells.push(cell);
                }
                y = bottom;
                row += 1;
            }
            if row < minimum_rows || count.is_some_and(|expected| expected != row) {
                return Err("The grid is incomplete or the columns have different row counts. Check the full page.".into());
            }
            count = Some(row);
        }
        Ok(cells)
    }
}

pub fn locate(
    raw: GrayImage,
    prior: Option<&Layout>,
    mut read: impl FnMut(&GrayImage) -> Result<Vec<Word>, String>,
) -> Result<Grid, String> {
    let image = geometry::straighten(raw);
    let (horizontal, vertical) = geometry::rules(&image);
    let flipped =
        |axis: &[u32], dim: u32| axis.iter().rev().map(|v| dim - 1 - v).collect::<Vec<_>>();
    let other_y = flipped(&horizontal, image.height());
    let other_x = flipped(&vertical, image.width());
    let mut candidates = Vec::new();
    for (turn, rows, x) in [
        (0, &horizontal, &vertical),
        (3, &other_x, &horizontal),
        (2, &other_y, &other_x),
        (1, &vertical, &other_y),
    ] {
        if let Some((top, pitch, n)) = geometry::row_pitch(rows)
            && (3..=96).contains(&x.len())
        {
            candidates.push((turn, x, top, pitch, n));
        }
    }
    candidates.sort_by_key(|&(turn, _, _, _, n)| {
        (prior.is_some_and(|p| p.turn != turn), std::cmp::Reverse(n))
    });
    for (turn, x, top, pitch, n) in candidates {
        let rotated = match turn {
            0 => None,
            1 => Some(imageops::rotate90(&image)),
            2 => Some(imageops::rotate180(&image)),
            _ => Some(imageops::rotate270(&image)),
        };
        let upright = rotated.as_ref().unwrap_or(&image);
        let start = top.saturating_sub(pitch / 2);
        let h = (2 * pitch).min(upright.height() - start);
        let band = imageops::crop_imm(upright, 0, start, upright.width(), h).to_image();
        let mut words = read(&band)?;
        words.retain(|w| {
            let y = w.top + w.height * 0.5 + start as f32;
            (top as f32..(top + pitch) as f32).contains(&y)
        });
        let names = headings(x, &words);
        let (groups, continued) = if let Some(groups) = columns(&names) {
            (groups, false)
        } else if let Some(previous) = prior
            && previous.compatible(turn, x, pitch)
            && !names
                .iter()
                .any(|s| ["order", "need", "size", "code", "special"].contains(&s.as_str()))
        {
            (previous.groups.clone(), true)
        } else {
            continue;
        };
        let layout = Layout {
            turn,
            pitch,
            rules: x.clone(),
            groups,
        };
        let cells = layout.cells(upright, top, n, continued)?;
        return Ok(Grid {
            image: rotated.unwrap_or(image),
            layout,
            cells,
            continued,
        });
    }
    Err("Could not verify the Order column in a ruled table. Check the headings and scan the complete form, or enter the order manually.".into())
}
