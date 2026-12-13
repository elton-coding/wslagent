//! API keys kept in Windows Credential Manager (encrypted per user by
//! Windows), never written to the Linux file system. `wslagent run` passes
//! them to the agent as environment variables through `WSLENV`.

/// Prefix of the credential target names, e.g. `WSLAgent/ANTHROPIC_API_KEY`.
pub const TARGET_PREFIX: &str = "WSLAgent/";

/// Environment variable names: `[A-Z_][A-Z0-9_]*`, at most 128 characters.
pub fn is_valid_var(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// `WSLENV` value that passes `vars` (plus whatever was already in `existing`).
pub fn wslenv(existing: Option<&str>, vars: &[String]) -> String {
    let mut parts: Vec<String> = existing
        .unwrap_or("")
        .split(':')
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect();
    for var in vars {
        if !parts
            .iter()
            .any(|p| p.split('/').next() == Some(var.as_str()))
        {
            parts.push(var.clone());
        }
    }
    parts.join(":")
}

#[cfg(windows)]
mod imp {
    use super::TARGET_PREFIX;
    use std::io;
    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredEnumerateW,
        CredFree, CredReadW, CredWriteW,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn target(var: &str) -> Vec<u16> {
        wide(&format!("{TARGET_PREFIX}{var}"))
    }

    /// Store (or replace) a secret.
    pub fn set(var: &str, secret: &str) -> io::Result<()> {
        let mut name = target(var);
        let mut user = wide(var);
        let blob = secret.as_bytes();
        // SAFETY: every pointer refers to a live buffer for the duration of the call.
        let ok = unsafe {
            let mut cred: CREDENTIALW = std::mem::zeroed();
            cred.Type = CRED_TYPE_GENERIC;
            cred.TargetName = name.as_mut_ptr();
            cred.UserName = user.as_mut_ptr();
            cred.CredentialBlobSize = blob.len() as u32;
            cred.CredentialBlob = blob.as_ptr() as *mut u8;
            cred.Persist = CRED_PERSIST_LOCAL_MACHINE;
            CredWriteW(&cred, 0)
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn get(var: &str) -> Option<String> {
        let name = target(var);
        let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: `cred` receives a buffer owned by the system, freed with CredFree.
        unsafe {
            if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) == 0 {
                return None;
            }
            let c = &*cred;
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
            let secret = String::from_utf8(bytes.to_vec()).ok();
            CredFree(cred as *const _);
            secret
        }
    }

    /// `true` if a secret was deleted.
    pub fn delete(var: &str) -> bool {
        let name = target(var);
        // SAFETY: `name` is a valid NUL-terminated string.
        unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) != 0 }
    }

    /// Names of all stored variables, sorted.
    pub fn list() -> Vec<String> {
        let filter = wide(&format!("{TARGET_PREFIX}*"));
        let mut count = 0u32;
        let mut creds: *mut *mut CREDENTIALW = std::ptr::null_mut();
        let mut names = Vec::new();
        // SAFETY: on success `creds` points at `count` credential pointers,
        // all freed together with CredFree.
        unsafe {
            if CredEnumerateW(filter.as_ptr(), 0, &mut count, &mut creds) == 0 {
                return names;
            }
            for i in 0..count as usize {
                let c = &**creds.add(i);
                let mut len = 0;
                while *c.TargetName.add(len) != 0 {
                    len += 1;
                }
                let target =
                    String::from_utf16_lossy(std::slice::from_raw_parts(c.TargetName, len));
                if let Some(var) = target.strip_prefix(TARGET_PREFIX) {
                    names.push(var.to_owned());
                }
            }
            CredFree(creds as *const _);
        }
        names.sort();
        names
    }
}

#[cfg(windows)]
pub use imp::{delete, get, list, set};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variable_names() {
        assert!(is_valid_var("ANTHROPIC_API_KEY"));
        assert!(!is_valid_var("anthropic"));
        assert!(!is_valid_var("1KEY"));
        assert!(!is_valid_var("A-B"));
    }

    #[test]
    fn wslenv_merges_without_duplicates() {
        let vars = vec!["A".to_owned(), "B".to_owned()];
        assert_eq!(wslenv(None, &vars), "A:B");
        assert_eq!(
            wslenv(Some("USERPROFILE/p:A/u"), &vars),
            "USERPROFILE/p:A/u:B"
        );
    }
}
