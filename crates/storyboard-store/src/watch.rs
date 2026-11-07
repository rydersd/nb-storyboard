use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use crate::{StoreError, Workspace, version_of};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Change {
    pub dir: PathBuf,
    pub version: String,
}

/// Watches each document and every nested source directory. Source files do not need commits.
pub fn watch(workspace: &Workspace) -> Result<(RecommendedWatcher, Receiver<Change>), StoreError> {
    let (sender, receiver) = mpsc::channel();
    let projects = workspace.projects.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else {
            return;
        };
        for dir in &projects {
            if event
                .paths
                .iter()
                .any(|path| path == &dir.join("project.json"))
                && let Ok(bytes) = std::fs::read(dir.join("project.json"))
            {
                let _ = sender.send(Change {
                    dir: dir.clone(),
                    version: version_of(&bytes),
                });
            }
        }
    })
    .map_err(|error| StoreError::Io(std::io::Error::other(error)))?;
    for dir in &workspace.projects {
        watcher
            .watch(&dir.join("project.json"), RecursiveMode::NonRecursive)
            .map_err(|error| StoreError::Io(std::io::Error::other(error)))?;
        watcher
            .watch(&dir.join("sources"), RecursiveMode::Recursive)
            .map_err(|error| StoreError::Io(std::io::Error::other(error)))?;
    }
    Ok((watcher, receiver))
}
