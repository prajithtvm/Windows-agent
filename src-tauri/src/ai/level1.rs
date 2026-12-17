use crate::models::AppSettings;
use crate::security::permissions::SafetyGuard;
use crate::windows_native::{input, system};
use regex::Regex;

#[derive(Debug, Clone)]
pub enum LocalUiSignal {
    OpenSettings(String),
    OpenHistory,
    NewChat,
    TakeScreenshot,
    PauseAssistant,
    HideAvatar,
}

#[derive(Debug, Clone)]
pub struct Level1Result {
    pub reply: String,
    pub ui_signal: Option<LocalUiSignal>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalCommand {
    DictateInEditor {
        app: String,
        text: String,
        new_tab: bool,
    },
    TypeText { text: String },
    OpenPath {
        target: String,
        location: Option<String>,
    },
    RenamePath {
        target: String,
        location: Option<String>,
        new_name: String,
    },
    DeletePath {
        target: String,
        location: Option<String>,
    },
    CreateFolder {
        name: String,
        location: Option<String>,
    },
    FindPath {
        query: String,
        location: Option<String>,
    },
    FindLatestDownload {
        ext: Option<String>,
        open: bool,
    },
    CloseWindow { target: String },
    OpenBrowser,
    SearchWeb {
        query: String,
        browser: Option<String>,
    },
    PrevBrowserTab,
    CloseCurrentTab,
    MinimizeWindow,
    MaximizeWindow,
    CloseActiveApp,
    SwitchPreviousApp,
    ShowDesktop,
    ExternalShortcut {
        combo: String,
        label: &'static str,
    },
    ScrollDir { delta_y: i32 },
    OpenNewTab {
        app: Option<String>,
        url: Option<String>,
    },
    OpenUrlInBrowser { url: String, browser: Option<String> },
    NewChat,
    OpenSettings,
    OpenHistory,
    PauseAssistant,
    HideAvatar,
    TakeScreenshot,
    LockWorkstation,
    AdjustVolume(&'static str),
    OpenApp { app: String },
    CloseApp { app: String },
    SwitchWindow { title: String },
    SendShortcut { combo: String },
    SearchFiles { query: String },
}

pub fn encode_google_search_url(query: &str) -> String {
    let mut encoded = String::new();
    for b in query.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(b as char);
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{b:02X}")),
        }
    }
    format!("https://www.google.com/search?q={encoded}")
}

fn is_known_site_keyword(s: &str) -> bool {
    matches!(
        s.trim().to_lowercase().as_str(),
        "youtube" | "google" | "github" | "gmail" | "chatgpt" | "react" | "react docs"
    )
}

fn is_standard_location_name(s: &str) -> bool {
    let lower = s
        .trim()
        .to_lowercase()
        .trim_end_matches(" directory")
        .trim_end_matches(" folder")
        .to_string();
    if matches!(
        lower.as_str(),
        "home"
            | "my home"
            | "user home"
            | "desktop"
            | "my desktop"
            | "documents"
            | "my documents"
            | "docs"
            | "downloads"
            | "download"
            | "my downloads"
            | "pictures"
            | "my pictures"
            | "photos"
            | "images"
            | "music"
            | "my music"
            | "videos"
            | "my videos"
            | "movies"
    ) {
        return true;
    }
    lower.ends_with(" drive")
        || (lower.len() == 2 && lower.ends_with(':') && lower.chars().next().is_some_and(|c| c.is_ascii_alphabetic()))
}

pub fn normalize_website_target(raw: &str) -> String {
    let cleaned = raw
        .trim()
        .trim_end_matches(|c: char| matches!(c, '.' | ',' | '!' | '?' | '"' | '\''))
        .trim();
    let lower = cleaned.to_lowercase();
    match lower.as_str() {
        "youtube" => "https://www.youtube.com".into(),
        "google" => "https://www.google.com".into(),
        "github" => "https://github.com".into(),
        "gmail" => "https://mail.google.com".into(),
        "chatgpt" => "https://chatgpt.com".into(),
        "react" | "react docs" => "https://react.dev".into(),
        _ if lower.starts_with("http://") || lower.starts_with("https://") => cleaned.to_string(),
        _ if cleaned.contains('.') && !cleaned.contains(' ') => format!("https://{cleaned}"),
        _ if !cleaned.contains(' ') && !cleaned.is_empty() => format!("https://www.{cleaned}.com"),
        _ => cleaned.to_string(),
    }
}

fn unquote_text(raw: &str) -> String {
    let t = raw.trim();
    if t.len() >= 2 {
        if (t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\''))
        {
            return t[1..t.len() - 1].to_string();
        }
    }
    t.to_string()
}

fn strip_polite_prefix(prompt: &str) -> String {
    let mut current = prompt.trim().to_string();
    loop {
        let lower = current.to_lowercase();
        let prefix_len = [
            "please ",
            "can you please ",
            "could you please ",
            "would you please ",
            "can you ",
            "could you ",
            "would you ",
            "hey skydesk ",
            "skydesk ",
        ]
        .iter()
        .find_map(|p| if lower.starts_with(p) { Some(p.len()) } else { None });
        if let Some(len) = prefix_len {
            current = current[len..].trim_start().to_string();
        } else {
            break;
        }
    }
    current
}

fn looks_like_local_file_or_folder(target: &str) -> bool {
    let t = target.trim().trim_matches('"').trim_matches('\'');
    let lower = t.to_lowercase();
    if t.starts_with("~/")
        || t.starts_with("~\\")
        || t.starts_with('/')
        || t.contains('\\')
        || (t.len() >= 3 && t.as_bytes()[1] == b':')
    {
        return true;
    }
    let known_file_exts = [
        ".jpg", ".jpeg", ".png", ".gif", ".webp", ".bmp", ".svg", ".ico", ".pdf", ".txt", ".md",
        ".doc", ".docx", ".xls", ".xlsx", ".ppt", ".pptx", ".csv", ".json", ".xml", ".yaml",
        ".yml", ".log", ".mp3", ".wav", ".flac", ".mp4", ".mkv", ".avi", ".mov", ".webm", ".zip",
        ".tar", ".gz", ".rar", ".7z", ".py", ".rs", ".js", ".ts", ".html", ".css", ".sh",
        ".exe", ".msi", ".deb", ".appimage",
    ];
    known_file_exts.iter().any(|ext| lower.ends_with(ext))
}

/// Normalizes common keyboard typos and casual chat shorthand for reliable intent detection
/// without modifying the user's original message text shown in history.
pub fn normalize_for_intent(raw: &str) -> String {
    raw.split_whitespace()
        .map(|tok| {
            let prefix_len = tok
                .bytes()
                .take_while(|b| !b.is_ascii_alphanumeric())
                .count();
            let suffix_start = tok
                .char_indices()
                .rev()
                .take_while(|(_, c)| !c.is_ascii_alphanumeric())
                .last()
                .map(|(i, _)| i)
                .unwrap_or(tok.len());
            if prefix_len >= suffix_start {
                return tok.to_string();
            }
            let prefix = &tok[..prefix_len];
            let core = &tok[prefix_len..suffix_start];
            let suffix = &tok[suffix_start..];
            let repl = match core.to_lowercase().as_str() {
                "wat" | "wht" | "waht" => "what",
                "hw" => "how",
                "opne" | "opene" | "opn" | "oepn" => "open",
                "slct" | "selet" | "slect" | "selct" => "select",
                "fldr" | "floder" | "foldr" => "folder",
                "dsktp" | "desktp" | "dekstop" | "deskotp" => "desktop",
                "notpad" | "notepd" | "notepadd" => "notepad",
                "chrom" | "chorme" | "crome" => "chrome",
                "firfox" | "firefx" => "firefox",
                "srch" | "serch" | "seach" => "search",
                "dlt" | "delte" | "delet" => "delete",
                "rnm" | "renme" | "remane" => "rename",
                "pls" | "plz" => "please",
                "typ" | "tpe" => "type",
                "typd" | "typeed" => "typed",
                "scren" | "scrn" | "screnn" => "screen",
                "windw" | "wndw" | "widnow" => "window",
                "expln" | "explan" => "explain",
                "sumarize" | "summrize" => "summarize",
                _ => return tok.to_string(),
            };
            format!("{prefix}{repl}{suffix}")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Pure, side-effect-free parser for Level-1 deterministic local commands.
pub fn parse_local_command(prompt: &str) -> Option<LocalCommand> {
    if let Some(cmd) = parse_local_command_raw(prompt) {
        return Some(cmd);
    }
    let normalized = normalize_for_intent(prompt);
    if normalized != prompt.trim() {
        // Never rewrite literal typed dictation payloads with typo correction
        let low = normalized.to_lowercase();
        if !low.starts_with("type ")
            && !low.starts_with("write ")
            && !low.starts_with("enter text ")
            && !low.starts_with("dictate ")
            && !low.contains(" and type ")
            && !low.contains(" and enter ")
        {
            return parse_local_command_raw(&normalized);
        }
    }
    None
}

fn parse_local_command_raw(prompt: &str) -> Option<LocalCommand> {
    let stripped = strip_polite_prefix(prompt);
    let trimmed_raw = stripped.trim();
    if trimmed_raw.is_empty() {
        return None;
    }
    // Strip trailing sentence period so voice-transcribed "Open Desktop." matches cleanly
    let trimmed = trimmed_raw.trim_end_matches('.').trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();

    // Never hijack visual selection, cursor hover, or contextual pronoun follow-ups ("select it", "second folder", "first result")
    if lower != "select all"
        && (lower.starts_with("select ")
            || lower.contains(" select ")
            || lower.contains(" and select")
            || lower.starts_with("click ")
            || lower.starts_with("double click")
            || lower.starts_with("right click")
            || lower.starts_with("move cursor")
            || lower.starts_with("hover ")
            || lower.starts_with("point to ")
            || lower.contains("first result")
            || lower.contains("second result")
            || lower.contains("second folder")
            || lower.contains("selected folder"))
    {
        return None;
    }

    // Delegate generative writing/drafting tasks ("draft a leave application", "write a sample email") to AI reasoning
    if [
        "draft ",
        "draft/",
        "compose ",
        "generate ",
        "a sample ",
        "leave application",
        "an email",
        "a letter",
        "an essay",
        "a poem",
        "a summary",
        "a script",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return None;
    }

    // Rename/delete/open commands containing contextual pronouns ("this folder", "it", "that") -> delegate to context-aware Operator
    if lower.starts_with("rename this ")
        || lower.starts_with("rename it ")
        || lower.starts_with("rename that ")
        || lower.starts_with("delete this ")
        || lower.starts_with("delete it")
        || lower.starts_with("delete that")
        || lower.starts_with("remove this ")
        || lower.starts_with("remove it")
        || lower.starts_with("remove that")
        || lower == "open it"
        || lower == "open that"
    {
        return None;
    }

    // 1a. Compound tab + dictation: "open new tab in notepad and enter text \"Hello\""
    if let Ok(tab_dict_re) = Regex::new(
        r"(?i)^(?:opene?|launch|start)\s+(?:a\s+)?(?:new\s+)?(?:tab|window)\s+(?:in|on|for)\s+(?:the\s+)?(google\s+chrome|chrome|firefox|microsoft\s+edge|edge|msedge|notepad|text\s+editor|editor|gnome-text-editor|gedit|vs\s*code|vscode|code)\s+(?:and\s+)?(?:type|write|enter(?:\s+text)?|dictate)(?:\s+for\s+me)?[:\s]+(.+)$",
    ) {
        if let Some(caps) = tab_dict_re.captures(trimmed) {
            let app = caps.get(1).map(|m| m.as_str()).unwrap_or("notepad").trim().to_string();
            let raw_text = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let text = unquote_text(raw_text);
            if !text.is_empty() {
                return Some(LocalCommand::DictateInEditor {
                    app,
                    text,
                    new_tab: true,
                });
            }
        }
    }

    // 1b. Compound local dictation: "open [a new] text editor [window] and enter text <text>"
    if let Ok(dict_app_re) = Regex::new(
        r"(?i)^(?:opene?|launch|start)\s+(?:(?:a|an)\s+)?(?:new\s+)?(notepad|text editor|editor|gnome-text-editor|gedit)(?:\s+window)?\s+(?:and\s+)?(?:type|write|enter(?:\s+text)?|dictate)(?:\s+for\s+me)?[:\s]+(.+)$",
    ) {
        if let Some(caps) = dict_app_re.captures(trimmed) {
            let app = caps.get(1).map(|m| m.as_str()).unwrap_or("notepad").to_string();
            let text = unquote_text(caps.get(2).map(|m| m.as_str()).unwrap_or(""));
            return Some(LocalCommand::DictateInEditor {
                app,
                text,
                new_tab: false,
            });
        }
    }

    // 1c. Targeted dictation: "enter text \"hello\" in notepad" / "type hello into text editor"
    if let Ok(in_app_type_re) = Regex::new(
        r"(?i)^(?:type(?:\s+for\s+me)?|write(?:\s+for\s+me)?|enter(?:\s+text)?|dictate)[:\s]+(.+?)\s+(?:in|into|on)\s+(?:the\s+)?(google\s+chrome|chrome|firefox|microsoft\s+edge|edge|msedge|notepad|text\s+editor|editor|gnome-text-editor|gedit|vs\s*code|vscode|code)$",
    ) {
        if let Some(caps) = in_app_type_re.captures(trimmed) {
            let text = unquote_text(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
            let app = caps.get(2).map(|m| m.as_str()).unwrap_or("notepad").trim().to_string();
            if !text.is_empty() {
                return Some(LocalCommand::DictateInEditor {
                    app,
                    text,
                    new_tab: false,
                });
            }
        }
    }

    // 2. Direct dictation into currently focused window: "type <text>" / "enter text <text>"
    if let Ok(type_re) = Regex::new(
        r"(?i)^(?:type(?:\s+for\s+me)?|write(?:\s+for\s+me)?|enter\s+text|dictate)[:\s]+(.+)$",
    ) {
        if let Some(caps) = type_re.captures(trimmed) {
            let text = unquote_text(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
            return Some(LocalCommand::TypeText { text });
        }
    }

    // 2b. Rename file or folder: "rename messi.jpg [in desktop] to ronaldo.jpg"
    if let Ok(rename_re) = Regex::new(
        r"(?i)^rename\s+(?:the\s+)?(?:(?:file|folder|directory)\s+)?(.+?)(?:\s+(?:file|folder|directory))?(?:\s+(?:from|in|on|inside)\s+(?:the\s+)?(home(?:\s+folder|\s+directory)?|desktop|documents|my\s+documents|downloads|pictures|photos|music|videos))?\s+to\s+(.+)$",
    ) {
        if let Some(caps) = rename_re.captures(trimmed) {
            let target = unquote_text(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
            let location = caps.get(2).map(|m| m.as_str().trim().to_string());
            let new_name = unquote_text(caps.get(3).map(|m| m.as_str()).unwrap_or(""));
            if !target.is_empty() && !new_name.is_empty() {
                return Some(LocalCommand::RenamePath {
                    target,
                    location,
                    new_name,
                });
            }
        }
    }

    // 2b-del. Delete / trash file or folder: "delete messi.jpg [in desktop]", "remove folder Test from desktop", "move foo to trash"
    if !lower.contains("conversation") && !lower.contains("history") && !lower.contains("message") {
        if let Ok(trash_re) = Regex::new(
            r"(?i)^(?:move|send)\s+(?:the\s+)?(?:(?:file|folder|directory)\s+)?(.+?)(?:\s+(?:file|folder|directory))?(?:\s+(?:from|in|on|inside)\s+(?:the\s+)?(home(?:\s+folder|\s+directory)?|desktop|documents|my\s+documents|downloads|pictures|photos|music|videos|[a-z]:?\\?|[a-z]\s+drive))?\s+to\s+(?:the\s+)?(?:trash|recycle\s+bin)$",
        ) {
            if let Some(caps) = trash_re.captures(trimmed) {
                let target = unquote_text(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
                let location = caps.get(2).map(|m| m.as_str().trim().to_string());
                if !target.is_empty() {
                    return Some(LocalCommand::DeletePath { target, location });
                }
            }
        }
        if let Ok(del_re) = Regex::new(
            r"(?i)^(?:delete|remove|erase|trash)\s+(?:the\s+)?(?:(?:file|folder|directory)\s+)?(.+?)(?:\s+(?:file|folder|directory))?(?:\s+(?:from|in|on|inside)\s+(?:the\s+)?(home(?:\s+folder|\s+directory)?|desktop|documents|my\s+documents|downloads|pictures|photos|music|videos|[a-z]:?\\?|[a-z]\s+drive))?$",
        ) {
            if let Some(caps) = del_re.captures(trimmed) {
                let target = unquote_text(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
                let location = caps.get(2).map(|m| m.as_str().trim().to_string());
                if !target.is_empty()
                    && !target.to_lowercase().contains(" and ")
                    && !matches!(target.to_lowercase().as_str(), "this" | "that" | "it")
                {
                    return Some(LocalCommand::DeletePath { target, location });
                }
            }
        }
    }

    // 2c. Create folder: "create folder Test in desktop", "create new folder \"Test\" in desktop"
    if let Ok(mkdir_re) = Regex::new(
        r"(?i)^(?:create|make|new)\s+(?:a\s+)?(?:new\s+)?(?:folder|directory)\s+(?:named\s+|called\s+)?(.+?)(?:\s+(?:in|on|inside|at)\s+(?:the\s+)?(home(?:\s+folder|\s+directory)?|desktop|documents|my\s+documents|downloads|pictures|photos|images|music|videos|[a-z]:?\\?|[a-z]\s+drive))?$",
    ) {
        if let Some(caps) = mkdir_re.captures(trimmed) {
            let name = unquote_text(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
            let location = caps.get(2).map(|m| m.as_str().trim().to_string());
            if !name.is_empty() {
                return Some(LocalCommand::CreateFolder { name, location });
            }
        }
    }

    // 3. "open <url> in new tab [in <app>]"
    if let Ok(url_tab_re) = Regex::new(
        r"(?i)^(?:open|go\s+to|visit)\s+(.+?)\s+in\s+(?:a\s+)?new\s+tab(?:\s+(?:in|on)\s+(google\s+chrome|chrome|firefox|microsoft\s+edge|edge|msedge|browser))?$",
    ) {
        if let Some(caps) = url_tab_re.captures(trimmed) {
            let raw = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let app = caps.get(2).map(|m| m.as_str().to_string());
            return Some(LocalCommand::OpenNewTab {
                app,
                url: Some(normalize_website_target(raw)),
            });
        }
    }

    // 4. "open tab" / "open new tab" / "new tab" / "open tab in <app>" / "open new tab in <app>"
    if let Ok(tab_re) = Regex::new(
        r"(?i)^(?:open\s+(?:a\s+)?)?(?:new\s+)?tab(?:\s+(?:in|on|for)\s+(?:the\s+)?(google\s+chrome|chrome|firefox|microsoft\s+edge|edge|msedge|browser|notepad|text\s+editor|editor|gnome-text-editor|gedit|vs\s*code|vscode|code))?(?:\s+(?:and\s+)?(?:go\s+to|open|visit|to)\s+(\S+))?$",
    ) {
        if let Some(caps) = tab_re.captures(trimmed) {
            let app = caps.get(1).map(|m| m.as_str().to_string());
            let url = caps.get(2).map(|m| normalize_website_target(m.as_str()));
            return Some(LocalCommand::OpenNewTab { app, url });
        }
    }

    // 4b. "open new window in notepad" / "open new window in firefox" / "open new window in chrome" -> open new tab in that app
    if let Ok(win_tab_re) = Regex::new(
        r"(?i)^(?:open|launch|start)\s+(?:a\s+)?(?:new\s+)?window\s+(?:in|on|for)\s+(?:the\s+)?(google\s+chrome|chrome|firefox|microsoft\s+edge|edge|msedge|browser|notepad|text\s+editor|editor|gnome-text-editor|gedit|vs\s*code|vscode|code)(?:\s+(?:and\s+)?(?:go\s+to|open|visit|to)\s+(\S+))?$",
    ) {
        if let Some(caps) = win_tab_re.captures(trimmed) {
            let app = caps.get(1).map(|m| m.as_str().to_string());
            let url = caps.get(2).map(|m| normalize_website_target(m.as_str()));
            return Some(LocalCommand::OpenNewTab { app, url });
        }
    }

    // 5. "open <url/site> in <browser>" or "go to <url/site> in <browser>"
    if let Ok(in_browser_re) = Regex::new(
        r"(?i)^(?:open|go\s+to|visit|navigate\s+to)\s+(?:the\s+)?(?:website|site|url|page)?\s*(\S+)\s+(?:in|on|with|using)\s+(google\s+chrome|chrome|firefox|microsoft\s+edge|edge|msedge|browser)$",
    ) {
        if let Some(caps) = in_browser_re.captures(trimmed) {
            let site = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let br = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            let browser = if br.eq_ignore_ascii_case("browser") {
                None
            } else {
                Some(br.to_string())
            };
            return Some(LocalCommand::OpenUrlInBrowser {
                url: normalize_website_target(site),
                browser,
            });
        }
    }

    // 6. "open <browser> and go to <url/site>"
    if let Ok(br_then_url_re) = Regex::new(
        r"(?i)^(?:open|launch|start)\s+(google\s+chrome|chrome|firefox|microsoft\s+edge|edge|msedge)\s+(?:and\s+)?(?:go\s+to|open|visit|navigate\s+to)\s+(\S+)$",
    ) {
        if let Some(caps) = br_then_url_re.captures(trimmed) {
            let br = caps.get(1).map(|m| m.as_str()).unwrap_or("");
            let site = caps.get(2).map(|m| m.as_str()).unwrap_or("");
            return Some(LocalCommand::OpenUrlInBrowser {
                url: normalize_website_target(site),
                browser: Some(br.to_string()),
            });
        }
    }

    // 6b. "Open Google(.com) and search [for] <query> [in it]" / "Search [for] <query>" / "Open Chrome and search for <query>"
    if let Ok(search_re) = Regex::new(
        r"(?i)^(?:(?:open|launch|use|go\s+to|visit)\s+(?:the\s+)?(?:(google\s+chrome|chrome|firefox|microsoft\s+edge|edge|msedge)|google(?:\.com)?|browser)\s+(?:and\s+)?)?(?:search(?:\s+(?:google(?:\.com)?|in\s+it|it))?\s+(?:for\s+)?|google\s+search\s+(?:for\s+)?|look\s+up\s+)(.+?)(?:\s+in\s+it)?$",
    ) {
        if let Some(caps) = search_re.captures(trimmed) {
            let browser = caps.get(1).map(|m| m.as_str().trim().to_string());
            let raw_query = caps.get(2).map(|m| m.as_str()).unwrap_or("").trim();
            let stripped_it = raw_query
                .strip_suffix(" in it")
                .or_else(|| raw_query.strip_suffix(" in IT"))
                .unwrap_or(raw_query);
            let query = unquote_text(stripped_it);
            if !query.is_empty()
                && !query.to_lowercase().contains(" and open ")
                && !query.to_lowercase().contains(" and click ")
            {
                return Some(LocalCommand::SearchWeb { query, browser });
            }
        }
    }

    // 6c. Find latest downloaded PDF / file: "find my latest downloaded pdf", "open latest downloaded file"
    if let Ok(dl_re) = Regex::new(
        r"(?i)^(?:(open|show)\s+|find\s+)(?:my\s+)?(?:latest|newest|last|most\s+recent)\s+(?:downloaded\s+)?(?:(pdf|image|zip|doc|docx|txt|csv)\s+)?(?:file|document|download|pdf)?$",
    ) {
        if let Some(caps) = dl_re.captures(trimmed) {
            let open = caps.get(1).is_some();
            let ext = caps.get(2).map(|m| m.as_str().to_lowercase()).or_else(|| {
                if lower.ends_with("pdf") {
                    Some("pdf".into())
                } else {
                    None
                }
            });
            return Some(LocalCommand::FindLatestDownload { ext, open });
        }
    }

    // 6d. Find file/folder in drive or standard folder: "Find the Test folder in D drive", or follow-up "Find Test"
    if let Ok(find_loc_re) = Regex::new(
        r"(?i)^find\s+(?:the\s+)?(?:(?:file|folder|directory)\s+)?(.+?)(?:\s+(?:file|folder|directory))?\s+(?:from|in|on|inside)\s+(?:the\s+)?(home(?:\s+folder|\s+directory)?|desktop|documents|my\s+documents|downloads|pictures|photos|images|music|videos|[a-z]:?\\?|[a-z]\s+drive)$",
    ) {
        if let Some(caps) = find_loc_re.captures(trimmed) {
            let query = unquote_text(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
            let location = caps.get(2).map(|m| m.as_str().trim().to_string());
            if !query.is_empty() && !query.to_lowercase().contains(" and ") {
                return Some(LocalCommand::FindPath { query, location });
            }
        }
    }
    if let Ok(find_bare_re) = Regex::new(
        r"(?i)^find\s+(?:the\s+)?(?:(?:file|folder|directory)\s+)?([a-z0-9._\- ]+?)(?:\s+(?:file|folder|directory))?$",
    ) {
        if let Some(caps) = find_bare_re.captures(trimmed) {
            let query = unquote_text(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
            if !query.is_empty()
                && !query.to_lowercase().contains(" and ")
                && !matches!(query.to_lowercase().as_str(), "it" | "that" | "this")
            {
                return Some(LocalCommand::FindPath {
                    query,
                    location: None,
                });
            }
        }
    }

    // 6e. Browser tab & active window management & standard edit/key shortcuts
    if matches!(
        lower.as_str(),
        "open browser" | "open the browser" | "open default browser" | "launch browser"
    ) {
        return Some(LocalCommand::OpenBrowser);
    }
    if matches!(
        lower.as_str(),
        "switch to my previous browser tab"
            | "switch to previous browser tab"
            | "previous browser tab"
            | "previous tab"
            | "switch to previous tab"
            | "go back a tab"
    ) {
        return Some(LocalCommand::PrevBrowserTab);
    }
    if matches!(
        lower.as_str(),
        "close this tab" | "close current tab" | "close active tab" | "close tab"
    ) {
        return Some(LocalCommand::CloseCurrentTab);
    }
    if matches!(
        lower.as_str(),
        "minimize the current window"
            | "minimize current window"
            | "minimize this window"
            | "minimize window"
            | "minimize active window"
    ) {
        return Some(LocalCommand::MinimizeWindow);
    }
    if matches!(
        lower.as_str(),
        "maximize this window"
            | "maximize the current window"
            | "maximize current window"
            | "maximize window"
            | "maximize active window"
    ) {
        return Some(LocalCommand::MaximizeWindow);
    }
    if matches!(
        lower.as_str(),
        "close the active application"
            | "close active application"
            | "close current application"
            | "close active window"
            | "close this window"
            | "close current window"
    ) {
        return Some(LocalCommand::CloseActiveApp);
    }
    if matches!(
        lower.as_str(),
        "switch to my previous application"
            | "switch to previous application"
            | "switch to previous app"
            | "previous application"
            | "previous app"
            | "last application"
    ) {
        return Some(LocalCommand::SwitchPreviousApp);
    }
    if matches!(
        lower.as_str(),
        "show desktop" | "minimize everything" | "minimize all" | "minimize all windows"
    ) {
        return Some(LocalCommand::ShowDesktop);
    }
    if matches!(lower.as_str(), "copy" | "copy this" | "copy text" | "copy selected text") {
        return Some(LocalCommand::ExternalShortcut {
            combo: "Ctrl+C".into(),
            label: "Copied selection.",
        });
    }
    if matches!(lower.as_str(), "paste" | "paste here" | "paste text") {
        return Some(LocalCommand::ExternalShortcut {
            combo: "Ctrl+V".into(),
            label: "Pasted from clipboard.",
        });
    }
    if lower == "select all" {
        return Some(LocalCommand::ExternalShortcut {
            combo: "Ctrl+A".into(),
            label: "Selected all content.",
        });
    }
    if lower == "undo" {
        return Some(LocalCommand::ExternalShortcut {
            combo: "Ctrl+Z".into(),
            label: "Undid last action.",
        });
    }
    if lower == "press enter" || lower == "hit enter" {
        return Some(LocalCommand::ExternalShortcut {
            combo: "Return".into(),
            label: "Pressed Enter.",
        });
    }
    if lower == "press escape" || lower == "press esc" {
        return Some(LocalCommand::ExternalShortcut {
            combo: "Escape".into(),
            label: "Pressed Escape.",
        });
    }
    if lower == "press tab" {
        return Some(LocalCommand::ExternalShortcut {
            combo: "Tab".into(),
            label: "Pressed Tab.",
        });
    }
    if lower == "scroll down" {
        return Some(LocalCommand::ScrollDir { delta_y: -5 });
    }
    if lower == "scroll up" {
        return Some(LocalCommand::ScrollDir { delta_y: 5 });
    }

    // 6f. Natural app activation variations: "Bring Chrome here", "Show me Chrome", "Open my Chrome window", "Activate VS Code"
    if let Ok(nat_app_re) = Regex::new(
        r"(?i)^(?:bring|show(?:\s+me)?|activate|focus|switch\s+to|open\s+(?:my|the))\s+(.+?)(?:\s+(?:here|window|app))?$",
    ) {
        if let Some(caps) = nat_app_re.captures(trimmed) {
            let cand = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
            if system::resolve_known_app(cand).is_some() {
                return Some(LocalCommand::OpenApp {
                    app: cand.to_string(),
                });
            }
        }
    }

    // Delegate multi-step reasoning/summarization/form-filling tasks to Computer Control / Level 3
    if lower.contains(" and ")
        || lower.contains(" then ")
        || lower.contains("summarize")
        || lower.contains("explain")
        || lower.contains("what is")
        || lower.contains("where can")
        || lower.contains("find the ")
        || lower.contains("fill ")
    {
        if !lower.starts_with("open settings") {
            return None;
        }
    }

    if lower == "start new chat" || lower == "new chat" || lower == "new conversation" {
        return Some(LocalCommand::NewChat);
    }
    if lower == "open settings" || lower == "show settings" || lower == "settings" {
        return Some(LocalCommand::OpenSettings);
    }
    if lower == "open chat history" || lower == "show chat history" || lower == "conversation history" {
        return Some(LocalCommand::OpenHistory);
    }
    if lower == "pause assistant" || lower == "pause skydesk" {
        return Some(LocalCommand::PauseAssistant);
    }
    if lower == "hide avatar" {
        return Some(LocalCommand::HideAvatar);
    }
    if lower == "take screenshot" || lower == "take a screenshot" || lower == "capture screen" {
        return Some(LocalCommand::TakeScreenshot);
    }
    if lower == "lock windows" || lower == "lock screen" || lower == "lock my computer" {
        return Some(LocalCommand::LockWorkstation);
    }
    if lower == "mute volume" || lower == "mute" || lower == "unmute" || lower == "toggle mute" {
        return Some(LocalCommand::AdjustVolume("mute"));
    }
    if lower == "volume up" || lower == "increase volume" || lower == "turn up volume" {
        return Some(LocalCommand::AdjustVolume("up"));
    }
    if lower == "volume down" || lower == "decrease volume" || lower == "turn down volume" {
        return Some(LocalCommand::AdjustVolume("down"));
    }

    // 7a. Open file or folder from/in a specific location: "open messi.jpg file from desktop", "open Software folder from home folder", "open Test folder in D drive"
    if let Ok(open_loc_re) = Regex::new(
        r"(?i)^(?:open|show|view|launch)\s+(?:the\s+)?(?:(file|folder|directory)\s+)?(.+?)(?:\s+(file|folder|directory))?\s+(?:from|in|on|inside)\s+(?:the\s+)?(home(?:\s+folder|\s+directory)?|desktop|documents|my\s+documents|downloads|pictures|photos|images|music|videos|[a-z]:?\\?|[a-z]\s+drive)$",
    ) {
        if let Some(caps) = open_loc_re.captures(trimmed) {
            let target = unquote_text(caps.get(2).map(|m| m.as_str()).unwrap_or(""));
            let location = caps.get(4).map(|m| m.as_str().trim().to_string());
            if !target.is_empty() && system::resolve_known_app(&target).is_none() {
                return Some(LocalCommand::OpenPath { target, location });
            }
        }
    }

    // 7b. Open known standard folders / drives / explicit file paths: "Open Desktop", "Open Downloads", "Open D drive", "Open messi.jpg"
    if let Ok(open_path_re) = Regex::new(
        r"(?i)^(?:open|show|view)\s+(?:the\s+)?(?:(file|folder|directory)\s+)?(.+)$",
    ) {
        if let Some(caps) = open_path_re.captures(trimmed) {
            let explicit_kind = caps.get(1).is_some();
            let raw_target = caps.get(2).map(|m| m.as_str()).unwrap_or("").trim();
            let cleaned = unquote_text(raw_target);
            let cleaned_trim = cleaned
                .trim_end_matches(" file")
                .trim_end_matches(" folder")
                .trim_end_matches(" directory")
                .trim();
            let has_trailing_kind = cleaned_trim.len() < cleaned.len();
            if !cleaned_trim.is_empty()
                && system::resolve_known_app(cleaned_trim).is_none()
                && !is_known_site_keyword(cleaned_trim)
                && (explicit_kind
                    || has_trailing_kind
                    || is_standard_location_name(cleaned_trim)
                    || looks_like_local_file_or_folder(cleaned_trim))
            {
                return Some(LocalCommand::OpenPath {
                    target: cleaned_trim.to_string(),
                    location: None,
                });
            }
        }
    }

    // 7c. Go to / visit / navigate to / open website ("Open YouTube", "Open Gmail", "Open google.com")
    if let Ok(goto_re) = Regex::new(
        r"(?i)^(?:go\s+to|visit|navigate\s+to|browse\s+to|open)\s+(?:the\s+)?(?:website|site|url|page)?\s*(.+)$",
    ) {
        if let Some(caps) = goto_re.captures(trimmed) {
            let target = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
            let target_lower = target.to_lowercase();
            let explicit_web = lower.starts_with("go to ")
                || lower.starts_with("visit ")
                || lower.starts_with("navigate to ")
                || lower.contains("website")
                || lower.contains("http://")
                || lower.contains("https://")
                || is_known_site_keyword(target)
                || (target.contains('.') && !target.contains(' '));
            if explicit_web
                && system::resolve_known_app(&target_lower).is_none()
                && !looks_like_local_file_or_folder(target)
            {
                return Some(LocalCommand::OpenNewTab {
                    app: None,
                    url: Some(normalize_website_target(target)),
                });
            }
        }
    }

    // 8. Open known app
    if let Ok(app_re) = Regex::new(r"(?i)^(?:open|launch|start)\s+(?:the\s+)?(.+)$") {
        if let Some(caps) = app_re.captures(trimmed) {
            let target = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
            if system::resolve_known_app(target).is_some() {
                return Some(LocalCommand::OpenApp {
                    app: target.to_string(),
                });
            }
        }
    }

    // 9. Close known app OR opened file/folder/window ("close messi.jpg", "close Software folder")
    if let Ok(close_re) = Regex::new(r"(?i)^(?:close|quit|exit)\s+(?:the\s+)?(.+)$") {
        if let Some(caps) = close_re.captures(trimmed) {
            let target = unquote_text(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
            if system::resolve_known_app(&target).is_some() {
                return Some(LocalCommand::CloseApp { app: target });
            }
            let win_target = target
                .trim_start_matches("file ")
                .trim_start_matches("folder ")
                .trim_start_matches("window ")
                .trim_end_matches(" window")
                .trim_end_matches(" folder")
                .trim_end_matches(" file")
                .trim()
                .to_string();
            if !win_target.is_empty() {
                return Some(LocalCommand::CloseWindow { target: win_target });
            }
        }
    }

    // 10. Switch window
    if let Ok(sw_re) = Regex::new(r"(?i)^switch\s+(?:to\s+)?(?:window\s+)?(.+)$") {
        if let Some(caps) = sw_re.captures(trimmed) {
            let title = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
            return Some(LocalCommand::SwitchWindow {
                title: title.to_string(),
            });
        }
    }

    // 11. Keyboard shortcut
    if let Ok(kb_re) = Regex::new(r"(?i)^(?:press|shortcut|hotkey)\s+([a-z0-9+ ]+)$") {
        if let Some(caps) = kb_re.captures(trimmed) {
            let combo = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
            return Some(LocalCommand::SendShortcut {
                combo: combo.to_string(),
            });
        }
    }

    // 12. File search
    if let Ok(file_re) = Regex::new(r"(?i)^search\s+files?(?:\s+for)?\s+(.+)$") {
        if let Some(caps) = file_re.captures(trimmed) {
            let query = caps.get(1).map(|m| m.as_str()).unwrap_or("").trim();
            return Some(LocalCommand::SearchFiles {
                query: query.to_string(),
            });
        }
    }

    None
}

/// Pure check (no side effects) for whether `prompt` is handled by Level 1 local execution.
pub fn is_local_command(prompt: &str) -> bool {
    parse_local_command(prompt).is_some()
}

#[derive(Debug, Clone)]
pub struct PendingLocalConfirmation {
    pub action_kind: String,
    pub prompt_text: String,
    pub detail: String,
}

/// Validates destructive/mutating local commands (ALL Rename & Delete) BEFORE requesting confirmation,
/// blocking OS system/protected paths up front and returning human-readable confirmation details.
pub fn inspect_local_confirmation(
    cmd: &LocalCommand,
) -> Result<Option<PendingLocalConfirmation>, String> {
    match cmd {
        LocalCommand::RenamePath {
            target,
            location,
            new_name,
        } => {
            let (old_path, new_path) =
                system::preview_rename_user_path(target, new_name, location.as_deref())?;
            let old_name = old_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(target);
            let next_name = new_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(new_name);
            Ok(Some(PendingLocalConfirmation {
                action_kind: "rename".into(),
                prompt_text: format!("Confirm rename of '{old_name}' to '{next_name}'?"),
                detail: format!(
                    "Current path: {}\nNew path: {}\nReply 'Yes' in chat or voice, or click Approve.",
                    old_path.display(),
                    new_path.display()
                ),
            }))
        }
        LocalCommand::DeletePath { target, location } => {
            let target_path = system::preview_delete_user_path(target, location.as_deref())?;
            let kind = if target_path.is_dir() { "folder" } else { "file" };
            let name = target_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(target);
            Ok(Some(PendingLocalConfirmation {
                action_kind: "delete".into(),
                prompt_text: format!("Confirm moving {kind} '{name}' to Trash?"),
                detail: format!(
                    "Target path: {}\nAction: Move {kind} to system Trash / Recycle Bin.\nReply 'Yes' in chat or voice, or click Approve.",
                    target_path.display()
                ),
            }))
        }
        _ => Ok(None),
    }
}

/// Returns a Dry-Run simulation description if Dry-Run mode is enabled for a mutating command.
pub fn describe_dry_run_command(cmd: &LocalCommand) -> Option<String> {
    match cmd {
        LocalCommand::DictateInEditor { app, text, new_tab } => Some(format!(
            "[Dry-Run] Would focus '{app}'{} and type {} character(s) (no OS changes made).",
            if *new_tab { " and open a new tab" } else { "" },
            text.len()
        )),
        LocalCommand::TypeText { text } => Some(format!(
            "[Dry-Run] Would type {} character(s) into active window (no OS changes made).",
            text.len()
        )),
        LocalCommand::OpenPath { target, location } => Some(format!(
            "[Dry-Run] Would open '{}'{} (no OS changes made).",
            target,
            location.as_ref().map(|l| format!(" from {l}")).unwrap_or_default()
        )),
        LocalCommand::RenamePath {
            target,
            location,
            new_name,
        } => Some(format!(
            "[Dry-Run] Would prompt confirmation and rename '{}'{} to '{}' (no OS changes made).",
            target,
            location.as_ref().map(|l| format!(" in {l}")).unwrap_or_default(),
            new_name
        )),
        LocalCommand::DeletePath { target, location } => Some(format!(
            "[Dry-Run] Would prompt confirmation and move '{}'{} to Trash (no OS changes made).",
            target,
            location.as_ref().map(|l| format!(" in {l}")).unwrap_or_default()
        )),
        LocalCommand::CreateFolder { name, location } => Some(format!(
            "[Dry-Run] Would create folder '{}'{} (no OS changes made).",
            name,
            location.as_ref().map(|l| format!(" in {l}")).unwrap_or_default()
        )),
        LocalCommand::OpenApp { app } => Some(format!(
            "[Dry-Run] Would open/focus application '{app}' (no OS changes made)."
        )),
        LocalCommand::CloseApp { app } => Some(format!(
            "[Dry-Run] Would close application '{app}' (no OS changes made)."
        )),
        LocalCommand::CloseWindow { target } => Some(format!(
            "[Dry-Run] Would close window '{target}' (no OS changes made)."
        )),
        LocalCommand::SendShortcut { combo } => Some(format!(
            "[Dry-Run] Would send shortcut '{combo}' (no OS changes made)."
        )),
        _ => None,
    }
}

/// Executes a parsed Level-1 local command without calling any local or cloud LLM.
/// Note: Rename/Delete require explicit user confirmation and are refused if called unconfirmed.
pub fn try_execute_local(
    prompt: &str,
    settings: &AppSettings,
    guard: &SafetyGuard,
) -> Option<Result<Level1Result, String>> {
    try_execute_local_with_context(prompt, settings, guard, None, None)
}

/// Context-aware variant that reuses the last active browser and last active folder/drive.
/// Unconfirmed Rename/Delete commands are refused here so every execution passes ConfirmationHub.
pub fn try_execute_local_with_context(
    prompt: &str,
    settings: &AppSettings,
    guard: &SafetyGuard,
    preferred_browser: Option<&str>,
    preferred_location: Option<&str>,
) -> Option<Result<Level1Result, String>> {
    let cmd = parse_local_command(prompt)?;
    if matches!(
        cmd,
        LocalCommand::RenamePath { .. } | LocalCommand::DeletePath { .. }
    ) {
        return Some(Err(
            "Delete and rename actions require explicit user confirmation before execution.".into(),
        ));
    }
    Some(execute_local_command(
        cmd,
        settings,
        guard,
        preferred_browser,
        preferred_location,
    ))
}

/// Executes an already-confirmed parsed Level-1 command.
pub fn execute_confirmed_local_command(
    cmd: LocalCommand,
    settings: &AppSettings,
    guard: &SafetyGuard,
    preferred_browser: Option<&str>,
    preferred_location: Option<&str>,
) -> Result<Level1Result, String> {
    execute_local_command(cmd, settings, guard, preferred_browser, preferred_location)
}

fn execute_local_command(
    cmd: LocalCommand,
    settings: &AppSettings,
    guard: &SafetyGuard,
    preferred_browser: Option<&str>,
    preferred_location: Option<&str>,
) -> Result<Level1Result, String> {
    match cmd {
        LocalCommand::DictateInEditor { app, text, new_tab } => {
            let reply = system::dictate_in_app(
                Some(&app),
                &text,
                new_tab,
                false,
                &settings.control,
                guard,
            )?;
            Ok(Level1Result {
                reply,
                ui_signal: None,
            })
        }
        LocalCommand::TypeText { text } => {
            let reply = system::dictate_in_app(
                None,
                &text,
                false,
                false,
                &settings.control,
                guard,
            )?;
            Ok(Level1Result {
                reply,
                ui_signal: None,
            })
        }
        LocalCommand::OpenPath { target, location } => {
            guard.validate_safe_user_path(&target)?;
            let reply = system::open_user_path(&target, location.as_deref())?;
            Ok(Level1Result {
                reply,
                ui_signal: None,
            })
        }
        LocalCommand::RenamePath {
            target,
            location,
            new_name,
        } => {
            guard.validate_safe_user_path(&target)?;
            guard.validate_safe_user_path(&new_name)?;
            let reply = system::rename_user_path(&target, &new_name, location.as_deref())?;
            Ok(Level1Result {
                reply,
                ui_signal: None,
            })
        }
        LocalCommand::DeletePath { target, location } => {
            guard.validate_safe_user_path(&target)?;
            let reply = system::delete_user_path(&target, location.as_deref())?;
            Ok(Level1Result {
                reply,
                ui_signal: None,
            })
        }
        LocalCommand::CreateFolder { name, location } => {
            guard.validate_safe_user_path(&name)?;
            let reply = system::create_user_folder(&name, location.as_deref())?;
            Ok(Level1Result {
                reply,
                ui_signal: None,
            })
        }
        LocalCommand::FindPath { query, location } => {
            guard.validate_safe_user_path(&query)?;
            let effective_loc = location.as_deref().or(preferred_location);
            let matches = system::find_matching_paths(&query, effective_loc, 8);
            let reply = if matches.is_empty() {
                format!(
                    "Could not find '{}'{}",
                    query,
                    effective_loc
                        .map(|l| format!(" in {l}"))
                        .unwrap_or_default()
                )
            } else {
                let formatted: Vec<String> =
                    matches.iter().map(|p| p.display().to_string()).collect();
                format!("Found:\n- {}", formatted.join("\n- "))
            };
            Ok(Level1Result {
                reply,
                ui_signal: None,
            })
        }
        LocalCommand::FindLatestDownload { ext, open } => {
            let path = system::find_latest_downloaded_file(ext.as_deref())?;
            let reply = if open {
                system::open_user_path(&path.to_string_lossy(), None)?
            } else {
                format!("Latest downloaded file: '{}'", path.display())
            };
            Ok(Level1Result {
                reply,
                ui_signal: None,
            })
        }
        LocalCommand::CloseWindow { target } => {
            let reply = system::close_window_by_title(&target)?;
            Ok(Level1Result {
                reply,
                ui_signal: None,
            })
        }
        LocalCommand::OpenBrowser => {
            let reply = system::open_default_browser(&settings.control, guard)?;
            Ok(Level1Result {
                reply,
                ui_signal: None,
            })
        }
        LocalCommand::SearchWeb { query, browser } => {
            if !settings.control.allow_keyboard {
                return Err("Keyboard control is disabled in Settings -> Computer Control.".into());
            }
            let search_url = encode_google_search_url(&query);
            let target_browser = browser.as_deref().or(preferred_browser);
            let reply = system::open_new_tab_in_app(
                target_browser,
                Some(&search_url),
                &settings.control,
                guard,
            )?;
            Ok(Level1Result {
                reply,
                ui_signal: None,
            })
        }
        LocalCommand::PrevBrowserTab => {
            if !settings.control.allow_keyboard {
                return Err("Keyboard control is disabled in Settings -> Computer Control.".into());
            }
            system::send_shortcut_to_external_window("Ctrl+Shift+Tab", true)?;
            Ok(Level1Result {
                reply: "Switched to previous browser tab.".into(),
                ui_signal: None,
            })
        }
        LocalCommand::CloseCurrentTab => {
            if !settings.control.allow_keyboard {
                return Err("Keyboard control is disabled in Settings -> Computer Control.".into());
            }
            system::send_shortcut_to_external_window("Ctrl+W", true)?;
            Ok(Level1Result {
                reply: "Closed the active tab.".into(),
                ui_signal: None,
            })
        }
        LocalCommand::MinimizeWindow => Ok(Level1Result {
            reply: system::minimize_active_window()?,
            ui_signal: None,
        }),
        LocalCommand::MaximizeWindow => Ok(Level1Result {
            reply: system::maximize_active_window()?,
            ui_signal: None,
        }),
        LocalCommand::CloseActiveApp => Ok(Level1Result {
            reply: system::close_active_window()?,
            ui_signal: None,
        }),
        LocalCommand::SwitchPreviousApp => Ok(Level1Result {
            reply: system::switch_to_previous_application()?,
            ui_signal: None,
        }),
        LocalCommand::ShowDesktop => Ok(Level1Result {
            reply: system::show_desktop()?,
            ui_signal: None,
        }),
        LocalCommand::ExternalShortcut { combo, label } => {
            if !settings.control.allow_keyboard {
                return Err("Keyboard control is disabled in Settings -> Computer Control.".into());
            }
            system::send_shortcut_to_external_window(&combo, false)?;
            Ok(Level1Result {
                reply: label.into(),
                ui_signal: None,
            })
        }
        LocalCommand::ScrollDir { delta_y } => {
            if !settings.control.allow_mouse {
                return Err("Mouse control is disabled in Settings -> Computer Control.".into());
            }
            let _ = system::focus_active_external_window();
            input::scroll(delta_y)?;
            Ok(Level1Result {
                reply: if delta_y < 0 {
                    "Scrolled down.".into()
                } else {
                    "Scrolled up.".into()
                },
                ui_signal: None,
            })
        }
        LocalCommand::OpenNewTab { app, url } => {
            if !settings.control.allow_keyboard {
                return Err("Keyboard control is disabled in Settings -> Computer Control.".into());
            }
            let msg = system::open_new_tab_in_app(
                app.as_deref(),
                url.as_deref(),
                &settings.control,
                guard,
            )?;
            Ok(Level1Result {
                reply: msg,
                ui_signal: None,
            })
        }
        LocalCommand::OpenUrlInBrowser { url, browser } => {
            let msg = if let Some(br) = browser {
                system::open_website_in_browser(&url, &br, &settings.control, guard)?
            } else {
                system::open_website(&url, guard)?
            };
            Ok(Level1Result {
                reply: msg,
                ui_signal: None,
            })
        }
        LocalCommand::NewChat => Ok(Level1Result {
            reply: "Started a fresh conversation.".into(),
            ui_signal: Some(LocalUiSignal::NewChat),
        }),
        LocalCommand::OpenSettings => Ok(Level1Result {
            reply: "Opening SKYDESK Settings.".into(),
            ui_signal: Some(LocalUiSignal::OpenSettings("general".into())),
        }),
        LocalCommand::OpenHistory => Ok(Level1Result {
            reply: "Showing conversation history.".into(),
            ui_signal: Some(LocalUiSignal::OpenHistory),
        }),
        LocalCommand::PauseAssistant => Ok(Level1Result {
            reply: "Assistant paused locally.".into(),
            ui_signal: Some(LocalUiSignal::PauseAssistant),
        }),
        LocalCommand::HideAvatar => Ok(Level1Result {
            reply: "Floating avatar hidden. Use the system tray icon to restore it.".into(),
            ui_signal: Some(LocalUiSignal::HideAvatar),
        }),
        LocalCommand::TakeScreenshot => {
            if !settings.control.allow_screenshot {
                return Err("Screenshot permission is disabled in Settings -> Computer Control.".into());
            }
            Ok(Level1Result {
                reply: "Captured an on-demand screenshot of your screen.".into(),
                ui_signal: Some(LocalUiSignal::TakeScreenshot),
            })
        }
        LocalCommand::LockWorkstation => Ok(Level1Result {
            reply: system::lock_workstation()?,
            ui_signal: None,
        }),
        LocalCommand::AdjustVolume(action) => Ok(Level1Result {
            reply: system::adjust_volume(action)?,
            ui_signal: None,
        }),
        LocalCommand::OpenApp { app } => Ok(Level1Result {
            reply: system::open_application(&app, &settings.control, guard)?,
            ui_signal: None,
        }),
        LocalCommand::CloseApp { app } => Ok(Level1Result {
            reply: system::close_application(&app, &settings.control, guard)?,
            ui_signal: None,
        }),
        LocalCommand::SwitchWindow { title } => Ok(Level1Result {
            reply: system::switch_window_by_title(&title)?,
            ui_signal: None,
        }),
        LocalCommand::SendShortcut { combo } => {
            if !settings.control.allow_keyboard {
                return Err("Keyboard control is disabled in Settings -> Computer Control.".into());
            }
            input::send_shortcut(&combo)?;
            Ok(Level1Result {
                reply: format!("Pressed keyboard shortcut {combo}."),
                ui_signal: None,
            })
        }
        LocalCommand::SearchFiles { query } => {
            let results = system::search_user_files(&query, 8);
            let reply = if results.is_empty() {
                format!("No matching files found in Documents, Desktop, or Downloads for '{query}'.")
            } else {
                format!("Found local files for '{query}':\n- {}", results.join("\n- "))
            };
            Ok(Level1Result {
                reply,
                ui_signal: None,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_local_commands_without_side_effects() {
        assert_eq!(parse_local_command("open settings"), Some(LocalCommand::OpenSettings));
        assert_eq!(parse_local_command("take screenshot"), Some(LocalCommand::TakeScreenshot));
        assert_eq!(
            parse_local_command("open google.com in firefox"),
            Some(LocalCommand::OpenUrlInBrowser {
                url: "https://google.com".into(),
                browser: Some("firefox".into()),
            })
        );
        assert_eq!(
            parse_local_command("open firefox and go to youtube"),
            Some(LocalCommand::OpenUrlInBrowser {
                url: "https://www.youtube.com".into(),
                browser: Some("firefox".into()),
            })
        );
        assert_eq!(
            parse_local_command("open new tab"),
            Some(LocalCommand::OpenNewTab {
                app: None,
                url: None,
            })
        );
        assert_eq!(
            parse_local_command("open tab"),
            Some(LocalCommand::OpenNewTab {
                app: None,
                url: None,
            })
        );
        assert_eq!(
            parse_local_command("open new window in notepad"),
            Some(LocalCommand::OpenNewTab {
                app: Some("notepad".into()),
                url: None,
            })
        );
        assert_eq!(
            parse_local_command("open new window in firefox"),
            Some(LocalCommand::OpenNewTab {
                app: Some("firefox".into()),
                url: None,
            })
        );
        assert_eq!(
            parse_local_command("open new window in chrome"),
            Some(LocalCommand::OpenNewTab {
                app: Some("chrome".into()),
                url: None,
            })
        );
        assert_eq!(
            parse_local_command("open tab in firefox"),
            Some(LocalCommand::OpenNewTab {
                app: Some("firefox".into()),
                url: None,
            })
        );
        assert_eq!(
            parse_local_command("open text editor and type Hello SKYDESK"),
            Some(LocalCommand::DictateInEditor {
                app: "text editor".into(),
                text: "Hello SKYDESK".into(),
                new_tab: false,
            })
        );
        assert_eq!(
            parse_local_command("Opene a new Notepad window and type: google.com"),
            Some(LocalCommand::DictateInEditor {
                app: "Notepad".into(),
                text: "google.com".into(),
                new_tab: false,
            })
        );
        assert_eq!(
            parse_local_command("open a new text editor window and type hello world"),
            Some(LocalCommand::DictateInEditor {
                app: "text editor".into(),
                text: "hello world".into(),
                new_tab: false,
            })
        );
        assert_eq!(
            parse_local_command("enter text \"hello\" in notepad"),
            Some(LocalCommand::DictateInEditor {
                app: "notepad".into(),
                text: "hello".into(),
                new_tab: false,
            })
        );
        assert_eq!(
            parse_local_command("open new tab in notepad and enter text \"Hello\""),
            Some(LocalCommand::DictateInEditor {
                app: "notepad".into(),
                text: "Hello".into(),
                new_tab: true,
            })
        );
        assert_eq!(
            parse_local_command("open messi.jpg file from desktop"),
            Some(LocalCommand::OpenPath {
                target: "messi.jpg".into(),
                location: Some("desktop".into()),
            })
        );
        assert_eq!(
            parse_local_command("can you please open Software folder from home folder"),
            Some(LocalCommand::OpenPath {
                target: "Software".into(),
                location: Some("home folder".into()),
            })
        );
        assert_eq!(
            parse_local_command("rename messi.jpg in desktop to goat.jpg"),
            Some(LocalCommand::RenamePath {
                target: "messi.jpg".into(),
                location: Some("desktop".into()),
                new_name: "goat.jpg".into(),
            })
        );
        assert_eq!(
            parse_local_command("delete messi.jpg from desktop"),
            Some(LocalCommand::DeletePath {
                target: "messi.jpg".into(),
                location: Some("desktop".into()),
            })
        );
        assert_eq!(
            parse_local_command("move Test folder in desktop to trash"),
            Some(LocalCommand::DeletePath {
                target: "Test".into(),
                location: Some("desktop".into()),
            })
        );
        assert_eq!(
            parse_local_command("close messi.jpg"),
            Some(LocalCommand::CloseWindow {
                target: "messi.jpg".into(),
            })
        );
        assert_eq!(
            parse_local_command("Open browser."),
            Some(LocalCommand::OpenBrowser)
        );
        assert_eq!(
            parse_local_command("Bring Chrome here"),
            Some(LocalCommand::OpenApp {
                app: "Chrome".into(),
            })
        );
        assert_eq!(
            parse_local_command("Open YouTube"),
            Some(LocalCommand::OpenNewTab {
                app: None,
                url: Some("https://www.youtube.com".into()),
            })
        );
        assert_eq!(
            parse_local_command("Open Google and search for AI tools"),
            Some(LocalCommand::SearchWeb {
                query: "AI tools".into(),
                browser: None,
            })
        );
        assert_eq!(
            parse_local_command("Search for React tutorials"),
            Some(LocalCommand::SearchWeb {
                query: "React tutorials".into(),
                browser: None,
            })
        );
        assert_eq!(
            parse_local_command("Switch to my previous browser tab"),
            Some(LocalCommand::PrevBrowserTab)
        );
        assert_eq!(
            parse_local_command("Close this tab"),
            Some(LocalCommand::CloseCurrentTab)
        );
        assert_eq!(
            parse_local_command("Open Desktop."),
            Some(LocalCommand::OpenPath {
                target: "Desktop".into(),
                location: None,
            })
        );
        assert_eq!(
            parse_local_command("Find my latest downloaded PDF."),
            Some(LocalCommand::FindLatestDownload {
                ext: Some("pdf".into()),
                open: false,
            })
        );
        assert_eq!(
            parse_local_command("Minimize the current window."),
            Some(LocalCommand::MinimizeWindow)
        );
        assert_eq!(
            parse_local_command("create new folder \"Test\" in desktop"),
            Some(LocalCommand::CreateFolder {
                name: "Test".into(),
                location: Some("desktop".into()),
            })
        );
        assert_eq!(
            parse_local_command("Show Desktop."),
            Some(LocalCommand::ShowDesktop)
        );
        // Must delegate visual selection / multi-step / pronoun follow-ups to visual Operator
        assert!(parse_local_command("Select the Projects folder on Desktop.").is_none());
        assert!(parse_local_command("Select it.").is_none());
        assert!(parse_local_command("Open Chrome, search for Three.js tutorials and open the first result.").is_none());
        assert!(parse_local_command("open a new tab in notepad and draft/enter a sample leave application request due to ill.").is_none());
        assert!(parse_local_command("Open Chrome, search for React docs and summarize it").is_none());
    }

    #[test]
    fn blocks_unconfirmed_delete_and_rename_in_direct_level1() {
        let guard = SafetyGuard::new();
        let settings = AppSettings::default();
        let res_rename = try_execute_local("rename messi.jpg to goat.jpg", &settings, &guard);
        assert!(matches!(res_rename, Some(Err(_))));
        let res_del = try_execute_local("delete messi.jpg", &settings, &guard);
        assert!(matches!(res_del, Some(Err(_))));
    }

    #[test]
    fn validates_rename_and_delete_before_confirmation() {
        let temp_base = std::env::temp_dir().join(format!("skydesk_l1_confirm_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_base);
        std::fs::create_dir_all(&temp_base).unwrap();
        let sample = temp_base.join("old_doc.txt");
        std::fs::write(&sample, b"hello").unwrap();

        let loc = temp_base.to_string_lossy().to_string();
        let rename_cmd = LocalCommand::RenamePath {
            target: "old_doc.txt".into(),
            location: Some(loc.clone()),
            new_name: "new_doc.txt".into(),
        };
        let preview_ren = inspect_local_confirmation(&rename_cmd).unwrap().unwrap();
        assert_eq!(preview_ren.action_kind, "rename");
        assert!(preview_ren.prompt_text.contains("old_doc.txt"));

        let del_cmd = LocalCommand::DeletePath {
            target: "old_doc.txt".into(),
            location: Some(loc),
        };
        let preview_del = inspect_local_confirmation(&del_cmd).unwrap().unwrap();
        assert_eq!(preview_del.action_kind, "delete");
        assert!(preview_del.prompt_text.contains("old_doc.txt"));

        let sys_del = LocalCommand::DeletePath {
            target: "/etc/passwd".into(),
            location: None,
        };
        assert!(inspect_local_confirmation(&sys_del).is_err());

        let _ = std::fs::remove_dir_all(&temp_base);
    }

    #[test]
    fn normalizes_typos_and_routes_select_to_visual_operator() {
        assert_eq!(
            normalize_for_intent("can u pls slct test fldr on dsktp"),
            "can u please select test folder on desktop"
        );
        assert_eq!(normalize_for_intent("wat is typd in notpad"), "what is typed in notepad");
        assert!(parse_local_command("opne chrome").is_some());
        assert!(parse_local_command("slct Test fldr on dsktp").is_none());
    }

    #[test]
    fn normalizes_website_targets() {
        assert_eq!(normalize_website_target("youtube"), "https://www.youtube.com");
        assert_eq!(normalize_website_target("react.dev"), "https://react.dev");
        assert_eq!(normalize_website_target("https://github.com/"), "https://github.com/");
    }
}
