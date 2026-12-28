use super::{dialogs, theme::*, window_handle};
use crate::{export, export::email::EmailError, report::Page, winprint};
use eframe::egui::{Context, Modal, ViewportCommand};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

// Only the UI thread may open a save dialog or hand a PDF to mail. A cancelled
// or timed-out worker has no destination and cannot publish a late result.
pub(super) struct PdfExport {
    result: Receiver<Result<Option<Vec<u8>>, String>>,
    cancel: Arc<AtomicBool>,
    deadline: Instant,
    closing: bool,
    email_delivery: Option<String>,
    fallback: Option<(String, Vec<u8>)>,
}

impl PdfExport {
    pub(super) fn start(pages: Vec<Page>, email_delivery: Option<String>) -> Result<Self, String> {
        let (sender, result) = mpsc::channel();
        let cancel = Arc::<AtomicBool>::default();
        let flag = cancel.clone();
        std::thread::Builder::new()
            .name("A4 PDF export".into())
            .spawn(move || {
                let _ = sender.send(winprint::render_pdf(&pages, &flag));
            })
            .map_err(|e| format!("Could not start PDF export. {e}"))?;
        Ok(Self {
            result,
            cancel,
            deadline: Instant::now() + Duration::from_secs(90),
            closing: false,
            email_delivery,
            fallback: None,
        })
    }

    pub(super) fn show(
        &mut self,
        ctx: &Context,
        frame: &eframe::Frame,
    ) -> Option<Result<String, String>> {
        if let Some((error, pdf)) = &self.fallback {
            let (close, save) = dialogs::confirm(
                ctx,
                "Email unavailable",
                &format!("{error} Save the PDF to attach it manually."),
                "Save PDF…",
            );
            if save {
                return Some(save_as(frame, pdf));
            }
            return close.then(|| Err(error.clone()));
        }
        let cancelling = self.cancel.load(Ordering::Relaxed);
        let mut cancel = false;
        let modal = Modal::new("creating-pdf".into())
            .frame(card())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    if cancelling {
                        ui.label(strong("Cancelling PDF export…", 16.));
                    } else {
                        ui.label(strong("Preparing A4 PDF…", 16.));
                        ui.add_space(22.);
                        cancel = ui.button("Cancel").clicked();
                    }
                });
            });
        let closing = ctx.input(|i| i.viewport().close_requested());
        self.closing |= closing;
        if !cancelling && (cancel || modal.should_close() || closing) {
            self.cancel.store(true, Ordering::Relaxed);
            self.deadline = self.deadline.min(Instant::now() + Duration::from_secs(10));
        }
        let pdf = match self.result.try_recv() {
            Ok(Ok(Some(pdf))) if !self.cancel.load(Ordering::Relaxed) => pdf,
            Ok(Ok(_)) => {
                if self.closing && !closing {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                return Some(Ok("PDF export cancelled".into()));
            }
            Ok(Err(error)) => return Some(Err(error)),
            Err(TryRecvError::Empty) => {
                // Allow the worker to release the spool job and temporary
                // file before exiting, with a limit for a stuck driver.
                if closing {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                }
                if Instant::now() >= self.deadline {
                    return Some(Err(
                        "PDF export timed out. Check the Microsoft Print to PDF queue.".into(),
                    ));
                }
                ctx.request_repaint_after(Duration::from_millis(100));
                return None;
            }
            Err(TryRecvError::Disconnected) => {
                return Some(Err("PDF export stopped. Please try again.".into()));
            }
        };
        let Some(delivery) = &self.email_delivery else {
            return Some(save_as(frame, &pdf));
        };
        match window_handle(frame)
            .map_err(EmailError::Unavailable)
            .and_then(|owner| export::email::compose(owner, delivery, &pdf))
        {
            Ok(true) => Some(Ok("PDF passed to your email app".into())),
            Ok(false) => Some(Ok("Email cancelled".into())),
            Err(EmailError::Cleanup(error)) => Some(Err(error)),
            Err(EmailError::Unavailable(error)) => {
                self.fallback = Some((error, pdf));
                ctx.request_repaint();
                None
            }
        }
    }
}

impl Drop for PdfExport {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn save_as(frame: &eframe::Frame, pdf: &[u8]) -> Result<String, String> {
    Ok(match export::save_pdf_as(window_handle(frame)?, pdf)? {
        Some(path) => format!("PDF saved to {}", path.display()),
        None => "PDF export cancelled".into(),
    })
}

#[cfg(test)]
mod tests;
