use std::io::Write as _;

use onelf_format::{Block, Flags, ManifestHeader};

use super::*;

const BODY: usize = 64;

fn footer() -> Footer {
    Footer {
        format_version: 1,
        flags: Flags::from_bits_retain(0),
        manifest_offset: 0,
        manifest_compressed: 8,
        manifest_original: 8,
        payload_offset: 0,
        payload_size: 0,
        dict_offset: 0,
        dict_size: 0,
        manifest_checksum: [0; 4],
    }
}

/// A file of `BODY` zero bytes followed by `footer`.
fn onelf_file(footer: &Footer) -> File {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&[0; BODY]).unwrap();
    footer.write_to(&mut file).unwrap();
    file
}

fn entry(blocks: Vec<Block>) -> Entry {
    Entry {
        kind: EntryKind::File,
        parent: u32::MAX,
        name: 0,
        mode: 0o644,
        mtime_secs: 0,
        mtime_nsec: 0,
        content_hash: [0; 32],
        blocks,
        symlink_target: 0,
    }
}

fn block(payload_offset: u64, compressed_size: u64, original_size: u64) -> Block {
    Block {
        payload_offset,
        compressed_size,
        original_size,
        content_hash: [0; 32],
    }
}

fn message(err: PackageError) -> String {
    err.to_string()
}

#[test]
fn a_manifest_reaching_past_the_file_is_refused() {
    for (offset, compressed) in [(0, u64::MAX), (u64::MAX, 1), (BODY as u64, 1 << 40)] {
        let footer = Footer {
            manifest_offset: offset,
            manifest_compressed: compressed,
            ..footer()
        };
        let err = read_footer_and_manifest(&mut onelf_file(&footer)).unwrap_err();
        assert!(
            message(err).contains("outside the file"),
            "{offset} {compressed}"
        );
    }
}

#[test]
fn an_oversized_manifest_is_refused() {
    let footer = Footer {
        manifest_original: 1 << 40,
        ..footer()
    };
    let err = read_footer_and_manifest(&mut onelf_file(&footer)).unwrap_err();
    assert!(message(err).contains("too large"));
}

#[test]
fn a_dictionary_reaching_past_the_file_is_refused() {
    let footer = Footer {
        dict_offset: BODY as u64,
        dict_size: u32::MAX,
        ..footer()
    };
    let err = read_dict(&mut onelf_file(&footer), &footer).unwrap_err();
    assert!(message(err).contains("outside the file"));
}

/// A file holding one stipplefs image with `content` at `icon.png`, and
/// that file's inode in the image.
fn stipple_file(content: &[u8]) -> (File, Footer, u32) {
    use stipplefs::write::{Builder, Node, Options};

    let mut builder = Builder::new(Options::default()).unwrap();
    builder
        .insert(
            b"icon.png",
            Node::File {
                content: content.to_vec(),
                mode: 0o644,
                uid: 0,
                gid: 0,
                link_group: None,
            },
        )
        .unwrap();
    let image = builder.build().unwrap();
    let ino = Image::new(image.as_slice(), 0, image.len() as u64)
        .unwrap()
        .reader()
        .unwrap()
        .resolve(b"icon.png")
        .unwrap();

    let footer = Footer {
        flags: Flags::STIPPLE_PAYLOAD,
        payload_offset: BODY as u64,
        payload_size: image.len() as u64,
        ..footer()
    };
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&[0; BODY]).unwrap();
    file.write_all(&image).unwrap();
    footer.write_to(&mut file).unwrap();
    (file, footer, ino)
}

/// In a stipplefs payload a block is a slice of a file in the image, not
/// a zstd frame. Reading one as a frame failed with "Src size is
/// incorrect".
#[test]
fn a_stipple_payload_entry_is_read_slice_by_slice() {
    let content: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    let (mut file, footer, ino) = stipple_file(&content);
    let image = open_image(&file, &footer).unwrap();
    let payload = Payload::Stipple(Box::new(image.reader().unwrap()));

    let split = 65_536;
    let blocks = vec![
        block(0, ino.into(), split),
        block(split, ino.into(), content.len() as u64 - split),
    ];
    let read = decompress_entry(&mut file, &footer, &entry(blocks), &payload).unwrap();
    assert_eq!(read, content);
}

/// A block claiming more of a file than the image holds is refused.
#[test]
fn a_stipple_block_past_its_file_is_refused() {
    let (mut file, footer, ino) = stipple_file(b"short");
    let image = open_image(&file, &footer).unwrap();
    let payload = Payload::Stipple(Box::new(image.reader().unwrap()));

    let blocks = vec![block(0, ino.into(), 64)];
    let err = decompress_entry(&mut file, &footer, &entry(blocks), &payload).unwrap_err();
    assert!(message(err).contains("size mismatch"));
}

#[test]
fn a_block_reaching_past_the_file_is_refused() {
    let footer = footer();
    let mut file = onelf_file(&footer);
    for blocks in [vec![block(0, 1 << 40, 16)], vec![block(u64::MAX, 1, 16)]] {
        let err = decompress_entry(&mut file, &footer, &entry(blocks), &Payload::Blocks(None))
            .unwrap_err();
        assert!(message(err).contains("outside the file"));
    }
}

#[test]
fn an_oversized_resource_is_refused_before_reading() {
    let footer = footer();
    let mut file = onelf_file(&footer);
    for blocks in [
        vec![block(0, 8, 1 << 40)],
        vec![block(0, 8, u64::MAX), block(0, 8, u64::MAX)],
    ] {
        let err = decompress_entry(&mut file, &footer, &entry(blocks), &Payload::Blocks(None))
            .unwrap_err();
        assert!(message(err).contains("too large"));
    }
}

/// A manifest as current onelf writes it: version 3, nonzero footer_hash,
/// checksum taken with that field zeroed. A plain hash of the bytes, the
/// pre-v3 rule this reader used to apply, would not match.
#[test]
fn a_v3_manifest_checksums_its_zeroed_footer_hash() {
    let manifest = Manifest {
        header: ManifestHeader {
            version: 3,
            entry_count: 0,
            string_table_size: 1,
            entrypoint_count: 0,
            default_entrypoint: 0,
            lib_dir_count: 0,
            name_offset: 0,
            package_id: [1; 32],
            prefix_hash: [2; 32],
            footer_hash: [3; 32],
        },
        entrypoints: vec![],
        entries: vec![],
        lib_dir_offsets: vec![],
        string_table: b"\0".to_vec(),
    };
    let raw = manifest.serialize().unwrap();
    let checksum = onelf_format::manifest::manifest_checksum(&raw).unwrap();
    let compressed = zstd::bulk::compress(&raw, 3).unwrap();
    let footer = Footer {
        format_version: 1,
        flags: Flags::from_bits_retain(0),
        manifest_offset: 0,
        manifest_compressed: compressed.len() as u64,
        manifest_original: raw.len() as u64,
        payload_offset: 0,
        payload_size: 0,
        dict_offset: 0,
        dict_size: 0,
        manifest_checksum: checksum,
    };
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(&compressed).unwrap();
    footer.write_to(&mut file).unwrap();

    let (_, parsed) = read_footer_and_manifest(&mut file).unwrap();
    assert_eq!(parsed.header.version, 3);
}

/// Only the default entrypoint takes the package's `default.desktop`, so a
/// package with several entrypoints does not list it once per command.
#[test]
fn only_the_default_entrypoint_falls_back_to_the_default_desktop() {
    let mut string_table = b"\0".to_vec();
    let mut entries = Vec::new();
    for path in [
        ".onelf/desktop/default.desktop",
        ".onelf/desktop/gui.desktop",
    ] {
        entries.push(Entry {
            name: string_table.len() as u32,
            ..entry(vec![])
        });
        string_table.extend_from_slice(path.as_bytes());
        string_table.push(0);
    }
    let manifest = Manifest {
        header: ManifestHeader {
            version: 3,
            entry_count: entries.len() as u32,
            string_table_size: string_table.len() as u32,
            entrypoint_count: 0,
            default_entrypoint: 0,
            lib_dir_count: 0,
            name_offset: 0,
            package_id: [0; 32],
            prefix_hash: [0; 32],
            footer_hash: [0; 32],
        },
        entrypoints: vec![],
        entries,
        lib_dir_offsets: vec![],
        string_table,
    };

    assert_eq!(resolve_desktop(&manifest, "cli", true), Some(0));
    assert_eq!(resolve_desktop(&manifest, "web", false), None);
    assert_eq!(resolve_desktop(&manifest, "gui", false), Some(1));
}
