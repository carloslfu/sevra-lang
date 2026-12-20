//! Exclusive, append-only checkpoints. Refuse partial records instead of
//! guessing whether an interrupted experiment consumed external capacity.
use super::bench_error;
use crate::Result;
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

const MAX_SIZE: u64 = 8 * 1024 * 1024;

pub(crate) struct Log {
    file: File,
    bytes: u64,
}

impl Log {
    pub fn open<T: DeserializeOwned>(path: &Path, resume: bool) -> Result<(Self, Vec<T>)> {
        let mut opts = OpenOptions::new();
        opts.read(true).append(true).create_new(!resume);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(path).map_err(bench_error)?;
        file.try_lock().map_err(bench_error)?;
        let metadata = file.metadata().map_err(bench_error)?;
        if !metadata.is_file() || metadata.len() > MAX_SIZE {
            return Err(bench_error(
                "Expected a regular checkpoint of at most 8 MiB",
            ));
        }
        let mut content = String::new();
        Read::by_ref(&mut file)
            .take(MAX_SIZE + 1)
            .read_to_string(&mut content)
            .map_err(bench_error)?;
        if content.len() as u64 != metadata.len()
            || (!content.is_empty() && !content.ends_with('\n'))
        {
            return Err(bench_error(
                "Incomplete checkpoint. Inspect the final attempt before resuming a copy of the complete lines",
            ));
        }
        let records = content
            .lines()
            .map(|s| serde_json::from_str(s).map_err(bench_error))
            .collect::<Result<_>>()?;
        Ok((
            Self {
                file,
                bytes: content.len() as u64,
            },
            records,
        ))
    }
    pub fn append(&mut self, item: &impl Serialize) -> Result<()> {
        let mut line = serde_json::to_vec(item).map_err(bench_error)?;
        line.push(b'\n');
        self.bytes += line.len() as u64;
        if self.bytes > MAX_SIZE {
            return Err(bench_error("Checkpoint capacity reached"));
        }
        self.file.write_all(&line).map_err(bench_error)?;
        self.file.sync_data().map_err(bench_error)
    }
}
