//! Facts about this machine: default device name and data profile.
//! (The OS description comes from `kr_session::os_description`, shared with kr-cli.)

/// The machine's host name without a `.local`-style suffix.
pub fn default_display_name() -> String {
    clean_hostname(&gethostname::gethostname().to_string_lossy()).unwrap_or_else(|| "KOOMPI Remote device".into())
}

fn clean_hostname(raw: &str) -> Option<String> {
    let mut name = raw.trim();
    for suffix in [".local", ".lan", ".localdomain", ".home"] {
        if name.len() > suffix.len() && name.to_ascii_lowercase().ends_with(suffix) {
            name = &name[..name.len() - suffix.len()];
            break;
        }
    }
    (!name.is_empty()).then(|| name.to_string())
}

/// `KR_PROFILE` (ARCHITECTURE §5.4): a separate data dir per profile.
/// Blank ⇒ default profile. `kr_session::default_data_dir` sanitises the
/// name (same rule as kr-cli's `--profile`).
pub fn profile_from_env() -> Result<Option<String>, String> {
    match std::env::var("KR_PROFILE") {
        Ok(p) => Ok(clean_profile(&p)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => Err("KR_PROFILE is not valid UTF-8".into()),
    }
}

fn clean_profile(raw: &str) -> Option<String> {
    let p = raw.trim();
    (!p.is_empty()).then(|| p.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostnames() {
        assert_eq!(clean_hostname("Sokhas-MacBook-Pro.local").as_deref(), Some("Sokhas-MacBook-Pro"));
        assert_eq!(clean_hostname(" lab-pc-7 ").as_deref(), Some("lab-pc-7"));
        assert_eq!(clean_hostname("box.LAN").as_deref(), Some("box"));
        assert_eq!(clean_hostname(".local").as_deref(), Some(".local"));
        assert_eq!(clean_hostname("  "), None);
        assert!(!default_display_name().is_empty());
    }

    #[test]
    fn profiles() {
        assert_eq!(clean_profile(""), None);
        assert_eq!(clean_profile("  "), None);
        assert_eq!(clean_profile(" b "), Some("b".into()));
    }
}
