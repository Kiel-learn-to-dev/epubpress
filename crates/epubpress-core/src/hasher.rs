use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::error::CoreError;

const STREAM_BUFFER_SIZE: usize = 64 * 1024;

pub fn compute_bytes_sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn compute_file_sha256(path: &Path) -> Result<String, CoreError> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(STREAM_BUFFER_SIZE, file);
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; STREAM_BUFFER_SIZE];

    loop {
        let read_bytes = reader.read(&mut buffer)?;
        if read_bytes == 0 {
            break;
        }
        hasher.update(&buffer[..read_bytes]);
    }

    Ok(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use tempfile::NamedTempFile;

    use super::*;

    #[test]
    fn compute_bytes_sha256_known_vector() {
        assert_eq!(
            compute_bytes_sha256(b"hello"),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }

    #[test]
    fn compute_file_sha256_streams_large_temp_file() {
        let payload = vec![0xABu8; 200 * 1024];
        let mut tmp = NamedTempFile::new().expect("create temp file");
        tmp.write_all(&payload).expect("write payload");
        tmp.flush().expect("flush");

        let from_file = compute_file_sha256(tmp.path()).expect("hash file");
        let from_bytes = compute_bytes_sha256(&payload);
        assert_eq!(from_file, from_bytes);
    }
}
