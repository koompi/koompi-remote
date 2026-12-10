//! Unattended-access passwords: argon2id PHC strings.

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2};

use crate::{Result, SessionError};

/// Longer passwords are rejected without hashing (keeps a hostile viewer from
/// making the host hash megabytes).
pub(crate) const MAX_PASSWORD_LEN: usize = 1024;

pub(crate) fn hash(password: &str) -> Result<String> {
    if password.is_empty() {
        return Err(SessionError::Password("the password must not be empty".into()));
    }
    if password.len() > MAX_PASSWORD_LEN {
        return Err(SessionError::Password(format!("the password must be at most {MAX_PASSWORD_LEN} bytes")));
    }
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|e| SessionError::Password(format!("OS random number generator failed: {e}")))?;
    let salt = SaltString::encode_b64(&salt).map_err(|e| SessionError::Password(e.to_string()))?;
    // Argon2::default() = argon2id v19, m = 19 MiB, t = 2, p = 1 (OWASP baseline).
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| SessionError::Password(e.to_string()))
}

/// Check `password` against a PHC string from [`crate::hash_password`].
///
/// The comparison of the derived hashes is constant-time. Returns `false` for
/// malformed hashes, non-argon2id hashes and over-long passwords. CPU-heavy
/// (~tens of ms); the service runs it on a blocking thread.
pub fn verify_password(password: &str, phc: &str) -> bool {
    if password.is_empty() || password.len() > MAX_PASSWORD_LEN {
        return false;
    }
    let Ok(parsed) = PasswordHash::new(phc) else {
        return false;
    };
    if parsed.algorithm != Algorithm::Argon2id.ident() {
        return false;
    }
    // Parameters (memory, iterations, salt) come from the PHC string.
    Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_verify() {
        let h = hash("correct horse").unwrap();
        assert!(h.starts_with("$argon2id$v=19$"), "{h}");
        assert!(verify_password("correct horse", &h));
        assert!(!verify_password("correct horsE", &h));
        assert!(!verify_password("", &h));
        // Salted: same password, different hash.
        assert_ne!(h, hash("correct horse").unwrap());
    }

    #[test]
    fn rejects_bad_input() {
        assert!(hash("").is_err());
        assert!(hash(&"x".repeat(MAX_PASSWORD_LEN + 1)).is_err());
        assert!(!verify_password("pw", "not a phc string"));
        assert!(!verify_password("pw", ""));
        // argon2i hash of "password" (other variant) is refused.
        assert!(!verify_password(
            "password",
            "$argon2i$v=19$m=16,t=2,p=1$c29tZXNhbHQ$DhdvOSFzW2Tf7jIgPbSnQg"
        ));
    }
}
