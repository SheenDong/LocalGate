use crate::storage::credential_store::{CredentialError, CredentialStore};
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

const KEY_SIZE: usize = 32;
const NONCE_SIZE: usize = 12;

#[derive(Debug)]
pub struct EncryptedCredentialStore {
    path: PathBuf,
    key: [u8; KEY_SIZE],
    values: Mutex<HashMap<String, String>>,
}

#[derive(Serialize, Deserialize)]
struct CredentialFile {
    values: HashMap<String, String>,
}

impl EncryptedCredentialStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CredentialError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|_| CredentialError::Unavailable)?;
        }
        let key_path = path.with_extension("key");
        let key = load_or_create_key(&key_path)?;
        let values = if path.exists() {
            decrypt_values(&path, &key)?
        } else {
            HashMap::new()
        };
        Ok(Self {
            path,
            key,
            values: Mutex::new(values),
        })
    }

    fn save(&self, values: &HashMap<String, String>) -> Result<(), CredentialError> {
        let plaintext = serde_json::to_vec(&CredentialFile {
            values: values.clone(),
        })
        .map_err(|_| CredentialError::Unavailable)?;
        let unbound = aead::UnboundKey::new(&aead::AES_256_GCM, &self.key)
            .map_err(|_| CredentialError::Unavailable)?;
        let key = aead::LessSafeKey::new(unbound);
        let mut nonce_bytes = [0u8; NONCE_SIZE];
        SystemRandom::new()
            .fill(&mut nonce_bytes)
            .map_err(|_| CredentialError::Unavailable)?;
        let nonce = aead::Nonce::assume_unique_for_key(nonce_bytes);
        let mut ciphertext = plaintext;
        key.seal_in_place_append_tag(nonce, aead::Aad::empty(), &mut ciphertext)
            .map_err(|_| CredentialError::Unavailable)?;
        let mut encoded = nonce_bytes.to_vec();
        encoded.extend_from_slice(&ciphertext);
        let temporary = self.path.with_extension("enc.tmp");
        fs::write(&temporary, encoded).map_err(|_| CredentialError::Unavailable)?;
        set_private_permissions(&temporary)?;
        fs::rename(&temporary, &self.path).map_err(|_| CredentialError::Unavailable)?;
        set_private_permissions(&self.path)
    }
}

impl CredentialStore for EncryptedCredentialStore {
    fn put(&self, provider_id: &str, secret: &str) -> Result<(), CredentialError> {
        let mut values = self
            .values
            .lock()
            .map_err(|_| CredentialError::LockPoisoned)?;
        values.insert(provider_id.to_string(), secret.to_string());
        self.save(&values)
    }

    fn get(&self, provider_id: &str) -> Result<Option<String>, CredentialError> {
        self.values
            .lock()
            .map_err(|_| CredentialError::LockPoisoned)
            .map(|values| values.get(provider_id).cloned())
    }

    fn delete(&self, provider_id: &str) -> Result<(), CredentialError> {
        let mut values = self
            .values
            .lock()
            .map_err(|_| CredentialError::LockPoisoned)?;
        values.remove(provider_id);
        self.save(&values)
    }
}

fn load_or_create_key(path: &Path) -> Result<[u8; KEY_SIZE], CredentialError> {
    if path.exists() {
        let bytes = fs::read(path).map_err(|_| CredentialError::Unavailable)?;
        let key: [u8; KEY_SIZE] = bytes.try_into().map_err(|_| CredentialError::Unavailable)?;
        set_private_permissions(path)?;
        return Ok(key);
    }
    let mut key = [0u8; KEY_SIZE];
    SystemRandom::new()
        .fill(&mut key)
        .map_err(|_| CredentialError::Unavailable)?;
    fs::write(path, key).map_err(|_| CredentialError::Unavailable)?;
    set_private_permissions(path)?;
    Ok(key)
}

fn decrypt_values(
    path: &Path,
    key_bytes: &[u8; KEY_SIZE],
) -> Result<HashMap<String, String>, CredentialError> {
    let mut encoded = fs::read(path).map_err(|_| CredentialError::Unavailable)?;
    if encoded.len() <= NONCE_SIZE {
        return Err(CredentialError::Unavailable);
    }
    let nonce_bytes: [u8; NONCE_SIZE] = encoded[..NONCE_SIZE]
        .try_into()
        .map_err(|_| CredentialError::Unavailable)?;
    let nonce = aead::Nonce::assume_unique_for_key(nonce_bytes);
    let unbound = aead::UnboundKey::new(&aead::AES_256_GCM, key_bytes)
        .map_err(|_| CredentialError::Unavailable)?;
    let key = aead::LessSafeKey::new(unbound);
    let plaintext = key
        .open_in_place(nonce, aead::Aad::empty(), &mut encoded[NONCE_SIZE..])
        .map_err(|_| CredentialError::Unavailable)?;
    serde_json::from_slice::<CredentialFile>(plaintext)
        .map(|file| file.values)
        .map_err(|_| CredentialError::Unavailable)
}

fn set_private_permissions(path: &Path) -> Result<(), CredentialError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|_| CredentialError::Unavailable)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::EncryptedCredentialStore;
    use crate::storage::credential_store::CredentialStore;

    #[test]
    fn persists_credentials_without_writing_plaintext() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("credentials.enc");
        let store = EncryptedCredentialStore::open(&path).unwrap();
        store.put("provider-1", "secret-value").unwrap();
        drop(store);

        let bytes = std::fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("secret-value"));

        let reopened = EncryptedCredentialStore::open(&path).unwrap();
        assert_eq!(
            reopened.get("provider-1").unwrap().as_deref(),
            Some("secret-value")
        );
    }
}
