mod install;
mod release;
mod settings;

pub use install::{Pending, Session};

use release::Release;
use settings::Settings;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::Sender,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const POLL: Duration = Duration::from_millis(150);

pub enum Status {
    Idle,
    Checking(JoinHandle<Result<Option<Release>, String>>),
    Current,
    Available(Release),
    Downloading {
        release: Release,
        progress: Arc<Progress>,
        job: JoinHandle<Result<Pending, String>>,
    },
    Restarting,
    Failed(String),
}

#[derive(Default)]
pub struct Progress {
    pub cancel: AtomicBool,
    pub received: AtomicU64,
}

pub struct Updater {
    path: PathBuf,
    settings: Settings,
    pub settings_error: Option<String>,
    pub status: Status,
    send: Sender<Pending>,
}

impl Updater {
    pub fn new(data: &Path, send: Sender<Pending>) -> Self {
        let path = data.join("updates.json");
        let (settings, settings_error) = match Settings::read(&path) {
            Ok(settings) => (settings, None),
            Err(e) => (Settings::disabled(), Some(e)),
        };
        Self {
            path,
            settings,
            settings_error,
            status: Status::Idle,
            send,
        }
    }

    pub fn automatic(&self) -> bool {
        self.settings.automatic
    }

    pub fn set_automatic(&mut self, enabled: bool) {
        let mut settings = self.settings;
        settings.automatic = enabled;
        self.settings_error = settings.save(&self.path).err();
        if self.settings_error.is_none() {
            self.settings = settings;
        }
    }

    pub fn check(&mut self) {
        if matches!(
            self.status,
            Status::Downloading { .. } | Status::Checking(_) | Status::Restarting
        ) {
            return;
        }
        self.status = match thread::Builder::new()
            .name("release-check".into())
            .spawn(release::check)
        {
            Ok(job) => Status::Checking(job),
            Err(e) => Status::Failed(format!("Could not start the update check. {e}")),
        };
    }

    pub fn download(&mut self) {
        let Status::Available(release) = &self.status else {
            return;
        };
        let progress = Arc::new(Progress::default());
        let worker = Arc::clone(&progress);
        let selected = release.clone();
        let job = thread::Builder::new()
            .name("update-download".into())
            .spawn(move || {
                let bytes = release::download(&selected, &worker.cancel, &worker.received)?;
                Pending::prepare(&selected.version, &bytes)
            });
        self.status = match job {
            Ok(job) => Status::Downloading {
                release: release.clone(),
                progress,
                job,
            },
            Err(e) => Status::Failed(format!("Could not start the download. {e}")),
        };
    }

    pub fn cancel(&self) {
        if let Status::Downloading { progress, .. } = &self.status {
            progress.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn scheduled_check(&mut self) -> Option<Duration> {
        // Another window may have opted out or already checked today.
        self.settings = match Settings::read(&self.path) {
            Ok(settings) => settings,
            Err(error) => {
                self.settings = Settings::disabled();
                self.settings_error = Some(error);
                return None;
            }
        };
        let delay = self.settings.next_check()?;
        if !delay.is_zero() {
            return Some(delay);
        }
        self.settings.record_attempt();
        if let Err(error) = self.settings.save(&self.path) {
            self.settings = Settings::disabled();
            self.settings_error = Some(error);
            return None;
        }
        self.check();
        Some(POLL)
    }

    // Polling keeps HTTP and signature verification away from egui and lets
    // an idle window sleep until its next scheduled check.
    pub fn poll(&mut self, can_install: bool) -> Option<Duration> {
        match &self.status {
            Status::Restarting => return None,
            Status::Checking(job) if !job.is_finished() => return Some(POLL),
            Status::Downloading { job, .. } if !job.is_finished() => return Some(POLL),
            _ => {}
        }
        self.status = match std::mem::replace(&mut self.status, Status::Idle) {
            Status::Checking(job) => match job.join() {
                Ok(Ok(Some(release))) => Status::Available(release),
                Ok(Ok(None)) => Status::Current,
                Ok(Err(e)) => Status::Failed(e),
                Err(_) => Status::Failed("The update check stopped unexpectedly.".into()),
            },
            Status::Downloading {
                release,
                job,
                progress,
            } => match job.join() {
                _ if progress.cancel.load(Ordering::Relaxed) => Status::Available(release),
                Ok(Ok(_)) if !can_install => Status::Failed(
                    "Update cancelled. Finish importing and save your work first.".into(),
                ),
                Ok(Ok(package)) => match self.send.send(package) {
                    Ok(()) => Status::Restarting,
                    Err(_) => Status::Failed("Could not schedule the update.".into()),
                },
                Ok(Err(e)) => Status::Failed(e),
                Err(_) => Status::Failed("The download stopped unexpectedly.".into()),
            },
            state => state,
        };
        match self.settings.next_check()? {
            Duration::ZERO if !matches!(self.status, Status::Restarting) => self.scheduled_check(),
            delay => Some(delay),
        }
    }
}
