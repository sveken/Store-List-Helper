use crate::import::{ParsedOrder, scan::guided::Sheet};
use eframe::egui::Context;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::Duration,
};

pub(super) enum ResultPage {
    Prepared(Sheet),
    Scanned(ParsedOrder),
}

// Each attempt has its own receiver. Closing the picker or cancelling a
// scan makes it impossible for late results to change this or another page.
pub(super) struct Worker {
    result: Receiver<Result<ResultPage, String>>,
    cancel: Arc<AtomicBool>,
}

impl Worker {
    pub fn start(
        run: impl FnOnce(&AtomicBool) -> Result<ResultPage, String> + Send + 'static,
    ) -> Result<Self, String> {
        let (tx, result) = mpsc::channel();
        let cancel = Arc::<AtomicBool>::default();
        let flag = cancel.clone();
        std::thread::Builder::new()
            .name("scan selected columns".into())
            .spawn(move || {
                let _ = tx.send(run(&flag));
            })
            .map_err(|e| format!("Could not start the scanner. {e}"))?;
        Ok(Self { result, cancel })
    }

    pub fn poll(&self, ctx: &Context) -> Option<Result<ResultPage, String>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(75));
                None
            }
            Err(TryRecvError::Disconnected) => Some(Err("The scanner stopped. Try again.".into())),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
