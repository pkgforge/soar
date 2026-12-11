//! Remote package update utilities.

/// Validate that a download URL is properly formed.
///
/// Checks that the URL:
/// - Starts with http:// or https://
/// - Is a valid URL structure (has host, etc.)
pub fn is_valid_download_url(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() {
        return false;
    }

    let lower = url.to_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return false;
    }

    match url::Url::parse(url) {
        Ok(parsed) => parsed.host().is_some(),
        Err(_) => false,
    }
}

#[cfg(test)]
#[path = "remote_update_tests.rs"]
mod tests;
