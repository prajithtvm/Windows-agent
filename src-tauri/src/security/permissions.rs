use crate::models::ControlSettings;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SensitiveCategory {
    None,
    FileDeletion,
    FileRename,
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
            Self::FileDeletion => Some("File or folder deletion / removal detected — explicit confirmation required"),
            Self::FileRename => Some("File or folder rename detected — explicit confirmation required"),
            Self::FileModification => Some("File or folder modification (create/move) requires confirmation"),
            Self::EmailOrMessaging => Some("Sending an email or external message requires confirmation"),
            Self::PaymentOrCheckout => Some("Financial payment or checkout action requires confirmation"),
            Self::SecurityOrSystemConfig => Some("Changing Windows/Linux security, registry, or admin settings requires confirmation"),
            Self::ShellExecution => Some("Executing a terminal or shell command requires explicit validation"),
        }
    }

    pub fn is_mandatory_confirmation(&self) -> bool {
        matches!(self, Self::FileDeletion | Self::FileRename)
    }
}

/// Parses a user's natural chat or spoken reply to a pending confirmation prompt.
/// Returns `Some(true)` on explicit approval, `Some(false)` on explicit cancellation,
/// and `None` if ambiguous (fail-closed).
pub fn parse_confirmation_reply(raw: &str) -> Option<bool> {
    let cleaned = raw
        .trim()
        .trim_end_matches(|c: char| matches!(c, '.' | '!' | '?' | ',' | ';' | ':'))
        .trim()
        .to_lowercase();
    if cleaned.is_empty() {
        return None;
    }

    let approve = [
        "yes",
        "y",
        "yeah",
        "yep",
        "yup",
        "ok",
        "okay",
        "sure",
        "confirm",
        "confirmed",
        "approve",
        "approved",
        "proceed",
        "go ahead",
        "do it",
        "yes please",
        "yes do it",
        "yes confirm",
        "rename it",
        "delete it",
        "confirm rename",
        "confirm delete",
    ];
    if approve.contains(&cleaned.as_str()) {
        return Some(true);
    }

    let decline = [
        "no",
        "n",
        "nope",
        "nah",
        "cancel",
        "stop",
        "deny",
        "denied",
        "decline",
        "declined",
        "reject",
        "abort",
        "don't",
        "dont",
        "do not",
        "no thanks",
        "no cancel",
        "never mind",
        "nevermind",
    ];
    if decline.contains(&cleaned.as_str()) {
        return Some(false);
    }

    None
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

        if has_word("delete")
            || has_word("remove")
            || has_word("erase")
            || has_word("rm")
            || has_word("del")
            || has_word("rmdir")
            || has_word("unlink")
            || has_word("shred")
            || has_word("trash")
            || has_word("delete_path")
            || has_word("deletepath")
            || has_word("remove-item")
            || has_word("shift+delete")
            || [
                "delete file",
                "delete folder",
                "remove file",
                "remove folder",
                "move to trash",
                "send to trash",
                "move to recycle",
                "empty recycle",
                "format drive",
                "format c:",
                "format d:",
            ]
            .iter()
            .any(|kw| lower.contains(kw))
        {
            return SensitiveCategory::FileDeletion;
        }
        if has_word("rename")
            || has_word("rename_path")
            || has_word("renamepath")
            || ["rename ", "rename_path", "change the name of", "change name of"]
                .iter()
                .any(|kw| lower.contains(kw))
        {
            return SensitiveCategory::FileRename;
        }
        if ["create folder", "make folder", "create_folder", "move file", "move folder"]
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
        let hard_blocked_system_bins = [
            "regedit",
            "regedt32",
            "diskpart",
            "bcdedit",
            "wmic",
            "sudo",
            "pkexec",
            "doas",
            "mkfs",
            "fdisk",
        ];
        if hard_blocked_system_bins.iter().any(|b| norm == *b)
            || control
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
        let norm = raw_path
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .replace('\\', "/")
            .to_lowercase();
        if norm.is_empty() {
            return Err("Path cannot be empty.".into());
        }
        if norm.contains("..") {
            return Err("Parent directory traversal ('..') is blocked by safety rules.".into());
        }

        // Strip UNC/long-path prefix if present (`//?/c:/...`)
        let norm = norm.strip_prefix("//?/").unwrap_or(&norm);

        let sys_prefixes = [
            "/",
            "c:/",
            "c:/windows",
            "c:/program files",
            "c:/program files (x86)",
            "c:/programdata",
            "c:/recovery",
            "c:/$recycle.bin",
            "c:/system volume information",
            "/etc",
            "/usr",
            "/bin",
            "/sbin",
            "/lib",
            "/lib64",
            "/lib32",
            "/libx32",
            "/boot",
            "/var",
            "/sys",
            "/proc",
            "/dev",
            "/root",
            "/run",
            "/snap",
            "/lost+found",
        ];

        let hits_sys_prefix = sys_prefixes.iter().any(|p| {
            if *p == "/" || *p == "c:/" {
                norm == *p || norm == "c:"
            } else {
                norm == *p || norm.starts_with(&format!("{p}/"))
            }
        });

        let hits_win_sys_sub = [
            "/windows/system32",
            "/windows/syswow64",
            "/windows/winsxs",
            "\\windows\\system32",
            "/system32",
            "/syswow64",
            "c:/bootmgr",
            "c:/pagefile.sys",
            "c:/hiberfil.sys",
            "hklm",
            "hkcu",
            "hkcr",
            "hkey_local_machine",
            "hkey_current_user",
            "hkey_classes_root",
        ]
        .iter()
        .any(|m| norm == *m || norm.starts_with(&format!("{m}/")) || norm.contains(m));

        if hits_sys_prefix || hits_win_sys_sub {
            return Err(
                "Blocked system file/directory access. Accessing or modifying operating system files is forbidden: \
                 on Windows (C:\\Windows, C:\\Program Files, C:\\Program Files (x86), C:\\ProgramData, Registry) it can break OS components, drivers, or installed apps; \
                 on Linux (/etc, /usr, /bin, /sbin, /lib, /boot, /var, /sys, /proc, /dev, /root) it can break system services, packages, or boot behavior."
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
            ".kube",
            ".docker",
            ".npmrc",
            ".netrc",
            ".git-credentials",
            "credentials",
            "login data",
            "keychain",
            "cookies",
            "local state",
            "skydesk.db",
            "vault.key",
        ];
        if secret_markers.iter().any(|m| norm.contains(m)) {
            return Err(
                "Blocked protected path: accessing or modifying credentials, keys, browser password/cookie stores, or secret files (.env, .ssh, vaults) is not allowed."
                    .into(),
            );
        }

        Ok(())
    }

    /// Validates an on-disk or target `Path` after resolving symlinks/canonical ancestors
    /// so symlinks or relative tricks cannot escape into system or credential directories.
    pub fn validate_resolved_path(&self, path: &std::path::Path) -> Result<(), String> {
        self.validate_safe_user_path(&path.to_string_lossy())?;

        if path.exists() {
            if let Ok(canon) = std::fs::canonicalize(path) {
                self.validate_safe_user_path(&canon.to_string_lossy())?;
            }
        } else if let Some(parent) = path.parent() {
            if parent.exists() {
                if let Ok(canon_parent) = std::fs::canonicalize(parent) {
                    self.validate_safe_user_path(&canon_parent.to_string_lossy())?;
                }
            }
        }
        Ok(())
    }

    /// Ensures destructive actions (delete/rename) never target system directories, drive roots,
    /// or top-level user directories like Home / Desktop / Documents / Downloads themselves.
    pub fn validate_destructive_target(&self, path: &std::path::Path) -> Result<(), String> {
        self.validate_resolved_path(path)?;

        let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if canon.parent().is_none() {
            return Err("Refusing destructive operation on filesystem root or drive root.".into());
        }

        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            let home_p = std::path::PathBuf::from(home);
            let protected_roots = [
                home_p.clone(),
                home_p.join("Desktop"),
                home_p.join("Documents"),
                home_p.join("Downloads"),
                home_p.join("Pictures"),
                home_p.join("Music"),
                home_p.join("Videos"),
            ];
            for r in &protected_roots {
                let r_canon = std::fs::canonicalize(r).unwrap_or_else(|_| r.clone());
                if canon == r_canon || path == r {
                    return Err(format!(
                        "Refusing delete/rename on protected user base directory '{}'. Target a specific file or subfolder inside it instead.",
                        path.display()
                    ));
                }
            }
        }
        Ok(())
    }

    /// Pre-flight check on free-form user prompts so explicit requests to access, open, edit,
    /// delete, or read OS system files or secret credential stores fail closed immediately.
    pub fn validate_prompt_paths(&self, prompt: &str) -> Result<(), String> {
        let lower = prompt.to_lowercase().replace('\\', "/");
        let explicit_sys_markers = [
            "c:/windows",
            "c:/program files",
            "c:/programdata",
            "c:/$recycle.bin",
            "system32",
            "syswow64",
            "/etc/",
            "/usr/",
            "/bin/",
            "/sbin/",
            "/lib/",
            "/lib64/",
            "/boot/",
            "/var/",
            "/sys/",
            "/proc/",
            "/dev/",
            "/root/",
            "hkey_local_machine",
            "hkey_current_user",
            "hklm/",
            "hkcu/",
            "regedit",
            "~/.ssh",
            "/.ssh/",
            "id_rsa",
            "id_ed25519",
            "/.env",
            "/.aws/",
            "/.gnupg/",
            "skydesk.db",
        ];
        if explicit_sys_markers.iter().any(|m| lower.contains(m))
            || lower
                .split_whitespace()
                .any(|tok| {
                    let t = tok.trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | '.' | ';'));
                    matches!(
                        t,
                        "/etc" | "/usr" | "/bin" | "/sbin" | "/lib" | "/lib64" | "/boot" | "/var" | "/sys" | "/proc" | "/dev" | "/root" | ".env" | ".ssh"
                    )
                })
        {
            return Err(
                "Blocked system or protected path access. On Windows (C:\\Windows, C:\\Program Files, C:\\ProgramData, Registry) and Linux (/etc, /usr, /bin, /sbin, /lib, /boot, /var, /root), accessing/modifying OS files can break system stability; accessing .env/.ssh/credential vaults is also prohibited."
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
            guard.classify_sensitivity("Delete old_notes.txt from desktop"),
            SensitiveCategory::FileDeletion
        );
        assert_eq!(
            guard.classify_sensitivity("Rename messi.jpg to goat.jpg"),
            SensitiveCategory::FileRename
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
        assert!(guard.validate_app_allowed("sudo", &settings).is_err());
        assert!(guard.validate_app_allowed("unknown_tool", &settings).is_err());
    }

    #[test]
    fn blocks_system_and_secret_paths() {
        let guard = SafetyGuard::new();
        assert!(guard.validate_safe_user_path("/etc/passwd").is_err());
        assert!(guard.validate_safe_user_path("/usr/bin/python3").is_err());
        assert!(guard.validate_safe_user_path("C:\\Windows\\System32\\cmd.exe").is_err());
        assert!(guard.validate_safe_user_path("C:\\Program Files (x86)\\App\\app.exe").is_err());
        assert!(guard.validate_safe_user_path("~/.ssh/id_rsa").is_err());
        assert!(guard.validate_safe_user_path(".env").is_err());
        assert!(guard.validate_prompt_paths("open /etc/hosts in editor").is_err());
        assert!(guard.validate_prompt_paths("open C:\\Windows\\win.ini").is_err());
        assert!(guard.validate_prompt_paths("open messi.jpg from desktop").is_ok());
        assert!(guard.validate_safe_user_path("messi.jpg").is_ok());
    }

    #[test]
    fn parses_confirmation_replies_fail_closed() {
        assert_eq!(parse_confirmation_reply("Yes"), Some(true));
        assert_eq!(parse_confirmation_reply("confirm."), Some(true));
        assert_eq!(parse_confirmation_reply("go ahead!"), Some(true));
        assert_eq!(parse_confirmation_reply("No"), Some(false));
        assert_eq!(parse_confirmation_reply("cancel please"), None);
        assert_eq!(parse_confirmation_reply("cancel"), Some(false));
        assert_eq!(parse_confirmation_reply("maybe later"), None);
    }
}

