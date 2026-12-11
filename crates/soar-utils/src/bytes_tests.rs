use super::*;

#[test]
fn test_format_bytes_with_precisions() {
    assert_eq!(format_bytes(1111, 0), "1 KiB");

    assert_eq!(format_bytes(0, 0), "0 B");
    assert_eq!(format_bytes(0, 3), "0.000 B");
    assert_eq!(format_bytes(1023, 0), "1023 B");
    assert_eq!(format_bytes(1023, 2), "1023.00 B");

    assert_eq!(format_bytes(1024, 0), "1 KiB");
    assert_eq!(format_bytes(1024, 1), "1.0 KiB");
    assert_eq!(format_bytes(1536, 2), "1.50 KiB");
    assert_eq!(format_bytes(2047, 3), "1.999 KiB");
    assert_eq!(format_bytes(2048, 4), "2.0000 KiB");

    assert_eq!(format_bytes(1024_u64.pow(2), 0), "1 MiB");
    assert_eq!(format_bytes(3 * 1024_u64.pow(2) / 2, 2), "1.50 MiB");
    assert_eq!(format_bytes(2 * 1024_u64.pow(2) - 1, 3), "2.000 MiB");

    assert_eq!(format_bytes(1024_u64.pow(3), 2), "1.00 GiB");
    assert_eq!(format_bytes(5 * 1024_u64.pow(3) / 2, 1), "2.5 GiB");

    assert_eq!(format_bytes(1024_u64.pow(4), 3), "1.000 TiB");
    assert_eq!(format_bytes(3 * 1024_u64.pow(4) / 2, 2), "1.50 TiB");

    assert_eq!(format_bytes(1024_u64.pow(5), 0), "1 PiB");
    assert_eq!(
        format_bytes(1024_u64.pow(5) + 512 * 1024_u64.pow(4), 2),
        "1.50 PiB"
    );

    assert_eq!(format_bytes(1024_u64.pow(6), 1), "1.0 EiB");
    assert_eq!(
        format_bytes(1024_u64.pow(6) + 512 * 1024_u64.pow(5), 3),
        "1.500 EiB"
    );
}

#[test]
fn test_parse_bytes() {
    assert_eq!(parse_bytes("111").unwrap(), 111);

    assert_eq!(parse_bytes("42").unwrap(), 42);
    assert_eq!(parse_bytes(" 120 ").unwrap(), 120);

    assert_eq!(parse_bytes("0B").unwrap(), 0);
    assert_eq!(parse_bytes("1B").unwrap(), 1);
    assert_eq!(parse_bytes("1023B").unwrap(), 1023);

    assert_eq!(parse_bytes("1KiB").unwrap(), 1024);
    assert_eq!(parse_bytes("1.50KiB").unwrap(), 3 * 1024 / 2);
    assert_eq!(parse_bytes("1KB").unwrap(), 1000);
    assert_eq!(parse_bytes("1.50KB").unwrap(), 3 * 1000 / 2);

    assert_eq!(parse_bytes("1MiB").unwrap(), 1024_u64.pow(2));
    assert_eq!(parse_bytes("1.50MiB").unwrap(), 3 * 1024_u64.pow(2) / 2);
    assert_eq!(parse_bytes("1MB").unwrap(), 1000_u64.pow(2));
    assert_eq!(parse_bytes("1.50MB").unwrap(), 3 * 1000_u64.pow(2) / 2);

    assert_eq!(parse_bytes("1GiB").unwrap(), 1024_u64.pow(3));
    assert_eq!(parse_bytes("1.50GiB").unwrap(), 3 * 1024_u64.pow(3) / 2);
    assert_eq!(parse_bytes("1GB").unwrap(), 1000_u64.pow(3));
    assert_eq!(parse_bytes("1.50GB").unwrap(), 3 * 1000_u64.pow(3) / 2);

    assert_eq!(parse_bytes("1TiB").unwrap(), 1024_u64.pow(4));
    assert_eq!(parse_bytes("1.50TiB").unwrap(), 3 * 1024_u64.pow(4) / 2);
    assert_eq!(parse_bytes("1TB").unwrap(), 1000_u64.pow(4));
    assert_eq!(parse_bytes("1.50TB").unwrap(), 3 * 1000_u64.pow(4) / 2);

    assert_eq!(parse_bytes("1PiB").unwrap(), 1024_u64.pow(5));
    assert_eq!(parse_bytes("1.50PiB").unwrap(), 3 * 1024_u64.pow(5) / 2);
    assert_eq!(parse_bytes("1PB").unwrap(), 1000_u64.pow(5));
    assert_eq!(parse_bytes("1.50PB").unwrap(), 3 * 1000_u64.pow(5) / 2);

    assert_eq!(parse_bytes("1EiB").unwrap(), 1024_u64.pow(6));
    assert_eq!(parse_bytes("1.50EiB").unwrap(), 3 * 1024_u64.pow(6) / 2);
    assert_eq!(parse_bytes("1EB").unwrap(), 1000_u64.pow(6));
    assert_eq!(parse_bytes("1.50EB").unwrap(), 3 * 1000_u64.pow(6) / 2);
}

#[test]
fn test_fail_parse_bytes() {
    assert!(parse_bytes("1.xE").is_err());
    assert!(parse_bytes("1.xEB").is_err());
    assert!(parse_bytes("1.50FB").is_err());
    assert!(parse_bytes("1LB ").is_err());
    assert!(parse_bytes(" 1.50Li").is_err());
    assert!(parse_bytes(" MiB ").is_err());
    assert!(parse_bytes("MB").is_err());
}

#[test]
fn test_parse_bytes_rejects_non_finite_and_negative() {
    assert!(parse_bytes("1e309GB").is_err());
    assert!(parse_bytes("NaNGB").is_err());
    assert!(parse_bytes("-5GB").is_err());
    assert!(parse_bytes("-1B").is_err());
}

/// 2^64 parses as `f64` but is not a byte count; 2^64 - 2048 is the
/// largest exactly representable one.
#[test]
fn test_parse_bytes_rejects_above_u64_max() {
    assert!(parse_bytes("18446744073709551616B").is_err());
    assert!(parse_bytes("18446744073709551615B").is_err());
    assert_eq!(
        parse_bytes("18446744073709549568B").unwrap(),
        18446744073709549568
    );
}
