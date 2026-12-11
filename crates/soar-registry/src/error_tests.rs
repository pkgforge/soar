use super::*;

#[test]
fn test_error_display() {
    let err = RegistryError::MetadataTooShort;
    assert_eq!(err.to_string(), "Metadata content is too short");

    let err = RegistryError::InvalidUrl("bad-url".to_string());
    assert_eq!(err.to_string(), "Invalid URL: bad-url");
}
