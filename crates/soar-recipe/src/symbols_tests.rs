use super::*;

#[test]
fn categories_are_sorted() {
    assert!(CATEGORIES.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn licenses() {
    assert!(license("MIT OR Apache-2.0").is_ok());
    assert!(license("GPL-3.0-or-later").is_ok());
    assert!(license("LicenseRef-Proprietary").is_ok());
    assert!(license("GPL-3.0").is_err());
    assert!(license("Proprietary").is_err());
}

#[test]
fn packages() {
    assert!(package("7zip").is_ok());
    assert!(package("gtk+3").is_ok());
    assert!(package("Gh").is_err());
    assert!(package("").is_err());
}
