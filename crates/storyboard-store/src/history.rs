use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use storyboard_core::{Author, Op};

use crate::project::{StoreError, ensure_real_directory, reject_symlink};

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct CommitRecord {
    pub version: String,
    pub parent: String,
    pub at: String,
    pub author: Author,
    pub ops: Vec<Op>,
    pub inverses: Vec<Op>,
    pub rebased: bool,
}

pub fn history(dir: &Path, limit: usize) -> Result<Vec<CommitRecord>, StoreError> {
    let mut records = read_records(dir)?;
    records.reverse();
    records.truncate(limit);
    Ok(records)
}

pub fn records_since(dir: &Path, version: &str) -> Result<Option<Vec<CommitRecord>>, StoreError> {
    let records = read_records(dir)?;
    Ok(records_since_from(&records, version))
}

pub(crate) fn records_since_from(
    records: &[CommitRecord],
    version: &str,
) -> Option<Vec<CommitRecord>> {
    if records.is_empty() {
        return None;
    }
    if records[0].parent == version {
        return Some(records.to_vec());
    }
    records
        .iter()
        .position(|record| record.version == version)
        .map(|index| records[index + 1..].to_vec())
}

pub(crate) fn read_records(dir: &Path) -> Result<Vec<CommitRecord>, StoreError> {
    let history_dir = dir.join("history");
    match history_dir.symlink_metadata() {
        Ok(_) => ensure_real_directory(&history_dir)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(StoreError::Io(error)),
    }
    let log_path = history_dir.join("log.jsonl");
    match log_path.symlink_metadata() {
        Ok(_) => reject_symlink(&log_path)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(StoreError::Io(error)),
    }
    let bytes = fs::read(&log_path)?;
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let terminated = bytes.ends_with(b"\n");
    let lines: Vec<&[u8]> = bytes.split(|byte| *byte == b'\n').collect();
    let mut records = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if terminated && index + 1 == lines.len() {
            break;
        }
        match serde_json::from_slice(line) {
            Ok(record) => records.push(record),
            Err(_) if index + 1 == lines.len() && !terminated => break,
            Err(error) => {
                return Err(StoreError::InvalidJson {
                    path: log_path,
                    message: error.to_string(),
                });
            }
        }
    }
    Ok(records)
}
