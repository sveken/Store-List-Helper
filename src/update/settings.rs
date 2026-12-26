use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Settings {
    pub automatic: bool,
    last_check: Option<u64>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl Settings {
    pub fn read(path: &Path) -> Result<Self, String> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|_| "Cannot read update settings. Automatic checks are paused.".into()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self {
                automatic: true,
                last_check: None,
            }),
            Err(e) => Err(format!(
                "Automatic checks paused. Cannot load update settings. {e}"
            )),
        }
    }

    pub fn disabled() -> Self {
        Self {
            automatic: false,
            last_check: None,
        }
    }

    pub fn next_check(&self) -> Option<Duration> {
        self.delay(now())
    }

    fn delay(&self, time: u64) -> Option<Duration> {
        self.automatic.then(|| {
            self.last_check
                .and_then(|t| time.checked_sub(t))
                .map_or(Duration::ZERO, |age| {
                    DAY.saturating_sub(Duration::from_secs(age))
                })
        })
    }

    pub fn record_attempt(&mut self) {
        self.last_check = Some(now());
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let write = || -> io::Result<()> {
            let temp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
            serde_json::to_writer(temp.as_file(), self)?;
            temp.as_file().sync_all()?;
            temp.persist(path)?;
            Ok(())
        };
        write().map_err(|e| format!("Could not save update settings. {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_window_can_disable_a_scheduled_check() {
        let temp = tempfile::tempdir().unwrap();
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut window = crate::update::Updater::new(temp.path(), tx);
        assert!(window.automatic());
        Settings::disabled()
            .save(&temp.path().join("updates.json"))
            .unwrap();
        assert_eq!(window.poll(false), None);
        assert!(!window.automatic());
        assert!(matches!(window.status, crate::update::Status::Idle));
    }

    #[test]
    fn checks_are_throttled_across_restarts_and_opt_out_persists() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("updates.json");
        let mut settings = Settings::read(&path).unwrap();
        assert_eq!(settings.delay(500), Some(Duration::ZERO));
        settings.last_check = Some(500);
        settings.save(&path).unwrap();
        let mut settings = Settings::read(&path).unwrap();
        assert_eq!(settings.delay(501), Some(DAY - Duration::from_secs(1)));
        assert_eq!(settings.delay(500 + DAY.as_secs()), Some(Duration::ZERO));
        assert_eq!(settings.delay(100), Some(Duration::ZERO));
        settings.automatic = false;
        settings.save(&path).unwrap();
        assert_eq!(Settings::read(&path).unwrap().delay(99_999), None);
        fs::write(&path, b"broken").unwrap();
        assert!(Settings::read(&path).is_err());
    }
}
