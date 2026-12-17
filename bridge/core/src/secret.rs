//! Secrets at rest (the device token, an OpenShock token). On Windows they are sealed with DPAPI for
//! the current Windows user, so copying `bridge.json` to another account or PC does not leak them.
//! Elsewhere (Linux) they are only base64 encoded, and the settings file is readable by the user alone
//! (mode 0600); the mobile shell keeps no OSC secrets.
//!
//! On disk a sealed value is `dpapi1:<base64>` or `b64:<base64>`. Anything else is a plain value from
//! an older version; [`is_sealed`] tells the settings loader to write it back sealed.

use anyhow::{anyhow, Result};
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;

const DPAPI: &str = "dpapi1:";
const PLAIN: &str = "b64:";

/// Whether a stored string is already in the sealed format.
pub fn is_sealed(stored: &str) -> bool {
    stored.starts_with(DPAPI) || stored.starts_with(PLAIN)
}

pub fn seal(secret: &str) -> Result<String> {
    #[cfg(windows)]
    {
        let blob = dpapi::protect(secret.as_bytes())?;
        Ok(format!("{DPAPI}{}", STANDARD.encode(blob)))
    }
    #[cfg(not(windows))]
    {
        Ok(format!("{PLAIN}{}", STANDARD.encode(secret.as_bytes())))
    }
}

/// Opens a sealed value. A value without a known prefix is taken as a plain legacy value.
pub fn unseal(stored: &str) -> Result<String> {
    if let Some(b) = stored.strip_prefix(DPAPI) {
        let blob = STANDARD.decode(b)?;
        #[cfg(windows)]
        {
            let bytes = dpapi::unprotect(&blob)?;
            return Ok(String::from_utf8(bytes)?);
        }
        #[cfg(not(windows))]
        {
            let _ = blob;
            return Err(anyhow!("this secret was sealed with Windows DPAPI"));
        }
    }
    if let Some(b) = stored.strip_prefix(PLAIN) {
        return Ok(String::from_utf8(STANDARD.decode(b)?).map_err(|e| anyhow!(e))?);
    }
    Ok(stored.to_owned())
}

/// `#[serde(with = "crate::secret::opt")]` for an `Option<String>` that is sealed on disk.
/// A value that cannot be opened (another Windows user, a broken file) loads as `None`.
pub mod opt {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &Option<String>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(v) => s.serialize_some(&super::seal(v).map_err(serde::ser::Error::custom)?),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
        let stored = Option::<String>::deserialize(d)?;
        Ok(stored.and_then(|v| super::unseal(&v).map_err(|e| tracing::warn!("secret unreadable: {e}")).ok()))
    }
}

#[cfg(windows)]
mod dpapi {
    use anyhow::{anyhow, Result};
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    /// Extra entropy so other programs that call DPAPI for this user cannot open it by accident.
    const ENTROPY: &[u8] = b"nyamote-bridge/secret/v1";

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 }
    }

    fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY: DPAPI returned `cbData` bytes at `pbData`, allocated with LocalAlloc.
        let v = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize) }.to_vec();
        unsafe {
            let _ = LocalFree(Some(HLOCAL(out.pbData as _)));
        }
        v
    }

    pub fn protect(data: &[u8]) -> Result<Vec<u8>> {
        let input = blob(data);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: every pointer is valid for the call; `out` is freed in `take`.
        unsafe {
            CryptProtectData(&input, None, Some(&entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
                .map_err(|e| anyhow!("CryptProtectData: {e}"))?;
        }
        Ok(take(out))
    }

    pub fn unprotect(data: &[u8]) -> Result<Vec<u8>> {
        let input = blob(data);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: as above.
        unsafe {
            CryptUnprotectData(&input, None, Some(&entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
                .map_err(|e| anyhow!("CryptUnprotectData: {e}"))?;
        }
        Ok(take(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_round_trip() {
        let sealed = seal("tok_secret_123").unwrap();
        assert!(is_sealed(&sealed));
        assert!(!sealed.contains("tok_secret_123"));
        assert_eq!(unseal(&sealed).unwrap(), "tok_secret_123");
    }

    #[test]
    fn legacy_plain_values_pass_through() {
        assert!(!is_sealed("abc"));
        assert_eq!(unseal("abc").unwrap(), "abc");
        assert_eq!(unseal("b64:aGk=").unwrap(), "hi");
    }

    #[cfg(windows)]
    #[test]
    fn tampered_dpapi_value_fails() {
        let mut sealed = seal("x").unwrap();
        sealed.truncate(sealed.len() - 4);
        sealed.push_str("AAAA");
        assert!(unseal(&sealed).is_err());
    }
}
