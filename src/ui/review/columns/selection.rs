use crate::import::scan::{
    Area,
    guided::{self, Block, Sheet},
};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    Product,
    Order,
    Special,
}

// A click chooses two detected dividers. A drag supplies the bounds even
// when the page has no visible rules, in upright page pixels.
#[derive(Clone, Copy)]
pub(super) enum Pick {
    Column(u32),
    Draw(Area),
}

#[derive(Clone, Default)]
pub(super) struct Group {
    columns: [Option<Range<u32>>; 3],
    top: u32,
    bottom: u32,
    pub rows: String,
    pub skip_heading: bool,
    pub drawn: bool,
}

impl Group {
    pub fn area(&self, field: Field) -> Option<Area> {
        let column = self.columns[field as usize].as_ref()?;
        Some(Area {
            x: column.start,
            y: self.top,
            w: column.end - column.start,
            h: self.bottom - self.top,
        })
    }

    pub fn clear_special(&mut self) {
        self.columns[Field::Special as usize] = None;
    }

    pub fn detected_rows(&mut self, sheet: &Sheet) {
        self.skip_heading &= sheet.y.len() > 2;
        let first = usize::from(self.skip_heading);
        if sheet.y.len() >= 2 {
            self.top = sheet.y[first];
            self.bottom = *sheet.y.last().unwrap();
            self.rows = (sheet.y.len() - first - 1).to_string();
            self.drawn = false;
        }
    }

    fn set(&mut self, sheet: &Sheet, field: Field, pick: Pick) -> Result<(), String> {
        let span = match pick {
            Pick::Column(x) => {
                let pair = sheet
                    .x
                    .windows(2)
                    .find(|p| p[0] <= x && x < p[1])
                    .ok_or("No dividers here. Drag across the column instead.")?;
                pair[0]..pair[1]
            }
            Pick::Draw(area) => {
                if !area.fits(sheet.image.width(), sheet.image.height()) {
                    return Err("Keep the selection inside the page.".into());
                }
                area.x..area.x + area.w
            }
        };
        if span.end - span.start < 16 {
            return Err("Select the full width of the column.".into());
        }
        for (i, used) in self.columns.iter().enumerate() {
            if i != field as usize
                && used
                    .as_ref()
                    .is_some_and(|r| r.start < span.end && span.start < r.end)
            {
                return Err("These columns overlap. Choose a separate column.".into());
            }
        }
        if field == Field::Product {
            if let Pick::Draw(area) = pick
                && area.h >= 16
            {
                self.top = area.y;
                self.bottom = area.y + area.h;
                self.drawn = true;
                // Only suggest a count when the product range spans real row
                // rulings. The user can override it for irregular tables.
                self.rows = guided::suggested_rows(sheet, area)
                    .map(|n| n.to_string())
                    .unwrap_or_default();
            } else if sheet.y.len() >= 2 {
                self.detected_rows(sheet);
            } else {
                return Err("Drag over Product from the first item to the last.".into());
            }
        } else if self.area(Field::Product).is_none() {
            return Err("Select Product first.".into());
        }
        self.columns[field as usize] = Some(span);
        Ok(())
    }

    pub fn block(&self) -> Result<Block, String> {
        let product = self
            .area(Field::Product)
            .ok_or("Select Product on the page.")?;
        let order = self.area(Field::Order).ok_or("Select Order on the page.")?;
        let rows = self
            .rows
            .trim()
            .parse()
            .ok()
            .filter(|&n| n > 0)
            .ok_or("Enter the number of product rows.")?;
        Ok(Block {
            product,
            order,
            special: self.area(Field::Special),
            rows,
        })
    }
}

pub(super) struct Selection {
    pub groups: Vec<Group>,
    pub index: usize,
    pub field: Option<Field>,
}

impl Selection {
    pub fn new() -> Self {
        // A missing heading can be the very reason this page needs help.
        // Always include the top row until the user identifies a heading.
        Self {
            groups: vec![Group::default()],
            index: 0,
            field: Some(Field::Product),
        }
    }

    pub fn current(&self) -> &Group {
        &self.groups[self.index]
    }

    pub fn proposed(&self, sheet: &Sheet, pick: Pick) -> Result<Group, String> {
        let mut group = self.current().clone();
        let field = self.field.ok_or("Choose the field you want to change.")?;
        group.set(sheet, field, pick)?;
        Ok(group)
    }

    pub fn select(&mut self, group: Group) {
        self.groups[self.index] = group;
        self.field = self
            .current()
            .area(Field::Order)
            .is_none()
            .then_some(Field::Order);
    }

    pub fn switch(&mut self, index: usize) {
        self.index = index;
        let group = self.current();
        self.field = [Field::Product, Field::Order]
            .into_iter()
            .find(|&f| group.area(f).is_none());
    }

    pub fn add(&mut self) {
        let skip_heading = self.current().skip_heading;
        self.groups.push(Group {
            skip_heading,
            ..Default::default()
        });
        self.switch(self.groups.len() - 1);
    }

    pub fn remove(&mut self) {
        if self.groups.len() == 1 {
            *self = Self::new();
        } else {
            self.groups.remove(self.index);
            self.switch(self.index.min(self.groups.len() - 1));
        }
    }

    pub fn blocks(&self, sheet: &Sheet) -> Result<Vec<Block>, String> {
        let blocks = self
            .groups
            .iter()
            .map(Group::block)
            .collect::<Result<Vec<_>, _>>()?;
        guided::validate(sheet, &blocks)?;
        Ok(blocks)
    }
}
