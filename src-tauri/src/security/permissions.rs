use crate::models::ControlSettings;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SensitiveCategory {
    None,
    FileDeletion,
    FileModification,
    EmailOrMessaging,
    PaymentOrCheckout,
    SecurityOrSystemConfig,
    ShellExecution,
}

impl SensitiveCategory {
    pub fn reason(&self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::FileDeletion => Some("File deletion or permanent removal detected"),
            Self::FileModification => Some("File or folder modification (rename/create/move) requires confirmation"),
            Self::EmailOrMessaging => Some("Sending an email or external message requires confirmation"),
            Self::PaymentOrCheckout => Some("Financial payment or checkout action requires confirmation"),
            Self::SecurityOrSystemConfig => Some("Changing Windows security, registry, or admin settings requires confirmation"),
            Self::ShellExecution => Some("Executing a terminal or shell command requires explicit validation"),
        }
    }
}

#[derive(Clone)]
pub struct SafetyGuard {
    emergency_stop: Arc<AtomicBool>,
}

impl Default for SafetyGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl SafetyGuard {
    pub fn new() -> Self {
        Self {
            emergency_stop: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn trigger_emergency_stop(&self) {
        self.emergency_stop.store(true, Ordering::SeqCst);
    }

    pub fn reset_emergency_stop(&self) {
        self.emergency_stop.store(false, Ordering::SeqCst);
    }

    pub fn is_emergency_stopped(&self) -> bool {
        self.emergency_stop.load(Ordering::SeqCst)
    }

    pub fn check_not_stopped(&self) -> Result<(), String> {
        if self.is_emergency_stopped() {
            Err("Emergency stop is active. Reset or start a new task to resume automation.".into())
        } else {
            Ok(())
        }
    }

    /// Classifies potentially destructive or sensitive instructions/actions before execution.
    pub fn classify_sensitivity(&self, text: &str) -> SensitiveCategory {
        let lower = text.to_lowercase();
        let has_word = |w: &str| -> bool {
            lower
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
                .any(|tok| tok == w)
        };

        if has_word("rm")
            || has_word("del")
            || has_word("erase")
            || has_word("rmdir")
            || has_word("remove-item")
            || ["delete file", "empty recycle", "format drive", "format c:", "format d:"]
                .iter()
                .any(|kw| lower.contains(kw))
        {
            return SensitiveCategory::FileDeletion;
        }
        if ["rename ", "rename_path", "create folder", "make folder", "create_folder", "move file", "move folder"]
            .iter()
            .any(|kw| lower.contains(kw))
        {
            return SensitiveCategory::FileModification;
        }
        if ["send email", "send mail", "compose mail", "submit message", "send message", "reply all"]
            .iter()
            .any(|kw| lower.contains(kw))
        {
            return SensitiveCategory::EmailOrMessaging;
        }
        if ["pay ", "checkout", "purchase", "buy now", "transfer money", "credit card", "place order"]
            .iter()
            .any(|kw| lower.contains(kw))
        {
            return SensitiveCategory::PaymentOrCheckout;
        }
        if [
            "registry",
            "regedit",
            "firewall",
            "defender",
            "uac",
            "password",
            "admin",
            "security policy",
            "bitlocker",
        ]
        .iter()
        .any(|kw| lower.contains(kw))
        {
            return SensitiveCategory::SecurityOrSystemConfig;
        }
        if ["powershell", "cmd.exe", "bash ", "shell command", "run script", "wmic", "schtasks"]
            .iter()
            .any(|kw| lower.contains(kw))
        {
            return SensitiveCategory::ShellExecution;
        }
        SensitiveCategory::None
    }

    pub fn validate_app_allowed(&self, app_name: &str, control: &ControlSettings) -> Result<(), String> {
        let norm = app_name.trim().to_lowercase();
        if norm.is_empty() {
            return Err("Application name cannot be empty".into());
        }
        if control
            .blocked_apps
            .iter()
            .any(|b| norm == b.to_lowercase() || norm.contains(&b.to_lowercase()))
        {
            return Err(format!(
                "Application '{app_name}' is blocked by Computer Control safety permissions."
            ));
        }
        if !control.allowed_apps.is_empty() {
            let permitted = control
                .allowed_apps
                .iter()
                .any(|a| norm == a.to_lowercase() || norm.contains(&a.to_lowercase()));
            if !permitted {
                return Err(format!(
                    "Application '{app_name}' is not in the Computer Control allowed apps list. Add it in Settings -> Computer Control."
                ));
            }
        }
        Ok(())
    }

    pub fn validate_url(&self, url: &str) -> Result<String, String> {
        let trimmed = url.trim();
        let lower = trimmed.to_lowercase();
        let candidate = if lower.starts_with("https://") || lower.starts_with("http://") {
            trimmed.to_string()
        } else if !trimmed.contains(' ') && trimmed.contains('.') {
            format!("https://{trimmed}")
        } else {
            return Err("Invalid URL format".into());
        };
        if candidate.to_lowercase().starts_with("javascript:")
            || candidate.to_lowercase().starts_with("file:")
        {
            return Err("Blocked unsafe URL scheme".into());
        }
        Ok(candidate)
    }

    /// Blocks operating system directories and protected secret/credential paths on both Windows and Linux.
    pub fn validate_safe_user_path(&self, raw_path: &str) -> Result<(), String> {
        let norm = raw_path.trim().replace('\\', "/").to_lowercase();
        if norm.is_empty() {
            return Err("Path cannot be empty.".into());
        }

        let sys_prefixes = [
            "c:/windows",
            "c:/program files",
            "c:/programdata",
            "/etc",
            "/usr",
            "/bin",
            "/sbin",
            "/lib",
            "/lib64",
            "/boot",
            "/var",
            "/sys",
            "/proc",
            "/dev",
            "/root",
        ];
        if sys_prefixes
            .iter()
            .any(|p| norm == *p || norm.starts_with(&format!("{p}/")))
            || norm.contains("/system32")
        {
            return Err(
                "Blocked system path. Modifying system files or directories is forbidden: \
                 on Windows (C:\\Windows, C:\\Program Files, C:\\ProgramData, Registry) it can break OS components, drivers, or apps; \
                 on Linux (/etc, /usr, /bin, /sbin, /lib, /boot, /var) it can break system services, packages, or boot behavior."
                    .into(),
            );
        }

        let secret_markers = [
            ".env",
            ".ssh",
            "id_rsa",
            "id_ed25519",
            ".aws",
            ".gnupg",
            "credentials",
            "login data",
            "keychain",
        ];
        if secret_markers.iter().any(|m| norm.contains(m)) {
            return Err(
                "Blocked protected path: accessing or modifying credentials, keys, or secret files (.env, .ssh, vaults) is not allowed."
                    .into(),
            );
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_sensitive_categories() {
        let guard = SafetyGuard::new();
        assert_eq!(
            guard.classify_sensitivity("Please delete file report.docx"),
            SensitiveCategory::FileDeletion
        );
        assert_eq!(
            guard.classify_sensitivity("Send email to boss"),
            SensitiveCategory::EmailOrMessaging
        );
        assert_eq!(
            guard.classify_sensitivity("Click checkout and pay now"),
            SensitiveCategory::PaymentOrCheckout
        );
        assert_eq!(
            guard.classify_sensitivity("Open Chrome and search React docs"),
            SensitiveCategory::None
        );
        assert_eq!(
            guard.classify_sensitivity("Perform preflight check on the aircraft model and confirm form"),
            SensitiveCategory::None
        );
    }

    #[test]
    fn validates_allowed_and_blocked_apps() {
        let guard = SafetyGuard::new();
        let settings = ControlSettings::default();
        assert!(guard.validate_app_allowed("chrome", &settings).is_ok());
        assert!(guard.validate_app_allowed("powershell", &settings).is_err());
        assert!(guard.validate_app_allowed("unknown_tool", &settings).is_err());
    }

    #[test]
    fn blocks_system_and_secret_paths() {
        let guard = SafetyGuard::new();
        assert!(guard.validate_safe_user_path("/etc/passwd").is_err());
        assert!(guard.validate_safe_user_path("C:\\Windows\\System32\\cmd.exe").is_err());
        assert!(guard.validate_safe_user_path("~/.ssh/id_rsa").is_err());
        assert!(guard.validate_safe_user_path(".env").is_err());
        assert!(guard.validate_safe_user_path("messi.jpg").is_ok());
    }
}

