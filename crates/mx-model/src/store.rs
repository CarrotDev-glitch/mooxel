//! A project on disk: `snapshot-N.json` plus `journal-N.log`, the entries since that snapshot.
//! A snapshot is written under a temporary name and renamed, and each generation has its own journal,
//! so a crash at any point leaves a matching pair. One process may use a folder at a time.
use crate::Session;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub struct Store {
    dir: PathBuf,
    generation: u64,
    journal: File,
    /// Length of the journal up to its last complete line.
    length: u64,
}

fn snapshot_path(dir: &Path, n: u64) -> PathBuf {
    dir.join(format!("snapshot-{n}.json"))
}

fn journal_path(dir: &Path, n: u64) -> PathBuf {
    dir.join(format!("journal-{n}.log"))
}

fn newest(dir: &Path) -> io::Result<Option<u64>> {
    let mut best = None;
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        let number = name
            .to_str()
            .and_then(|n| n.strip_prefix("snapshot-")?.strip_suffix(".json")?.parse::<u64>().ok());
        best = best.max(number);
    }
    Ok(best)
}

/// Make a rename or new file durable. Windows has no equivalent through `std`.
fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

fn write_snapshot(dir: &Path, n: u64, session: &Session) -> io::Result<()> {
    let text = session.snapshot()?;
    let temporary = dir.join(format!("snapshot-{n}.tmp"));
    let mut f = File::create(&temporary)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    fs::rename(&temporary, snapshot_path(dir, n))
}

fn open_journal(dir: &Path, n: u64) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(journal_path(dir, n))
}

impl Store {
    /// Save a new project into `dir`, which must not already hold one.
    pub fn create(dir: &Path, session: &mut Session) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        if newest(dir)?.is_some() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "folder already holds a project"));
        }
        // a journal without a snapshot is left over from a failed create
        let journal = open_journal(dir, 1)?;
        journal.set_len(0)?;
        write_snapshot(dir, 1, session)?;
        sync_dir(dir)?;
        session.mark_saved();
        Ok(Store {
            dir: dir.into(),
            generation: 1,
            journal,
            length: 0,
        })
    }

    /// Load the newest snapshot and replay its journal. A torn last line is cut off.
    pub fn open(dir: &Path) -> io::Result<(Self, Session)> {
        let n = newest(dir)?.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no project in this folder"))?;
        let snapshot = fs::read_to_string(snapshot_path(dir, n))?;
        let mut journal = open_journal(dir, n)?;
        let mut bytes = Vec::new();
        io::Read::read_to_end(&mut journal, &mut bytes)?;
        let complete = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        let bad = |e: String| io::Error::new(io::ErrorKind::InvalidData, e);
        let text = std::str::from_utf8(&bytes[..complete]).map_err(|e| bad(e.to_string()))?;
        let mut session = Session::recover(&snapshot, text).map_err(bad)?;
        session.mark_saved();
        journal.set_len(complete as u64)?;
        Ok((
            Store {
                dir: dir.into(),
                generation: n,
                journal,
                length: complete as u64,
            },
            session,
        ))
    }

    /// Append the unsaved entries. On failure they stay unsaved and can be retried.
    pub fn sync(&mut self, session: &mut Session) -> io::Result<()> {
        let text = session.journal()?;
        if text.is_empty() {
            return Ok(());
        }
        // drop whatever a failed attempt left behind
        self.journal.set_len(self.length)?;
        self.journal.seek(SeekFrom::Start(self.length))?;
        self.journal.write_all(text.as_bytes())?;
        self.journal.sync_data()?;
        self.length += text.len() as u64;
        session.mark_saved();
        Ok(())
    }

    /// Fold everything into a new snapshot and delete the old pair.
    pub fn checkpoint(&mut self, session: &mut Session) -> io::Result<()> {
        let next = self.generation + 1;
        let journal = open_journal(&self.dir, next)?;
        journal.set_len(0)?;
        write_snapshot(&self.dir, next, session)?;
        // From here the new pair is what `open` will read.
        let old = self.generation;
        (self.generation, self.journal, self.length) = (next, journal, 0);
        session.mark_saved();
        sync_dir(&self.dir)?;
        let _ = fs::remove_file(snapshot_path(&self.dir, old));
        let _ = fs::remove_file(journal_path(&self.dir, old));
        Ok(())
    }
}
