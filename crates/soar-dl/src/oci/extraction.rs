//! Protect manifest output names while extracting user-requested layers.

use std::{
    io,
    path::{Path, PathBuf},
};

use super::{DownloadError, LayerOutput, OciDownload, OutputPolicy, PlannedLayer};
use crate::staging::GuardedExtraction;

pub(super) enum Extraction {
    Install(PathBuf),
    User(GuardedExtraction),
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
        let output = std::env::current_dir()?.join(output_dir).canonicalize()?;
        let reserved = plans
            .iter()
            .filter_map(|plan| plan.path.file_name())
            .map(|name| output.join(name))
            .collect();
        Ok(Some(Self::User(GuardedExtraction::new(target, reserved)?)))
    }

    pub(super) fn unpack(&self, archive: &Path) -> Result<(), DownloadError> {
        match self {
            Self::Install(dir) => Ok(compak::extract_archive(archive, dir)?),
            Self::User(extraction) => extraction.unpack(archive),
        }
    }
}
