use crate::{Command, Error, Project};
use serde::{Deserialize, Serialize};

/// One line of the journal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Entry {
    Do(Command),
    Undo,
    Redo,
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    project: Project,
    undo: Vec<Command>,
    redo: Vec<Command>,
}

/// A project being edited.
pub struct Session {
    project: Project,
    /// Inverse commands, newest last.
    undo: Vec<Command>,
    redo: Vec<Command>,
    journal: Vec<Entry>,
}

impl Session {
    pub fn new(project: Project) -> Self {
        Session {
            project,
            undo: Vec::new(),
            redo: Vec::new(),
            journal: Vec::new(),
        }
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    pub fn execute(&mut self, c: Command) -> Result<(), Error> {
        c.check_public(self.project.format)?;
        let inverse = c.apply(&mut self.project)?;
        self.undo.push(inverse);
        self.redo.clear();
        self.journal.push(Entry::Do(c));
        Ok(())
    }

    pub fn undo(&mut self) -> Result<(), Error> {
        let c = self.undo.last().ok_or(Error::NothingToUndo)?;
        let inverse = c.apply(&mut self.project)?;
        self.undo.pop();
        self.redo.push(inverse);
        self.journal.push(Entry::Undo);
        Ok(())
    }

    pub fn redo(&mut self) -> Result<(), Error> {
        let c = self.redo.last().ok_or(Error::NothingToRedo)?;
        let inverse = c.apply(&mut self.project)?;
        self.redo.pop();
        self.undo.push(inverse);
        self.journal.push(Entry::Redo);
        Ok(())
    }

    /// Full state including undo stacks. Call `mark_saved` once it is safely stored.
    pub fn snapshot(&self) -> serde_json::Result<String> {
        serde_json::to_string(&Snapshot {
            project: self.project.clone(),
            undo: self.undo.clone(),
            redo: self.redo.clone(),
        })
    }

    /// Forget journal entries that are now on disk.
    pub fn mark_saved(&mut self) {
        self.journal.clear();
    }

    /// Entries not yet marked saved, one JSON entry per line.
    pub fn journal(&self) -> serde_json::Result<String> {
        self.journal.iter().map(|e| serde_json::to_string(e).map(|s| s + "\n")).collect()
    }

    /// Rebuild from a snapshot and journal. A torn last line (crash while writing) is ignored.
    pub fn recover(snapshot: &str, journal: &str) -> Result<Self, String> {
        let s: Snapshot = serde_json::from_str(snapshot).map_err(|e| e.to_string())?;
        let mut session = Session {
            project: s.project,
            undo: s.undo,
            redo: s.redo,
            journal: Vec::new(),
        };
        let lines: Vec<&str> = journal.split_inclusive('\n').collect();
        for (i, line) in lines.iter().enumerate() {
            if i + 1 == lines.len() && !line.ends_with('\n') {
                break;
            }
            let entry: Entry = serde_json::from_str(line).map_err(|e| format!("journal line {}: {e}", i + 1))?;
            match entry {
                Entry::Do(c) => session.execute(c),
                Entry::Undo => session.undo(),
                Entry::Redo => session.redo(),
            }
            .map_err(|e| format!("journal line {}: {e}", i + 1))?;
        }
        Ok(session)
    }
}
