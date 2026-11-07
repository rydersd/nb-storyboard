use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::project::PROJECT_FILE;
use crate::{StoreError, Workspace, version_of};

const DEBOUNCE: Duration = Duration::from_millis(100);
const MAX_DEBOUNCE: Duration = Duration::from_millis(500);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Change {
    pub dir: PathBuf,
    pub version: String,
}

pub fn watch(workspace: &Workspace) -> Result<(RecommendedWatcher, Receiver<Change>), StoreError> {
    let (events_tx, events_rx) = mpsc::channel();
    let (changes_tx, changes_rx) = mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |event| {
        let _ = events_tx.send(event);
    })
    .map_err(notify_error)?;

    let mut watched = Vec::new();
    for dir in &workspace.projects {
        let canonical_dir = match fs::canonicalize(dir) {
            Ok(path) => path,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(StoreError::Io(error)),
        };
        match watcher.watch(&canonical_dir, RecursiveMode::NonRecursive) {
            Ok(()) => watched.push((dir.clone(), canonical_dir)),
            Err(error) if is_not_found_error(&error) => continue,
            Err(error) => return Err(notify_error(error)),
        }
    }
    let projects = watched
        .into_iter()
        .map(|(dir, canonical_dir)| ProjectWatch {
            version: read_version(&canonical_dir.join(PROJECT_FILE)),
            project_file: canonical_dir.join(PROJECT_FILE),
            dir,
        })
        .collect();
    spawn_debouncer(events_rx, changes_tx, projects);
    Ok((watcher, changes_rx))
}

struct ProjectWatch {
    dir: PathBuf,
    project_file: PathBuf,
    version: Option<String>,
}

#[derive(Clone, Copy)]
struct Pending {
    first: Instant,
    last: Instant,
}

fn spawn_debouncer(
    events: Receiver<notify::Result<Event>>,
    changes: Sender<Change>,
    projects: Vec<ProjectWatch>,
) {
    thread::spawn(move || {
        let project_files: HashMap<PathBuf, PathBuf> = projects
            .iter()
            .map(|project| (project.project_file.clone(), project.dir.clone()))
            .collect();
        let project_paths: HashMap<PathBuf, PathBuf> = projects
            .iter()
            .map(|project| (project.dir.clone(), project.project_file.clone()))
            .collect();
        let mut versions: HashMap<PathBuf, Option<String>> = projects
            .into_iter()
            .map(|project| (project.dir, project.version))
            .collect();
        let mut pending = HashMap::<PathBuf, Pending>::new();
        loop {
            let event = if pending.is_empty() {
                match events.recv() {
                    Ok(event) => Some(event),
                    Err(_) => return,
                }
            } else {
                let now = Instant::now();
                let next = pending
                    .values()
                    .map(|pending| {
                        (pending.last + DEBOUNCE)
                            .min(pending.first + MAX_DEBOUNCE)
                            .saturating_duration_since(now)
                    })
                    .min()
                    .expect("pending entries have a deadline");
                match events.recv_timeout(next) {
                    Ok(event) => Some(event),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            };

            match event {
                Some(Ok(event)) if event.need_rescan() => {
                    mark_all_pending(&mut pending, versions.keys());
                }
                Some(Ok(event)) if is_project_change(&event) => {
                    for path in event.paths {
                        let path = fs::canonicalize(&path).unwrap_or(path);
                        if let Some(dir) = project_files.get(&path) {
                            mark_pending(&mut pending, dir.clone());
                        }
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(_)) => mark_all_pending(&mut pending, versions.keys()),
                None => {}
            }

            let now = Instant::now();
            let ready: Vec<PathBuf> = pending
                .iter()
                .filter(|(_, pending)| {
                    pending.last + DEBOUNCE <= now || pending.first + MAX_DEBOUNCE <= now
                })
                .map(|(dir, _)| dir.clone())
                .collect();
            for dir in ready {
                pending.remove(&dir);
                let Some(version) = project_paths.get(&dir).and_then(|path| read_version(path))
                else {
                    continue;
                };
                if versions
                    .get(&dir)
                    .is_some_and(|last| last.as_ref() == Some(&version))
                {
                    continue;
                }
                if changes
                    .send(Change {
                        dir: dir.clone(),
                        version: version.clone(),
                    })
                    .is_err()
                {
                    return;
                }
                versions.insert(dir, Some(version));
            }
        }
    });
}

fn mark_pending(pending: &mut HashMap<PathBuf, Pending>, dir: PathBuf) {
    let now = Instant::now();
    pending
        .entry(dir)
        .and_modify(|pending| pending.last = now)
        .or_insert(Pending {
            first: now,
            last: now,
        });
}

fn mark_all_pending<'a>(
    pending: &mut HashMap<PathBuf, Pending>,
    dirs: impl Iterator<Item = &'a PathBuf>,
) {
    for dir in dirs {
        mark_pending(pending, dir.clone());
    }
}

fn read_version(path: &std::path::Path) -> Option<String> {
    fs::read(path).ok().map(|bytes| version_of(&bytes))
}

fn is_project_change(event: &Event) -> bool {
    matches!(event.kind, EventKind::Modify(_) | EventKind::Create(_))
        && event
            .paths
            .iter()
            .any(|path| path.file_name().is_some_and(|name| name == PROJECT_FILE))
}

fn notify_error(error: notify::Error) -> StoreError {
    StoreError::Io(io::Error::other(error))
}

fn is_not_found_error(error: &notify::Error) -> bool {
    matches!(&error.kind, notify::ErrorKind::PathNotFound)
        || matches!(&error.kind, notify::ErrorKind::Io(error) if error.kind() == io::ErrorKind::NotFound)
}
