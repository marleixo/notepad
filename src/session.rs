use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufReader, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub path: Option<PathBuf>,
    pub text: String,
    pub saved: String,
    pub selection: Option<(usize, usize)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    version: u32,
    pub documents: Vec<Document>,
    pub active: usize,
    pub wrap: bool,
    pub dark: bool,
    pub status_bar: bool,
    pub zoom: f32,
}

impl Session {
    pub fn new(
        documents: Vec<Document>,
        active: usize,
        wrap: bool,
        dark: bool,
        status_bar: bool,
        zoom: f32,
    ) -> Self {
        Self { version: VERSION, documents, active, wrap, dark, status_bar, zoom }
    }

    fn validate(&self) -> io::Result<()> {
        if self.version != VERSION {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "unsupported session version"));
        }
        if self.documents.is_empty() || self.active >= self.documents.len() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid open tabs or active tab"));
        }
        if !self.zoom.is_finite() || !(0.3..=5.0).contains(&self.zoom) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid zoom level"));
        }
        for document in &self.documents {
            if let Some((a, b)) = document.selection {
                let len = document.text.chars().count();
                if a > len || b > len {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid cursor selection"));
                }
            }
        }
        Ok(())
    }
}

pub struct SessionStore {
    directory: PathBuf,
    _lock: File,
}

impl SessionStore {
    pub fn open_default() -> io::Result<Self> {
        let directory = dirs::data_local_dir()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "could not find the application data directory"))?
            .join("Notepad");
        Self::open(&directory).map_err(|error| {
            io::Error::new(error.kind(), format!("Could not open session cache at {}: {error}", directory.display()))
        })
    }

    fn open(directory: &Path) -> io::Result<Self> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(directory)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join("session.lock"))?;
        lock.try_lock().map_err(|error| {
            io::Error::other(format!(
                "Could not lock the session cache at {}: {error}. Another Notepad instance may already be running.",
                directory.display()
            ))
        })?;
        Ok(Self { directory: directory.to_owned(), _lock: lock })
    }

    pub fn load(&self) -> io::Result<Option<Session>> {
        let path = self.directory.join("session.json");
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(io::Error::new(
                    error.kind(),
                    format!("Could not open {}: {error}", path.display()),
                ));
            }
        };
        let session: Session = serde_json::from_reader(BufReader::new(file)).map_err(|error| {
            io::Error::new(io::ErrorKind::InvalidData, format!("Could not read {}: {error}", path.display()))
        })?;
        session.validate().map_err(|error| {
            io::Error::new(error.kind(), format!("Invalid session in {}: {error}", path.display()))
        })?;
        Ok(Some(session))
    }

    pub fn save(&self, session: &Session) -> io::Result<()> {
        session.validate()?;
        let mut temp = tempfile::NamedTempFile::new_in(&self.directory)?;
        serde_json::to_writer(&mut temp, session).map_err(io::Error::other)?;
        temp.flush()?;
        temp.as_file().sync_all()?;
        temp.persist(self.directory.join("session.json")).map_err(|error| error.error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Session {
        Session::new(vec![
            Document {
                path: Some(PathBuf::from("/tmp/existing.txt")),
                text: "edited Ω".into(),
                saved: "original".into(),
                selection: Some((0, 8)),
            },
            Document {
                path: None,
                text: "unsaved".into(),
                saved: String::new(),
                selection: None,
            },
        ], 1, false, true, false, 1.5)
    }

    #[test]
    fn round_trip_preserves_tabs_and_unsaved_changes() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::open(dir.path()).unwrap();
        assert!(store.load().unwrap().is_none());
        let session = example();
        store.save(&session).unwrap();
        assert_eq!(store.load().unwrap(), Some(session));
    }

    #[test]
    fn corrupt_cache_is_reported_without_replacing_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::open(dir.path()).unwrap();
        let path = dir.path().join("session.json");
        fs::write(&path, b"broken").unwrap();
        assert_eq!(store.load().unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(path).unwrap(), b"broken");
    }

    #[test]
    fn invalid_session_does_not_replace_previous_cache() {
        let dir = tempfile::tempdir().unwrap();
        let store = SessionStore::open(dir.path()).unwrap();
        let session = example();
        store.save(&session).unwrap();
        let mut invalid = example();
        invalid.active = 2;
        assert!(store.save(&invalid).is_err());
        assert_eq!(store.load().unwrap(), Some(session));
    }

    #[test]
    fn second_instance_cannot_overwrite_session() {
        let dir = tempfile::tempdir().unwrap();
        let first = SessionStore::open(dir.path()).unwrap();
        assert!(SessionStore::open(dir.path()).is_err());
        drop(first);
        assert!(SessionStore::open(dir.path()).is_ok());
    }
}
