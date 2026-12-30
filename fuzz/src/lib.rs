//! What each fuzz target checks. The targets in `fuzz_targets` and the replay
//! in `tests/replay.rs` both call these, so an input that once broke soar is
//! checked on every pull request, without a fuzzer.
//!
//! Each function takes whatever bytes it is given, and panics when soar does,
//! or when soar breaks a rule that the rest of its code relies on.

use std::{cmp::Ordering, fs, path::Path};

use http::HeaderValue;
use onelf_format::{Flags, Footer, manifest::manifest_checksum};
use soar_core::package::{release_source::ReleaseSource, update_info::UpdateInfo, url::UrlPackage};
use soar_dl::{oci::OciReference, platform::PlatformUrl};
use soar_package::{app_entries, formats::onelf::read_file};
use soar_utils::{path::is_safe_component, version::compare_versions};
use stipplefs::write::{Builder, Node, Options};
use tempfile::TempDir;

/// What a target does with an input.
pub type Check = fn(&[u8]);

/// Every target, by name.
pub const TARGETS: [(&str, Check); 6] = [
    ("desktop_entry", desktop_entry),
    ("elf", elf),
    ("index", index),
    ("onelf", onelf),
    ("url", url),
    ("version", version),
];

fn scratch() -> TempDir {
    tempfile::tempdir().expect("creating a scratch directory")
}

/// Versions, one a line, have a total order. Sorting panics without one.
pub fn version(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let versions: Vec<&str> = text.lines().take(4).collect();
    for a in &versions {
        assert_eq!(compare_versions(a, a), Ordering::Equal, "{a:?}");
        for b in &versions {
            let order = compare_versions(a, b);
            assert_eq!(order, compare_versions(b, a).reverse(), "{a:?} {b:?}");
            for c in &versions {
                if order.is_le() && compare_versions(b, c).is_le() {
                    assert!(compare_versions(a, c).is_le(), "{a:?} {b:?} {c:?}");
                }
            }
        }
    }
}

/// Neither a download URL nor the header that names a download leads outside
/// the directory it is saved to, or to a package that cannot be a directory
/// name.
pub fn url(data: &[u8]) {
    let Ok(url) = std::str::from_utf8(data) else {
        return;
    };
    if let Some(name) = soar_dl::utils::filename_from_url(url) {
        assert!(is_safe_component(&name), "{url:?} is saved to {name:?}");
    }
    if let Ok(header) = HeaderValue::from_str(url)
        && let Some(name) = soar_dl::utils::filename_from_header(&header)
    {
        assert!(is_safe_component(&name), "{url:?} is saved to {name:?}");
    }
    let _ = OciReference::from(url);
    let _ = PlatformUrl::parse(url);
    let _ = ReleaseSource::from_download_url(url);
    let _ = UpdateInfo::parse(url);
    if let Ok(package) = UrlPackage::from_remote(url, None, None, None, None) {
        assert!(is_safe_component(&package.pkg_name), "{package:?}");
    }
}

/// The metadata index of a repository.
pub fn index(data: &[u8]) {
    let _ = soar_registry::metadata::parse_index(data);
}

/// The machine and the update information of a downloaded program.
pub fn elf(data: &[u8]) {
    let dir = scratch();
    let path = dir.path().join("app");
    fs::write(&path, data).expect("writing the input");
    let _ = soar_utils::elf::program_machine(&path);
    let _ = UpdateInfo::raw_from_artifact(&path);
}

/// A onelf package. The first byte says whether the rest is a whole file, or a
/// manifest and a payload that are wrapped into one with a valid checksum,
/// which a fuzzer cannot guess.
pub fn onelf(data: &[u8]) {
    let Some((kind, data)) = data.split_first() else {
        return;
    };
    let file = match kind {
        b'f' => Some(data.to_vec()),
        _ => wrap_onelf(*kind, data),
    };
    let Some(file) = file else {
        return;
    };
    let dir = scratch();
    let path = dir.path().join("app");
    fs::write(&path, file).expect("writing the input");
    let _ = read_file(&path, ONELF_ICON);
}

/// The file that the `onelf` target reads out of a package.
pub const ONELF_ICON: &str = ".onelf/icons/default.png";

/// A onelf file made of `data`: the length of the manifest in two bytes, the
/// manifest, and the payload. `kind` says how the payload is stored.
pub fn wrap_onelf(kind: u8, data: &[u8]) -> Option<Vec<u8>> {
    let (len, data) = data.split_at_checked(2)?;
    let len = u16::from_le_bytes([len[0], len[1]]).into();
    let (manifest, payload) = data.split_at_checked(len)?;
    let (flags, payload, dict_size) = match kind {
        b'r' => (Flags::STORED, payload.to_vec(), 0),
        b'i' => (Flags::STIPPLE_PAYLOAD, image(payload)?, 0),
        // The payload is its own dictionary.
        b'd' => (Flags::HAS_DICT, payload.to_vec(), payload.len() as u32),
        _ => (Flags::empty(), payload.to_vec(), 0),
    };
    let compressed = zstd::bulk::compress(manifest, 1).ok()?;
    let footer = Footer {
        format_version: 1,
        flags,
        manifest_offset: payload.len() as u64,
        manifest_compressed: compressed.len() as u64,
        manifest_original: manifest.len() as u64,
        payload_offset: 0,
        payload_size: payload.len() as u64,
        dict_offset: 0,
        dict_size,
        manifest_checksum: manifest_checksum(manifest).ok()?,
    };
    let mut file = payload;
    file.extend_from_slice(&compressed);
    footer.write_to(&mut file).ok()?;
    Some(file)
}

/// A stipplefs image that holds one file with `content`.
fn image(content: &[u8]) -> Option<Vec<u8>> {
    let mut builder = Builder::new(Options::default()).ok()?;
    let file = Node::File {
        content: content.to_vec(),
        mode: 0o644,
        uid: 0,
        gid: 0,
        link_group: None,
    };
    builder.insert(b"icon.png", file).ok()?;
    builder.build().ok()
}

/// A desktop entry that an app wrote for itself, with `@` for its install
/// directory. Moving it to another install changes nothing but that
/// directory, and the entry then belongs to the other install.
pub fn desktop_entry(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let root = scratch();
    let dir = |name: &str| {
        let dir = root.path().join(name);
        fs::create_dir(&dir).expect("creating a directory");
        dir
    };
    let (desktop, old, new) = (dir("desktop"), dir("old"), dir("new"));
    for install in [&old, &new] {
        fs::write(install.join("app"), "").expect("writing the program");
    }
    let path_text = |path: &Path| path.to_str().expect("a UTF-8 path").to_owned();
    let (old_text, new_text) = (path_text(&old), path_text(&new));
    if text.contains(&new_text) {
        return;
    }
    let entry = desktop.join("app.desktop");
    let before = text.replace('@', &old_text);
    fs::write(&entry, &before).expect("writing the entry");

    app_entries::move_between(&desktop, &old, &new);

    let after = fs::read_to_string(&entry).expect("reading the entry");
    if after != before {
        assert_eq!(after.replace(&new_text, &old_text), before);
        let of = |install| app_entries::find(&desktop, install).expect("finding entries");
        assert!(of(&old).is_empty(), "{after:?}");
        assert_eq!(of(&new).len(), 1, "{after:?}");
    }
}
