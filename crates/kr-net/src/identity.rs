//! Long-term ed25519 device identity and the signatures built on it.
//!
//! Every signature made with the identity key is domain-separated with a
//! context string, so a signature produced for one purpose (e.g. answering a
//! rendezvous challenge) can never be replayed for another (e.g. binding a
//! Noise channel), even if an attacker chooses the signed bytes.

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use kr_proto::PeerId;

use crate::error::{NetError, rng_error};

/// File format: 5-byte magic/version header followed by the 32-byte ed25519 seed.
const FILE_MAGIC: &[u8; 5] = b"KRID\x01";
const FILE_LEN: usize = FILE_MAGIC.len() + 32;

/// Signed by a client when answering the rendezvous `Hello` challenge:
/// `REGISTER_CONTEXT || challenge`.
pub const REGISTER_CONTEXT: &[u8] = b"koompi-remote/v1/rendezvous-register\0";
/// Signed by each peer after the Noise handshake:
/// `CHANNEL_BINDING_CONTEXT || role byte ('I' viewer / 'R' host) || handshake hash`.
pub const CHANNEL_BINDING_CONTEXT: &[u8] = b"koompi-remote/v1/channel-binding\0";

/// A device's long-term ed25519 keypair. Its public key determines the
/// device's [`PeerId`].
///
/// `Debug` never prints the secret key.
pub struct Identity {
    signing: SigningKey,
    public: [u8; 32],
    peer_id: PeerId,
}

impl Identity {
    /// Load the identity stored at `path`, or create (and persist) a fresh one
    /// if the file does not exist.
    ///
    /// * Missing parent directories are created (mode 0700 on Unix).
    /// * The key file is written atomically with mode 0600 on Unix; if an
    ///   existing file is group/world accessible its permissions are tightened.
    /// * A corrupt file is reported as [`NetError::IdentityFile`] and left
    ///   untouched — silently replacing it would change the device's ID.
    pub fn load_or_create(path: &Path) -> Result<Self, NetError> {
        match fs::read(path) {
            Ok(bytes) => {
                tighten_permissions(path);
                Self::decode_file(path, &bytes)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let identity = Self::generate()?;
                match identity.persist_new(path)? {
                    Persisted::Written => {
                        tracing::info!(peer_id = %identity.peer_id, "created new device identity");
                        Ok(identity)
                    }
                    // Lost a creation race against another process: use its key.
                    Persisted::AlreadyExists => Self::load_or_create(path),
                }
            }
            Err(e) => Err(NetError::Io(e)),
        }
    }

    /// Generate a fresh in-memory identity (not persisted).
    pub fn generate() -> Result<Self, NetError> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(rng_error)?;
        let id = Self::from_secret_bytes(&seed);
        seed.fill(0);
        Ok(id)
    }

    /// Build an identity from a 32-byte ed25519 secret seed.
    pub fn from_secret_bytes(secret: &[u8; 32]) -> Self {
        let signing = SigningKey::from_bytes(secret);
        let public = signing.verifying_key().to_bytes();
        Self {
            signing,
            public,
            peer_id: peer_id_for_key(&public),
        }
    }

    /// The ed25519 public key (32 bytes).
    pub fn public_key(&self) -> [u8; 32] {
        self.public
    }

    /// This device's 9-digit address, `PeerId::from_key_digest(BLAKE3(public_key))`.
    pub fn peer_id(&self) -> PeerId {
        self.peer_id
    }

    /// Human-readable key fingerprint (see [`fingerprint_of`]) for the
    /// Settings > About screen and future key pinning.
    pub fn fingerprint(&self) -> String {
        fingerprint_of(&self.public)
    }

    /// Signature answering a rendezvous `ServerMsg::Hello` challenge.
    pub fn sign_register_challenge(&self, challenge: &[u8; 32]) -> [u8; 64] {
        self.sign_parts(&[REGISTER_CONTEXT, challenge])
    }

    /// Signature binding this identity to a Noise handshake (`SessionMsg::Identity`).
    pub(crate) fn sign_channel_binding(&self, role_byte: u8, handshake_hash: &[u8]) -> [u8; 64] {
        self.sign_parts(&[CHANNEL_BINDING_CONTEXT, &[role_byte], handshake_hash])
    }

    fn sign_parts(&self, parts: &[&[u8]]) -> [u8; 64] {
        let msg = parts.concat();
        self.signing.sign(&msg).to_bytes()
    }

    fn decode_file(path: &Path, bytes: &[u8]) -> Result<Self, NetError> {
        let bad = |reason: &str| NetError::IdentityFile {
            path: path.to_path_buf(),
            reason: reason.to_string(),
        };
        if bytes.len() != FILE_LEN {
            return Err(bad(
                "unexpected length (corrupt or not a KOOMPI Remote identity)",
            ));
        }
        let (magic, seed) = bytes.split_at(FILE_MAGIC.len());
        if magic != FILE_MAGIC {
            return Err(bad("unknown format/version header"));
        }
        let mut secret = [0u8; 32];
        secret.copy_from_slice(seed);
        let id = Self::from_secret_bytes(&secret);
        secret.fill(0);
        Ok(id)
    }

    /// Write the key to `path` without ever clobbering an existing file:
    /// write a private temp file, then hard-link it into place (atomic,
    /// fails if the target exists), falling back to rename where hard links
    /// are unsupported.
    fn persist_new(&self, path: &Path) -> Result<Persisted, NetError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            create_private_dir_all(parent)?;
        }
        let mut nonce = [0u8; 8];
        getrandom::fill(&mut nonce).map_err(rng_error)?;
        let tmp = tmp_path(path, u64::from_le_bytes(nonce));

        let mut contents = Vec::with_capacity(FILE_LEN);
        contents.extend_from_slice(FILE_MAGIC);
        contents.extend_from_slice(self.signing.as_bytes());
        let write_result = write_private_file(&tmp, &contents);
        contents.fill(0);
        write_result?;

        let outcome = match fs::hard_link(&tmp, path) {
            Ok(()) => Ok(Persisted::Written),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(Persisted::AlreadyExists),
            Err(_) => fs::rename(&tmp, path)
                .map(|_| Persisted::Written)
                .map_err(NetError::Io),
        };
        let _ = fs::remove_file(&tmp);
        outcome
    }
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identity")
            .field("peer_id", &self.peer_id)
            .field("fingerprint", &self.fingerprint())
            .finish_non_exhaustive()
    }
}

enum Persisted {
    Written,
    AlreadyExists,
}

/// Derive the [`PeerId`] for an ed25519 public key: `from_key_digest(BLAKE3(key))`.
pub fn peer_id_for_key(public_key: &[u8; 32]) -> PeerId {
    PeerId::from_key_digest(blake3::hash(public_key).as_bytes())
}

/// Fingerprint of a public key: the first 128 bits of BLAKE3(key) as eight
/// groups of four upper-case hex digits, e.g. `"3F2A 91C0 ..."`.
pub fn fingerprint_of(public_key: &[u8; 32]) -> String {
    let digest = blake3::hash(public_key);
    let hex: Vec<String> = digest.as_bytes()[..16]
        .chunks(2)
        .map(|c| format!("{:02X}{:02X}", c[0], c[1]))
        .collect();
    hex.join(" ")
}

/// Verify a rendezvous registration signature (used by `kr-server`).
pub fn verify_register_signature(
    public_key: &[u8; 32],
    challenge: &[u8; 32],
    signature: &[u8],
) -> Result<(), NetError> {
    verify_parts(public_key, &[REGISTER_CONTEXT, challenge], signature)
}

/// Verify an ed25519 signature over the concatenation of `parts`.
/// Uses strict verification (rejects small-order keys / malleable signatures).
pub(crate) fn verify_parts(
    public_key: &[u8; 32],
    parts: &[&[u8]],
    signature: &[u8],
) -> Result<(), NetError> {
    let sig_bytes: [u8; 64] = signature.try_into().map_err(|_| NetError::BadSignature)?;
    let key = VerifyingKey::from_bytes(public_key).map_err(|_| NetError::BadSignature)?;
    let sig = Signature::from_bytes(&sig_bytes);
    let msg = parts.concat();
    key.verify_strict(&msg, &sig)
        .map_err(|_| NetError::BadSignature)
}

fn tmp_path(path: &Path, nonce: u64) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    name.push(format!(".tmp-{nonce:016x}"));
    path.with_file_name(name)
}

#[cfg(unix)]
fn write_private_file(path: &Path, contents: &[u8]) -> Result<(), NetError> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(contents)?;
    f.sync_all()?;
    Ok(())
}

#[cfg(not(unix))]
fn write_private_file(path: &Path, contents: &[u8]) -> Result<(), NetError> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    f.write_all(contents)?;
    f.sync_all()?;
    Ok(())
}

#[cfg(unix)]
fn create_private_dir_all(dir: &Path) -> Result<(), NetError> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    Ok(())
}

#[cfg(not(unix))]
fn create_private_dir_all(dir: &Path) -> Result<(), NetError> {
    fs::create_dir_all(dir)?;
    Ok(())
}

#[cfg(unix)]
fn tighten_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = fs::metadata(path)
        && meta.permissions().mode() & 0o077 != 0
    {
        tracing::warn!(path = %path.display(), "identity file was group/world accessible; restricting to 0600");
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
}

#[cfg(not(unix))]
fn tighten_permissions(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_then_load_is_stable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("identity.key");
        let a = Identity::load_or_create(&path).unwrap();
        let b = Identity::load_or_create(&path).unwrap();
        assert_eq!(a.public_key(), b.public_key());
        assert_eq!(a.peer_id(), b.peer_id());
        assert_eq!(a.peer_id(), peer_id_for_key(&a.public_key()));
        // no temp files left behind
        let entries: Vec<_> = fs::read_dir(path.parent().unwrap()).unwrap().collect();
        assert_eq!(entries.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn key_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("identity.key");
        Identity::load_or_create(&path).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        Identity::load_or_create(&path).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn corrupt_file_is_an_error_and_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("identity.key");
        fs::write(&path, b"garbage").unwrap();
        assert!(matches!(
            Identity::load_or_create(&path),
            Err(NetError::IdentityFile { .. })
        ));
        assert_eq!(fs::read(&path).unwrap(), b"garbage");
    }

    #[test]
    fn register_signature_roundtrip_and_domain_separation() {
        let id = Identity::generate().unwrap();
        let challenge = [7u8; 32];
        let sig = id.sign_register_challenge(&challenge);
        verify_register_signature(&id.public_key(), &challenge, &sig).unwrap();
        assert!(verify_register_signature(&id.public_key(), &[8u8; 32], &sig).is_err());
        assert!(verify_register_signature(&id.public_key(), &challenge, &sig[..63]).is_err());
        // A channel-binding signature over the same bytes must not verify as a registration.
        let binding = id.sign_channel_binding(b'I', &challenge);
        assert!(verify_register_signature(&id.public_key(), &challenge, &binding).is_err());
    }

    #[test]
    fn fingerprint_format() {
        let fp = fingerprint_of(&[1u8; 32]);
        assert_eq!(fp.len(), 8 * 4 + 7);
        assert!(
            fp.split(' ')
                .all(|g| g.len() == 4 && g.chars().all(|c| c.is_ascii_hexdigit()))
        );
        let id = Identity::from_secret_bytes(&[9u8; 32]);
        assert!(!format!("{id:?}").contains("signing"));
    }
}
