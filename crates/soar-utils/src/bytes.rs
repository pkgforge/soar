use crate::error::{BytesError, BytesResult};

/// Formats a number of bytes into a human-readable string.
///
/// This method converts a byte count into a string with appropriate units (B, KiB, MiB, etc.)
/// and a specified level of precision.
///
/// # Arguments
///
/// * `bytes` - The number of bytes to format
/// * `precision` - The number of decimal places to display
///
/// # Returns
///
/// A human-readable string representation of the byte count.
///
/// # Example
///
/// ```
/// use soar_utils::bytes::format_bytes;
///
/// let bytes = 1024_u64.pow(2);
/// let formatted = format_bytes(bytes, 2);
///
/// assert_eq!(formatted, "1.00 MiB");
/// ```
pub fn format_bytes(bytes: u64, precision: usize) -> String {
    let unit = 1024.0;
    let sizes = ["B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];

    let idx = (bytes as f64).log(unit).floor() as usize;
    let idx = idx.min(sizes.len() - 1);

    format!(
        "{:.*} {}",
        precision,
        bytes as f64 / unit.powi(idx.try_into().unwrap()),
        sizes[idx]
    )
}

/// Parses a human-readable byte string into a number of bytes.
///
/// This method converts a string with units (e.g., "1.00 MiB", "1KB") into a `u64` byte count.
/// It supports both binary (KiB, MiB) and decimal (KB, MB) prefixes.
///
/// # Arguments
///
/// * `s` - The string to parse
///
/// # Returns
///
/// Returns the number of bytes as a `u64`, or a [`BytesError`] if the string is invalid.
///
/// # Errors
///
/// * [`BytesError::ParseFailed`] if the string has an invalid format or suffix.
///
/// # Example
///
/// ```
/// use soar_utils::bytes::parse_bytes;
///
/// let bytes = parse_bytes("1.00 MiB").unwrap();
///
/// assert_eq!(bytes, 1024_u64.pow(2));
/// ```
pub fn parse_bytes(s: &str) -> BytesResult<u64> {
    let mut size = s.trim().to_uppercase();

    // If it's a number, just return it
    if let Ok(v) = size.parse::<u64>() {
        return Ok(v);
    };

    let prefixes = ["", "K", "M", "G", "T", "P", "E"];

    let base: f64 = if size.ends_with("IB") {
        size.truncate(size.len() - 2);
        1024.0
    } else if size.ends_with("B") {
        size.truncate(size.len() - 1);
        1000.0
    } else {
        return Err(BytesError::ParseFailed {
            input: s.to_string(),
            reason: "Invalid suffix".to_string(),
        });
    };

    prefixes
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, p)| {
            size.strip_suffix(p).and_then(|num| {
                num.trim().parse::<f64>().ok().and_then(|n| {
                    let scaled = n * base.powi(i.try_into().unwrap());
                    // `as u64` saturates infinity and zeroes NaN; values at
                    // or above 2^64 saturate the same way.
                    (scaled.is_finite() && scaled >= 0.0 && scaled < u64::MAX as f64)
                        .then(|| scaled.round() as u64)
                })
            })
        })
        .ok_or_else(|| {
            BytesError::ParseFailed {
                input: s.to_string(),
                reason: "Unrecognized size format".into(),
            }
        })
}

#[cfg(test)]
#[path = "bytes_tests.rs"]
mod tests;
