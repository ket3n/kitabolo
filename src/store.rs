use anyhow::{Context, Result, ensure};
use reqwest::Response;
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

/// The size and the last use of every file in a folder and the folders in it.
fn files(folder: &Path) -> std::io::Result<Vec<(PathBuf, u64, SystemTime)>> {
    let mut out = Vec::new();
    for file in std::fs::read_dir(folder)? {
        let file = file?;
        let about = file.metadata()?;
        if about.is_dir() {
            out.extend(files(&file.path())?);
        } else {
            out.push((file.path(), about.len(), about.modified()?));
        }
    }
    Ok(out)
}

pub fn size_of(folder: &Path) -> std::io::Result<u64> {
    Ok(files(folder)?.iter().map(|f| f.1).sum())
}

/// Writes a file in one step, so nobody can read half of it.
pub fn write_whole(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let new = file.with_extension("new");
    std::fs::write(&new, bytes)?;
    std::fs::rename(new, file)
}

/// Reads a reply from another website, which may be far larger than it said.
pub async fn bounded(mut reply: Response, most: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(piece) = reply.chunk().await.map_err(reqwest::Error::without_url)? {
        ensure!(
            out.len() + piece.len() <= most,
            "The reply is larger than {most} bytes"
        );
        out.extend_from_slice(&piece);
    }
    Ok(out)
}

/// Files that can be made again. When there are too many, those not used for longest go first.
pub struct Store {
    folder: PathBuf,
    most: u64,
    size: Mutex<u64>,
}

impl Store {
    pub fn open(folder: PathBuf, most: u64) -> Result<Self> {
        std::fs::create_dir_all(&folder)?;
        let size = size_of(&folder).with_context(|| folder.display().to_string())?;
        let store = Self {
            folder,
            most,
            size: Mutex::new(size),
        };
        store.tidy()?;
        Ok(store)
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn read(&self, file: &Path) -> Option<Vec<u8>> {
        let bytes = std::fs::read(file).ok()?;
        let used = File::open(file).and_then(|f| f.set_modified(SystemTime::now()));
        if let Err(error) = used {
            eprintln!("The last use of a saved file was not noted: {error}");
        }
        Some(bytes)
    }

    pub fn write(&self, file: &Path, bytes: &[u8]) -> Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let mut size = self.size.lock().unwrap();
        let before = std::fs::metadata(file).map_or(0, |m| m.len());
        write_whole(file, bytes)?;
        *size = (*size + bytes.len() as u64).saturating_sub(before);
        Ok(())
    }

    pub fn full(&self) -> bool {
        *self.size.lock().unwrap() > self.most
    }

    /// Makes room for a while, so that not every new file has to look for old ones.
    pub fn tidy(&self) -> Result<()> {
        if !self.full() {
            return Ok(());
        }
        let mut files = files(&self.folder)?;
        files.sort_by_key(|f| f.2);
        let enough = self.most / 5 * 4;
        for (file, bytes, _) in files {
            let mut size = self.size.lock().unwrap();
            if *size <= enough {
                break;
            }
            if std::fs::remove_file(file).is_ok() {
                *size = size.saturating_sub(bytes);
            }
        }
        Ok(())
    }

    pub fn remove_folder(&self, folder: &Path) -> Result<()> {
        if !folder.exists() {
            return Ok(());
        }
        let mut size = self.size.lock().unwrap();
        let bytes = size_of(folder)?;
        std::fs::remove_dir_all(folder)?;
        *size = size.saturating_sub(bytes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn what_was_not_used_for_longest_goes_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("saved"), 100).unwrap();
        let file = |n: u32| store.folder().join(format!("own-{}/{n}.wav", n % 2));
        for n in 0..5 {
            store.write(&file(n), &[0; 20]).unwrap();
            let long_ago = SystemTime::now() - Duration::from_secs(1000 - u64::from(n));
            let kept = File::open(file(n)).unwrap();
            kept.set_modified(long_ago).unwrap();
        }
        assert!(store.read(&file(0)).is_some() && !store.full());
        store.write(&file(5), &[0; 20]).unwrap();
        assert!(store.full());
        store.tidy().unwrap();
        let left: Vec<u32> = (0..6).filter(|n| file(*n).exists()).collect();
        assert_eq!(left, [0, 3, 4, 5]);
        assert_eq!(*store.size.lock().unwrap(), 80);
    }

    #[test]
    fn counts_what_is_there_after_a_restart_and_after_a_removal() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("saved");
        let store = Store::open(folder.clone(), 1000).unwrap();
        let own = folder.join("own-1");
        store.write(&folder.join("a.json"), &[0; 30]).unwrap();
        store.write(&folder.join("a.json"), &[0; 10]).unwrap();
        store.write(&own.join("b.wav"), &[0; 50]).unwrap();
        assert_eq!(*store.size.lock().unwrap(), 60);
        let again = Store::open(folder.clone(), 1000).unwrap();
        assert_eq!(*again.size.lock().unwrap(), 60);
        again.remove_folder(&own).unwrap();
        again.remove_folder(&own).unwrap();
        assert_eq!(*again.size.lock().unwrap(), 10);
    }

    #[tokio::test]
    async fn refuses_a_reply_that_is_too_large() {
        let reply = |size| Response::from(axum::http::Response::new(vec![7u8; size]));
        assert_eq!(bounded(reply(20), 20).await.unwrap(), [7; 20]);
        assert!(bounded(reply(21), 20).await.is_err());
    }
}
