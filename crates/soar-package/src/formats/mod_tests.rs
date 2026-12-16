use std::io::{BufReader, Cursor, Read};

use super::{PackageFormat, get_file_type};

#[test]
fn a_file_shorter_than_the_magic_is_unknown() {
    let mut reader = BufReader::new(Cursor::new(b"#!/bin/sh\n".to_vec()));

    assert_eq!(get_file_type(&mut reader).unwrap(), PackageFormat::Unknown);

    let mut rest = String::new();
    reader.read_to_string(&mut rest).unwrap();
    assert_eq!(rest, "#!/bin/sh\n");
}
