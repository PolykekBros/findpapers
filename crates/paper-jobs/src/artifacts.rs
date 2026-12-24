use crate::{JobArtifact, JobError, Result};
use std::path::{Component, Path, PathBuf};

pub struct FilesystemArtifactStore {
    root: PathBuf,
}

impl FilesystemArtifactStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub async fn write(
        &self,
        job_id: i64,
        name: &str,
        content_type: &str,
        contents: &[u8],
    ) -> Result<JobArtifact> {
        if job_id <= 0 || !valid_artifact_name(name) {
            return Err(JobError::InvalidRequest(
                "artifact needs a positive job ID and a simple file name".to_string(),
            ));
        }

        let relative_path = format!("{job_id}/{name}");
        let path = self.root.join(&relative_path);
        let parent = path.parent().ok_or_else(|| {
            JobError::InvalidRequest("artifact path has no parent directory".to_string())
        })?;
        tokio::fs::create_dir_all(parent).await?;
        tokio::fs::write(&path, contents).await?;

        Ok(JobArtifact {
            name: name.to_string(),
            relative_path,
            content_type: content_type.to_string(),
        })
    }

    pub async fn read(&self, artifact: &JobArtifact) -> Result<Vec<u8>> {
        let relative = Path::new(&artifact.relative_path);
        let components = relative.components().collect::<Vec<_>>();
        if components.len() != 2
            || components
                .iter()
                .any(|component| !matches!(component, Component::Normal(_)))
            || !valid_artifact_name(&artifact.name)
            || components[1].as_os_str() != std::ffi::OsStr::new(&artifact.name)
        {
            return Err(JobError::InvalidRequest(
                "artifact reference contains an invalid relative path".to_string(),
            ));
        }
        Ok(tokio::fs::read(self.root.join(relative)).await?)
    }
}

fn valid_artifact_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}
