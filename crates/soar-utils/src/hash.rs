use std::{fs::File, io::BufReader, path::Path};

use crate::error::{HashError, HashResult};

/// Calculates the checksum of a file.
///
/// This method reads the contents of a file and computes a checksum, which is returned as a
/// hex-encoded string. The specific hashing algorithm depends on the implementation. The
/// default implementation uses the `blake3` crate.
///
/// Streams through a buffered reader rather than memory-mapping, which
/// stalls async executors and turns truncation into `SIGBUS`.
///
/// # Arguments
///
/// * `file_path` - The path to the file to calculate the checksum for.
///
/// # Errors
///
/// * [`HashError::ReadFailed`] if the file cannot be read.
///
/// # Example
///
/// ```no_run
/// use soar_utils::error::HashResult;
/// use soar_utils::hash::calculate_checksum;
///
/// fn main() -> HashResult<()> {
///     let checksum = calculate_checksum("/path/to/file")?;
///     println!("Checksum is {}", checksum);
///     Ok(())
/// }
/// ```
pub fn calculate_checksum<P: AsRef<Path>>(file_path: P) -> HashResult<String> {
    let file_path = file_path.as_ref();
    let file = File::open(file_path).map_err(|err| {
        HashError::ReadFailed {
            path: file_path.to_path_buf(),
            source: err,
        }
    })?;
    let mut reader = BufReader::new(file);
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(&mut reader).map_err(|err| {
        HashError::ReadFailed {
            path: file_path.to_path_buf(),
            source: err,
        }
    })?;
    Ok(hasher.finalize().to_hex().to_string())
}

/// Verifies the checksum of a file against an expected value.
///
/// This method calculates the checksum of the given file and compares it case-insensitively
/// against the `expected` checksum string.
///
/// # Arguments
///
/// * `file_path` - The path to the file to verify the checksum for.
/// * `expected` - The expected checksum.
///
/// # Errors
///
/// * [`HashError::ReadFailed`] if the file cannot be read.
///
/// # Example
///
/// ```no_run
/// use soar_utils::error::HashResult;
/// use soar_utils::hash::verify_checksum;
///
/// fn main() -> HashResult<()> {
///     let result = verify_checksum("file.dat", "1234567890abcdef")?;
///     println!("Checksum matches: {}", result);
///     Ok(())
/// }
/// ```
pub fn verify_checksum<P: AsRef<Path>>(file_path: P, expected: &str) -> HashResult<bool> {
    let file_path = file_path.as_ref();
    let actual = calculate_checksum(file_path)?;
    Ok(actual.eq_ignore_ascii_case(expected))
}

/// Calculates a hash from a string input.
///
/// Returns a hex-encoded blake3 hash string.
///
/// # Arguments
///
/// * `input` - The string to hash.
///
/// # Example
///
/// ```
/// use soar_utils::hash::hash_string;
///
/// let hash = hash_string("hello world");
/// assert_eq!(hash.len(), 64);
/// ```
pub fn hash_string(input: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(input.as_bytes());
    hasher.finalize().to_hex().to_string()
}

#[cfg(test)]
#[path = "hash_tests.rs"]
mod tests;
