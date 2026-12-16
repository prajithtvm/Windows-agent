use crate::models::{AiProviderKind, ApiKeyStatus};
use std::path::PathBuf;

const CREDENTIAL_PREFIX: &str = "SKYDESK_AI_KEY_";

fn provider_suffix(provider: &AiProviderKind) -> &'static str {
    match provider {
        AiProviderKind::Openai => "OPENAI",
        AiProviderKind::Anthropic => "ANTHROPIC",
        AiProviderKind::Gemini => "GEMINI",
        AiProviderKind::OpenaiCompatible => "COMPAT",
    }
}

pub fn mask_secret(secret: &str) -> String {
    let trimmed = secret.trim();
    if trimmed.len() <= 8 {
        return "••••••••".to_string();
    }
    let start = &trimmed[..4];
    let end = &trimmed[trimmed.len() - 4..];
    format!("{start}••••{end}")
}

#[cfg(windows)]
pub mod platform {
    use super::{provider_suffix, CREDENTIAL_PREFIX};
    use crate::models::AiProviderKind;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB,
    };

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    fn dpapi_protect(raw: &[u8]) -> Result<Vec<u8>, String> {
        unsafe {
            let input = CRYPT_INTEGER_BLOB {
                cbData: raw.len() as u32,
                pbData: raw.as_ptr() as *mut u8,
            };
            let mut output = CRYPT_INTEGER_BLOB::default();
            CryptProtectData(
                &input,
                PCWSTR::null(),
                None,
                None,
                None,
                0,
                &mut output,
            )
            .map_err(|e| format!("DPAPI CryptProtectData failed: {e}"))?;

            let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            let _ = LocalFree(HLOCAL(output.pbData as *mut core::ffi::c_void));
            Ok(slice)
        }
    }

    fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
        unsafe {
            let input = CRYPT_INTEGER_BLOB {
                cbData: cipher.len() as u32,
                pbData: cipher.as_ptr() as *mut u8,
            };
            let mut output = CRYPT_INTEGER_BLOB::default();
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                0,
                &mut output,
            )
            .map_err(|e| format!("DPAPI CryptUnprotectData failed: {e}"))?;

            let slice = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            let _ = LocalFree(HLOCAL(output.pbData as *mut core::ffi::c_void));
            Ok(slice)
        }
    }

    pub fn store_api_key(
        _fallback_dir: &std::path::Path,
        provider: &AiProviderKind,
        api_key: &str,
    ) -> Result<&'static str, String> {
        let target = format!("{CREDENTIAL_PREFIX}{}", provider_suffix(provider));
        let mut target_w = to_wide(&target);
        let user_w = to_wide("skydesk_user");
        let protected = dpapi_protect(api_key.trim().as_bytes())?;

        unsafe {
            let cred = CREDENTIALW {
                Flags: 0,
                Type: CRED_TYPE_GENERIC,
                TargetName: PWSTR(target_w.as_mut_ptr()),
                Comment: PWSTR::null(),
                LastWritten: Default::default(),
                CredentialBlobSize: protected.len() as u32,
                CredentialBlob: protected.as_ptr() as *mut u8,
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                AttributeCount: 0,
                Attributes: std::ptr::null_mut(),
                TargetAlias: PWSTR::null(),
                UserName: PWSTR(user_w.as_ptr() as *mut u16),
            };
            CredWriteW(&cred, 0)
                .map_err(|e| format!("Windows CredWriteW failed: {e}"))?;
        }
        Ok("Windows Credential Manager (DPAPI)")
    }

    pub fn load_api_key(
        _fallback_dir: &std::path::Path,
        provider: &AiProviderKind,
    ) -> Result<Option<String>, String> {
        let target = format!("{CREDENTIAL_PREFIX}{}", provider_suffix(provider));
        let target_w = to_wide(&target);
        unsafe {
            let mut cred_ptr: *mut CREDENTIALW = std::ptr::null_mut();
            if CredReadW(PCWSTR(target_w.as_ptr()), CRED_TYPE_GENERIC, 0, &mut cred_ptr).is_err() {
                return Ok(None);
            }
            if cred_ptr.is_null() {
                return Ok(None);
            }
            let cred = &*cred_ptr;
            let blob = if cred.CredentialBlob.is_null() || cred.CredentialBlobSize == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize)
                    .to_vec()
            };
            CredFree(cred_ptr as *const core::ffi::c_void);
            if blob.is_empty() {
                return Ok(None);
            }
            let plain = dpapi_unprotect(&blob)?;
            let key = String::from_utf8(plain)
                .map_err(|e| format!("Decoded credential is not valid UTF-8: {e}"))?;
            Ok(Some(key))
        }
    }

    pub fn delete_api_key(
        _fallback_dir: &std::path::Path,
        provider: &AiProviderKind,
    ) -> Result<(), String> {
        let target = format!("{CREDENTIAL_PREFIX}{}", provider_suffix(provider));
        let target_w = to_wide(&target);
        unsafe {
            let _ = CredDeleteW(PCWSTR(target_w.as_ptr()), CRED_TYPE_GENERIC, 0);
        }
        Ok(())
    }

    pub fn storage_backend_label() -> &'static str {
        "Windows Credential Manager (DPAPI)"
    }
}

#[cfg(not(windows))]
pub mod platform {
    use super::{provider_suffix, CREDENTIAL_PREFIX};
    use crate::models::AiProviderKind;
    use base64::Engine;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    fn secrets_file(dir: &Path) -> PathBuf {
        dir.join("skydesk_secrets.enc")
    }

    fn xor_obfuscate(input: &[u8]) -> Vec<u8> {
        const SALT: &[u8] = b"SKYDESK_LOCAL_KEYSTORE_V1";
        input
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ SALT[i % SALT.len()])
            .collect()
    }

    fn read_map(dir: &Path) -> HashMap<String, String> {
        let path = secrets_file(dir);
        let Ok(raw) = std::fs::read_to_string(path) else {
            return HashMap::new();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    fn write_map(dir: &Path, map: &HashMap<String, String>) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let path = secrets_file(dir);
        let json = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
        std::fs::write(&path, json).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn store_api_key(
        dir: &Path,
        provider: &AiProviderKind,
        api_key: &str,
    ) -> Result<&'static str, String> {
        let k = format!("{CREDENTIAL_PREFIX}{}", provider_suffix(provider));
        if let Ok(mut child) = std::process::Command::new("secret-tool")
            .args(["store", "--label", &format!("SKYDESK {k}"), "service", "skydesk", "account", &k])
            .stdin(std::process::Stdio::piped())
            .spawn()
        {
            use std::io::Write;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(api_key.trim().as_bytes());
            }
            if child.wait().map(|s| s.success()).unwrap_or(false) {
                return Ok("Linux Secret Service (libsecret)");
            }
        }

        let mut map = read_map(dir);
        let encoded =
            base64::engine::general_purpose::STANDARD.encode(xor_obfuscate(api_key.trim().as_bytes()));
        map.insert(k, encoded);
        write_map(dir, &map)?;
        Ok("Local Restricted Keystore (0600)")
    }

    pub fn load_api_key(dir: &Path, provider: &AiProviderKind) -> Result<Option<String>, String> {
        let k = format!("{CREDENTIAL_PREFIX}{}", provider_suffix(provider));
        if let Ok(out) = std::process::Command::new("secret-tool")
            .args(["lookup", "service", "skydesk", "account", &k])
            .output()
        {
            if out.status.success() {
                let val = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !val.is_empty() {
                    return Ok(Some(val));
                }
            }
        }

        let map = read_map(dir);
        let Some(val) = map.get(&k) else {
            return Ok(None);
        };
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(val)
            .map_err(|e| e.to_string())?;
        let plain = xor_obfuscate(&bytes);
        Ok(Some(String::from_utf8(plain).map_err(|e| e.to_string())?))
    }

    pub fn delete_api_key(dir: &Path, provider: &AiProviderKind) -> Result<(), String> {
        let k = format!("{CREDENTIAL_PREFIX}{}", provider_suffix(provider));
        let _ = std::process::Command::new("secret-tool")
            .args(["clear", "service", "skydesk", "account", &k])
            .status();

        let mut map = read_map(dir);
        map.remove(&k);
        write_map(dir, &map)
    }

    pub fn storage_backend_label() -> &'static str {
        "Linux Secret Service / Local Keystore (0600)"
    }
}

pub struct CredentialVault {
    fallback_dir: PathBuf,
}

impl CredentialVault {
    pub fn new(fallback_dir: PathBuf) -> Self {
        Self { fallback_dir }
    }

    pub fn set_key(&self, provider: &AiProviderKind, api_key: &str) -> Result<ApiKeyStatus, String> {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return Err("API key cannot be empty".into());
        }
        let backend = platform::store_api_key(&self.fallback_dir, provider, trimmed)?;
        Ok(ApiKeyStatus {
            provider: provider.clone(),
            configured: true,
            masked_preview: Some(mask_secret(trimmed)),
            storage_backend: backend.to_string(),
        })
    }

    pub fn get_key(&self, provider: &AiProviderKind) -> Result<Option<String>, String> {
        platform::load_api_key(&self.fallback_dir, provider)
    }

    pub fn clear_key(&self, provider: &AiProviderKind) -> Result<ApiKeyStatus, String> {
        platform::delete_api_key(&self.fallback_dir, provider)?;
        Ok(ApiKeyStatus {
            provider: provider.clone(),
            configured: false,
            masked_preview: None,
            storage_backend: platform::storage_backend_label().to_string(),
        })
    }

    pub fn status(&self, provider: &AiProviderKind) -> ApiKeyStatus {
        match self.get_key(provider) {
            Ok(Some(secret)) => ApiKeyStatus {
                provider: provider.clone(),
                configured: true,
                masked_preview: Some(mask_secret(&secret)),
                storage_backend: platform::storage_backend_label().to_string(),
            },
            _ => ApiKeyStatus {
                provider: provider.clone(),
                configured: false,
                masked_preview: None,
                storage_backend: platform::storage_backend_label().to_string(),
            },
        }
    }
}

