use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupManifest {
    pub original_path: PathBuf,
    pub backup_path: PathBuf,
    pub checksum: String,
}

impl serde::Serialize for BackupManifest {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("BackupManifest", 3)?;
        state.serialize_field("originalPath", &self.original_path.to_string_lossy())?;
        state.serialize_field("backupPath", &self.backup_path.to_string_lossy())?;
        state.serialize_field("checksum", &self.checksum)?;
        state.end()
    }
}

impl<'de> serde::Deserialize<'de> for BackupManifest {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Raw {
            original_path: String,
            backup_path: String,
            checksum: String,
        }
        let raw = Raw::deserialize(deserializer)?;
        Ok(Self {
            original_path: raw.original_path.into(),
            backup_path: raw.backup_path.into(),
            checksum: raw.checksum,
        })
    }
}

pub fn checksum(contents: &[u8]) -> String {
    let mut digest = Sha256::new();
    digest.update(contents);
    format!("{:x}", digest.finalize())
}

pub fn backup_and_replace(
    path: &Path,
    updated_contents: &[u8],
) -> Result<BackupManifest, std::io::Error> {
    let original = fs::read(path)?;
    let backup_path = PathBuf::from(format!("{}.llm-router.bak", path.display()));
    fs::write(&backup_path, &original)?;
    atomic_replace(path, updated_contents)?;
    Ok(BackupManifest {
        original_path: path.to_path_buf(),
        backup_path,
        checksum: checksum(&original),
    })
}

pub fn backup_and_replace_with_resource(
    path: &Path,
    updated_contents: &[u8],
    resource_path: &Path,
    resource_contents: &[u8],
) -> Result<BackupManifest, std::io::Error> {
    let manifest = backup_and_replace(path, updated_contents)?;
    if let Err(error) = atomic_replace(resource_path, resource_contents) {
        restore(&manifest)?;
        return Err(error);
    }
    Ok(manifest)
}

pub fn replace_managed(path: &Path, updated_contents: &[u8]) -> Result<(), std::io::Error> {
    atomic_replace(path, updated_contents)
}

pub fn replace_managed_with_resource(
    path: &Path,
    updated_contents: &[u8],
    resource_path: &Path,
    resource_contents: &[u8],
) -> Result<(), std::io::Error> {
    replace_managed_with_resource_state(
        path,
        updated_contents,
        resource_path,
        Some(resource_contents),
    )
}

pub fn restore_managed_with_resource(
    path: &Path,
    previous_contents: &[u8],
    resource_path: &Path,
    previous_resource: Option<&[u8]>,
) -> Result<(), std::io::Error> {
    replace_managed_with_resource_state(path, previous_contents, resource_path, previous_resource)
}

fn replace_managed_with_resource_state(
    path: &Path,
    updated_contents: &[u8],
    resource_path: &Path,
    resource_contents: Option<&[u8]>,
) -> Result<(), std::io::Error> {
    let previous_contents = fs::read(path)?;
    let previous_resource = match fs::read(resource_path) {
        Ok(contents) => Some(contents),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };

    atomic_replace(path, updated_contents)?;
    if let Err(error) = replace_resource(resource_path, resource_contents) {
        let primary_restore = atomic_replace(path, &previous_contents);
        let resource_restore = replace_resource(resource_path, previous_resource.as_deref());
        if primary_restore.is_err() || resource_restore.is_err() {
            return Err(std::io::Error::other(format!(
                "{error}；主配置恢复结果: {primary_restore:?}；资源恢复结果: {resource_restore:?}"
            )));
        }
        return Err(error);
    }

    Ok(())
}

fn replace_resource(path: &Path, contents: Option<&[u8]>) -> Result<(), std::io::Error> {
    match contents {
        Some(contents) => atomic_replace(path, contents),
        None => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        },
    }
}

pub fn restore(manifest: &BackupManifest) -> Result<(), std::io::Error> {
    let original = fs::read(&manifest.backup_path)?;
    if checksum(&original) != manifest.checksum {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "backup checksum mismatch",
        ));
    }
    fs::write(&manifest.original_path, original)
}

pub fn restore_from_backup(path: &Path) -> Result<(), std::io::Error> {
    let backup_path = PathBuf::from(format!("{}.llm-router.bak", path.display()));
    let original = fs::read(&backup_path)?;
    fs::write(path, original)
}

pub fn restore_from_backup_and_remove_resource(
    path: &Path,
    resource_path: &Path,
) -> Result<(), std::io::Error> {
    restore_from_backup(path)?;
    if let Err(error) = fs::remove_file(resource_path) {
        if error.kind() != std::io::ErrorKind::NotFound {
            return Err(error);
        }
    }
    Ok(())
}

fn atomic_replace(path: &Path, contents: &[u8]) -> Result<(), std::io::Error> {
    let temporary_path = PathBuf::from(format!("{}.llm-router.tmp", path.display()));
    if let Err(error) = fs::write(&temporary_path, contents) {
        return Err(error);
    }
    if let Err(error) = fs::rename(&temporary_path, path) {
        let _ = fs::remove_file(&temporary_path);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        backup_and_replace, backup_and_replace_with_resource, checksum, replace_managed,
        replace_managed_with_resource, restore, restore_from_backup_and_remove_resource,
    };
    use std::fs;

    #[test]
    fn backup_checksum_and_byte_restoration_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.json");
        fs::write(&path, br#"{"provider":"original","other":true}"#).unwrap();
        let manifest = backup_and_replace(&path, br#"{"provider":"router","other":true}"#).unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            br#"{"provider":"router","other":true}"#
        );
        assert_eq!(
            manifest.checksum,
            checksum(br#"{"provider":"original","other":true}"#)
        );
        restore(&manifest).unwrap();
        assert_eq!(
            fs::read(&path).unwrap(),
            br#"{"provider":"original","other":true}"#
        );
    }

    #[test]
    fn localgate_owned_resource_is_atomic_and_removed_when_primary_backup_restores() {
        let directory = tempfile::tempdir().unwrap();
        let config_path = directory.path().join("config.toml");
        let resource_path = directory.path().join("localgate-model-catalog.json");
        fs::write(&config_path, b"model = \"original\"\n").unwrap();

        backup_and_replace_with_resource(
            &config_path,
            b"model = \"localgate\"\n",
            &resource_path,
            br#"{"models":[]}"#,
        )
        .unwrap();

        assert_eq!(fs::read(&config_path).unwrap(), b"model = \"localgate\"\n");
        assert_eq!(fs::read(&resource_path).unwrap(), br#"{"models":[]}"#);
        assert!(!resource_path.with_extension("json.llm-router.tmp").exists());

        restore_from_backup_and_remove_resource(&config_path, &resource_path).unwrap();

        assert_eq!(fs::read(&config_path).unwrap(), b"model = \"original\"\n");
        assert!(!resource_path.exists());
    }

    #[test]
    fn failed_resource_write_restores_the_primary_config() {
        let directory = tempfile::tempdir().unwrap();
        let config_path = directory.path().join("config.toml");
        let resource_path = directory
            .path()
            .join("missing")
            .join("localgate-model-catalog.json");
        fs::write(&config_path, b"model = \"original\"\n").unwrap();

        assert!(
            backup_and_replace_with_resource(
                &config_path,
                b"model = \"localgate\"\n",
                &resource_path,
                br#"{"models":[]}"#,
            )
            .is_err()
        );

        assert_eq!(fs::read(&config_path).unwrap(), b"model = \"original\"\n");
    }

    #[test]
    fn managed_update_preserves_the_first_takeover_backup() {
        let directory = tempfile::tempdir().unwrap();
        let config_path = directory.path().join("config.toml");
        let backup_path = directory.path().join("config.toml.llm-router.bak");
        fs::write(&config_path, b"model = \"external\"\n").unwrap();

        backup_and_replace(&config_path, b"model = \"localgate-a\"\n").unwrap();
        replace_managed(&config_path, b"model = \"localgate-b\"\n").unwrap();

        assert_eq!(fs::read(&backup_path).unwrap(), b"model = \"external\"\n");
        assert_eq!(
            fs::read(&config_path).unwrap(),
            b"model = \"localgate-b\"\n"
        );
    }

    #[test]
    fn failed_managed_resource_update_restores_primary_and_existing_resource() {
        let directory = tempfile::tempdir().unwrap();
        let config_path = directory.path().join("config.toml");
        let resource_path = directory.path().join("localgate-model-catalog.json");
        let resource_temporary_path = directory
            .path()
            .join("localgate-model-catalog.json.llm-router.tmp");
        fs::write(&config_path, b"model = \"localgate-a\"\n").unwrap();
        fs::write(&resource_path, br#"{"models":["model-a"]}"#).unwrap();
        fs::create_dir(&resource_temporary_path).unwrap();

        assert!(
            replace_managed_with_resource(
                &config_path,
                b"model = \"localgate-b\"\n",
                &resource_path,
                br#"{"models":["model-b"]}"#,
            )
            .is_err()
        );

        assert_eq!(
            fs::read(&config_path).unwrap(),
            b"model = \"localgate-a\"\n"
        );
        assert_eq!(
            fs::read(&resource_path).unwrap(),
            br#"{"models":["model-a"]}"#
        );
    }
}
