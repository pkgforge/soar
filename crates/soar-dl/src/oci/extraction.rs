//! Protect manifest output names while extracting user-requested layers.

use std::{
    collections::HashSet,
    fs::{self, Permissions},
    io::{self, ErrorKind},
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    sync::Mutex,
};

use super::{DownloadError, LayerOutput, OciDownload, OutputPolicy, PlannedLayer};

pub(super) enum Extraction {
    Install(PathBuf),
    User {
        dir: PathBuf,
        reserved: HashSet<PathBuf>,
        publish: Mutex<()>,
    },
}

fn collision(path: &Path) -> io::Error {
    io::Error::new(
        ErrorKind::AlreadyExists,
        format!("cannot extract over {}", path.display()),
    )
}

impl Extraction {
    pub(super) fn for_layers(
        dl: &OciDownload,
        plans: &[PlannedLayer<'_>],
        output_dir: &Path,
    ) -> io::Result<Option<Self>> {
        if !dl.extract || plans.iter().all(|p| matches!(p.output, LayerOutput::Reuse)) {
            return Ok(None);
        }
        let target = dl.extract_to.as_deref().unwrap_or(output_dir);
        if matches!(dl.policy, OutputPolicy::InstallCache) {
            return Ok(Some(Self::Install(target.to_path_buf())));
        }
        let mut dir = std::env::current_dir()?;
        let output = dir.join(output_dir).canonicalize()?;
        let reserved: HashSet<_> = plans
            .iter()
            .filter_map(|plan| plan.path.file_name())
            .map(|name| output.join(name))
            .collect();
        // Resolve each existing ancestor before creating anything below it:
        // an extraction root may itself occupy a planned layer's path.
        for component in target.components() {
            dir.push(component);
            if reserved.contains(&dir) {
                return Err(collision(&dir));
            }
            match dir.canonicalize() {
                Ok(existing) => dir = existing,
                Err(e) if e.kind() == ErrorKind::NotFound => fs::create_dir(&dir)?,
                Err(e) => return Err(e),
            }
        }
        Ok(Some(Self::User {
            dir,
            reserved,
            publish: Mutex::new(()),
        }))
    }

    pub(super) fn unpack(&self, archive: &Path) -> Result<(), DownloadError> {
        let (dir, reserved, publish) = match self {
            Self::Install(dir) => return Ok(compak::extract_archive(archive, dir)?),
            Self::User {
                dir,
                reserved,
                publish,
            } => (dir, reserved, publish),
        };
        // compak exposes no member iterator. Unpack privately, then merge
        // disjoint entries into real directories without following links.
        let stage = tempfile::Builder::new()
            .permissions(Permissions::from_mode(0o700))
            .tempdir_in(dir)?;
        compak::extract_archive(archive, stage.path())?;
        let _guard = publish
            .lock()
            .map_err(|_| io::Error::other("layer extraction interrupted"))?;
        let mut pending = Vec::new();
        let mut dirs = vec![(stage.path().to_owned(), dir.clone())];
        while let Some((src, dst)) = dirs.pop() {
            for entry in fs::read_dir(src)? {
                let entry = entry?;
                let path = dst.join(entry.file_name());
                if reserved.contains(&path) {
                    return Err(collision(&path).into());
                }
                match path.symlink_metadata() {
                    Ok(meta) if meta.is_dir() && entry.file_type()?.is_dir() => {
                        dirs.push((entry.path(), path))
                    }
                    Ok(_) => return Err(collision(&path).into()),
                    Err(e) if e.kind() == ErrorKind::NotFound => pending.push((entry.path(), path)),
                    Err(e) => return Err(e.into()),
                }
            }
        }
        for (src, dst) in pending {
            tempfile::TempPath::try_from_path(src)?
                .persist_noclobber(dst)
                .map_err(|e| e.error)?;
        }
        Ok(())
    }
}
