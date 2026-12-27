mod paste;
mod screen;
pub(super) use paste::PasteOrder;
#[cfg(test)]
mod tests;

use super::{App, Dialog, Editor, ReviewUi, Step, theme::*, window_handle};
use crate::{
    import::{self, Parsed, ParsedOrder, ProductNames, product_names},
    model::{Product, Workspace},
    winopen,
};
use eframe::egui::{self, Align, Context, Layout};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
};

enum Update {
    Progress(String),
    Finished(Box<Batch>),
}

#[derive(Default)]
pub(super) struct Inbox {
    loading: Option<Receiver<Update>>,
    progress: String,
    cancelled: Arc<AtomicBool>,
    errors: Vec<String>,
}

#[derive(Default)]
pub(super) struct Batch {
    template: Option<Workspace>,
    orders: Vec<(String, ParsedOrder)>,
    errors: Vec<String>,
}

impl Batch {
    fn read(
        paths: Vec<PathBuf>,
        mut catalogue: ProductNames,
        tx: &mpsc::Sender<Update>,
        cancelled: &AtomicBool,
    ) -> Self {
        let mut batch = Self::default();
        let total = paths.len();
        let mut bytes = 0;
        for (index, path) in paths.into_iter().enumerate() {
            let progress = |page: u32, count: u32| {
                if cancelled.load(Ordering::Relaxed) {
                    return Err("Import cancelled.".into());
                }
                let page = if count > 0 {
                    format!("  ·  Page {page} of {count}")
                } else {
                    String::new()
                };
                let message = format!("Reading file {} of {total}{page}", index + 1);
                tx.send(Update::Progress(message))
                    .map_err(|_| "Import closed.".to_owned())
            };
            if progress(0, 0).is_err() {
                break;
            }
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            match import::read_file(&path, progress) {
                Ok(Parsed::Template(template)) => {
                    if batch.template.replace(template).is_some() {
                        return Self {
                            errors: vec![
                                "Choose one template at a time. No files imported.".into(),
                            ],
                            ..Self::default()
                        };
                    }
                }
                Ok(Parsed::Order(order)) => {
                    bytes += order
                        .pages
                        .iter()
                        .map(import::scan::Page::bytes)
                        .sum::<usize>();
                    if bytes > import::scan::QUEUE_LIMIT {
                        return Self {
                            errors: vec![
                                "Too much scan data. Choose fewer files. No files imported.".into(),
                            ],
                            ..Self::default()
                        };
                    }
                    batch.orders.push((name, order));
                }
                Err(reason) => batch.errors.push(format!("{name} — {reason}")),
            }
        }
        if bytes == 0 || cancelled.load(Ordering::Relaxed) {
            return batch;
        }
        // A setup workbook can be selected after the scans in the same batch.
        if let Some(template) = &batch.template {
            catalogue = product_names(&template.products);
        }
        let progress = Update::Progress("Checking unmatched product names…".into());
        if tx.send(progress).is_err() {
            return batch;
        }
        for (_, order) in &mut batch.orders {
            if cancelled.load(Ordering::Relaxed) {
                break;
            }
            if let Err(reason) =
                import::scan::retry_names(order, &catalogue, || cancelled.load(Ordering::Relaxed))
            {
                order.warnings.push(format!(
                    "Could not finish rereading product names. Check the scan. {reason}"
                ));
            }
        }
        batch
    }
}

impl Inbox {
    pub fn busy(&self) -> bool {
        self.loading.is_some()
    }

    fn start(&mut self, ctx: &Context, paths: Vec<PathBuf>, products: &[Product]) {
        if paths.is_empty() {
            return;
        }
        if paths.len() > 32 {
            self.errors.push("Choose up to 32 files at once.".into());
            return;
        }
        if self.busy() {
            self.errors
                .push("Still reading files. Drop the new files again when finished.".into());
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.progress = "Reading files locally…".into();
        self.cancelled = Arc::default();
        let cancelled = self.cancelled.clone();
        let ctx = ctx.clone();
        let catalogue = product_names(products);
        let worker = std::thread::Builder::new()
            .name("import".into())
            .spawn(move || {
                let batch = Batch::read(paths, catalogue, &tx, &cancelled);
                if tx.send(Update::Finished(Box::new(batch))).is_ok() {
                    ctx.request_repaint();
                }
            });
        match worker {
            Ok(_) => self.loading = Some(rx),
            Err(error) => self
                .errors
                .push(format!("Could not start the file reader. {error}")),
        }
    }
}

impl App {
    pub(super) fn browse(&mut self, ctx: &Context, frame: &eframe::Frame) {
        self.step = Step::Import;
        match window_handle(frame).and_then(winopen::files) {
            Ok(paths) => self.inbox.start(ctx, paths, &self.data.products),
            Err(error) => self.inbox.errors.push(error),
        }
    }

    pub(super) fn receive_files(&mut self, ctx: &Context) {
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        if !dropped.is_empty() {
            self.step = Step::Import;
            let paths: Vec<_> = dropped
                .into_iter()
                .filter_map(|file| {
                    if file.path.is_none() {
                        self.inbox.errors.push(
                            "Save this attachment to a file first, then drop the file here.".into(),
                        );
                    }
                    file.path
                })
                .collect();
            self.inbox.start(ctx, paths, &self.data.products);
        }
        let Some(rx) = &self.inbox.loading else {
            return;
        };
        loop {
            match rx.try_recv() {
                Ok(Update::Progress(message)) => self.inbox.progress = message,
                Ok(Update::Finished(mut batch)) => {
                    self.inbox.loading = None;
                    if self.inbox.cancelled.load(Ordering::Relaxed) {
                        self.inbox
                            .errors
                            .push("Import cancelled. No files added.".into());
                        return;
                    }
                    self.inbox.errors.append(&mut batch.errors);
                    self.accept(ctx, *batch);
                    return;
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(150));
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    self.inbox.loading = None;
                    self.inbox
                        .errors
                        .push("The file reader stopped. No files were added.".into());
                    return;
                }
            }
        }
    }

    fn accept(&mut self, ctx: &Context, mut batch: Batch) {
        // Dropping the original setup workbook again must not clear learned matches.
        if !self.data.sample
            && batch.template.as_ref().is_some_and(|template| {
                template.products == self.data.products
                    && template.stores == self.data.stores
                    && template.lists == self.data.lists
            })
        {
            batch.template = None;
            if batch.orders.is_empty() {
                self.output_result = Some(Ok(
                    "This catalogue is already saved. Import just the orders.".into(),
                ));
            }
        }
        if batch.template.is_none() && batch.orders.is_empty() {
            return;
        }
        if batch.template.is_some()
            && (!self.data.imports.pending.is_empty()
                || (!self.data.sample && !self.data.orders.is_empty()))
        {
            self.inbox.errors.push("The catalogue is already set up. Import just the orders, or choose New day before replacing the catalogue. No files added.".into());
            return;
        }
        if batch.template.is_some() || self.data.sample {
            self.dialog = Some(Dialog::Setup(batch));
        } else if self.data.stores.is_empty() || self.data.products.is_empty() {
            self.inbox
                .errors
                .push("Set up the catalogue first, then add the orders again.".into());
        } else if self.queue(batch) {
            self.save(ctx);
        }
    }

    fn queue(&mut self, batch: Batch) -> bool {
        let mut changed = false;
        for (name, order) in batch.orders {
            if let Err(error) = self.data.imports.queue(name.clone(), order) {
                self.inbox.errors.push(format!("{name} — {error}"));
            } else {
                changed = true;
            }
        }
        changed
    }

    pub(super) fn confirm_setup(&mut self, ctx: &Context, batch: &mut Batch) -> (bool, bool) {
        let mut confirm = false;
        let mut close = false;
        let replace =
            !self.data.sample && (!self.data.products.is_empty() || !self.data.stores.is_empty());
        let modal = egui::Modal::new("setup".into()).frame(card()).show(ctx, |ui| {
            ui.set_width(475.0);
            if let Some(template) = &batch.template {
                ui.heading(if replace { "Replace the saved catalogue?" } else { "Set up from this Excel template?" });
                ui.label(catalogue_counts(template));
                ui.label(template.stores.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join("  ·  "));
                ui.separator();
                if replace {
                    ui.label("You already have a catalogue. Replacing it removes your current stores, products, lists and saved matches. For a normal day, cancel and import only the order files.");
                } else {
                    ui.label("The app will remember these stores, products and lists. Next time, import just the orders.");
                }
                ui.label(caption("The original workbook stays unchanged."));
            } else {
                ui.heading("Use the sample catalogue?");
                ui.label("This clears the example quantities and keeps the fictional stores and products. To set up your own catalogue, cancel and import your Excel template first.");
            }
            if !batch.orders.is_empty() {
                ui.label(caption(format!("Orders to review    {}", batch.orders.len())));
            }
            ui.separator();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let action = match (batch.template.is_some(), replace) {
                    (false, _) => "Use sample catalogue",
                    (true, true) => "Replace catalogue",
                    (true, false) => "Use template",
                };
                confirm = ui.add_enabled(self.save_error.is_none(), primary(action)).clicked();
                close = ui.button("Cancel").clicked();
            });
        });
        if confirm {
            self.archive_reason = Some("Before catalogue setup");
            if let Some(mut template) = batch.template.take() {
                if !self.data.sample {
                    template.delivery = std::mem::take(&mut self.data.delivery);
                }
                self.data = template;
            } else {
                self.data.orders.clear();
                self.data.delivery.clear();
                self.data.sample = false;
            }
            self.queue(std::mem::take(batch));
            self.editor = Editor::default();
            self.review = ReviewUi::default();
        }
        (confirm || close || modal.should_close(), confirm)
    }

    pub(super) fn confirm_remove(&mut self, ctx: &Context, index: usize) -> (bool, bool) {
        let (close, remove) = super::dialogs::confirm(
            ctx,
            "Remove this import?",
            "This removes the waiting order and any edits to it. The original file stays unchanged.",
            "Remove",
        );
        if remove {
            self.data.imports.pending.remove(index);
            self.review = ReviewUi::default();
        }
        (close, remove)
    }
}

fn catalogue_counts(data: &Workspace) -> String {
    let packing = data.packing_lists().count();
    let totals = data.lists.len() - packing;
    format!(
        "{} stores    ·    {} products    ·    {packing} packing    ·    {totals} totals",
        data.stores.len(),
        data.products.len()
    )
}
