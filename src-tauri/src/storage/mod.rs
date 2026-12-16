use crate::models::{AppSettings, ChatMessage, Conversation, QuickAction, UsageSummary};
use chrono::Utc;
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Mutex;
use uuid::Uuid;

pub struct Storage {
    conn: Mutex<Connection>,
}

impl Storage {
    pub fn open(db_path: PathBuf) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("Create db dir failed: {e}"))?;
        }
        let conn = Connection::open(db_path).map_err(|e| format!("Open SQLite failed: {e}"))?;
        let storage = Self {
            conn: Mutex::new(conn),
        };
        storage.migrate()?;
        storage.seed_quick_actions()?;
        Ok(storage)
    }

    fn migrate(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS conversations (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                conversation_id TEXT NOT NULL,
                role TEXT NOT NULL,
                content TEXT NOT NULL,
                timestamp TEXT NOT NULL,
                source_mode TEXT NOT NULL,
                execution_tier TEXT,
                tokens_used INTEGER NOT NULL DEFAULT 0,
                has_screenshot INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(conversation_id) REFERENCES conversations(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_messages_conv_time
            ON messages(conversation_id, timestamp);

            CREATE TABLE IF NOT EXISTS quick_actions (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                description TEXT NOT NULL,
                command_prompt TEXT NOT NULL,
                action_type TEXT NOT NULL,
                icon TEXT NOT NULL,
                pinned INTEGER NOT NULL DEFAULT 1,
                usage_count INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS usage_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                day TEXT NOT NULL,
                tier TEXT NOT NULL,
                tokens_used INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS response_cache (
                cache_key TEXT PRIMARY KEY,
                response_text TEXT NOT NULL,
                created_at_epoch INTEGER NOT NULL
            );
            ",
        )
        .map_err(|e| format!("SQLite migration failed: {e}"))?;
        Ok(())
    }

    fn seed_quick_actions(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM quick_actions", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if count > 0 {
            return Ok(());
        }

        let defaults = vec![
            ("qa-chrome", "Open Chrome", "Launch Google Chrome browser", "open chrome", "local", "globe", true),
            ("qa-vscode", "Open VS Code", "Launch Visual Studio Code", "open vs code", "local", "code", true),
            ("qa-explorer", "Open File Explorer", "Open Windows File Explorer", "open file explorer", "local", "folder", true),
            ("qa-calc", "Open Calculator", "Open Windows Calculator", "open calculator", "local", "calculator", true),
            ("qa-screenshot", "Take Screenshot", "Capture current screen on demand", "take screenshot", "local", "camera", true),
            ("qa-lock", "Lock Windows", "Lock the Windows workstation", "lock windows", "local", "lock", false),
            ("qa-vol-mute", "Toggle Mute", "Mute or unmute system volume", "mute volume", "local", "volume-x", false),
            ("qa-search-files", "Search Files", "Search local user files", "search files", "local", "search", false),
            ("qa-website", "Open React Docs", "Open react.dev in browser", "open website https://react.dev", "local", "external-link", false),
            ("qa-new-chat", "Start New Chat", "Create a fresh conversation thread", "start new chat", "local", "message-square-plus", true),
        ];

        for (id, name, desc, prompt, action_type, icon, pinned) in defaults {
            conn.execute(
                "INSERT INTO quick_actions (id, name, description, command_prompt, action_type, icon, pinned, usage_count)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)",
                params![id, name, desc, prompt, action_type, icon, if pinned { 1 } else { 0 }],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn load_settings(&self) -> Result<AppSettings, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare("SELECT value_json FROM settings WHERE key = 'app_settings'")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        if let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let raw: String = row.get(0).map_err(|e| e.to_string())?;
            let mut settings: AppSettings =
                serde_json::from_str(&raw).map_err(|e| format!("Invalid settings JSON: {e}"))?;
            if settings.ai.provider == crate::models::AiProviderKind::Gemini
                && (settings.ai.model == "gemini-2.5-flash"
                    || settings.ai.model == "gemini-3.8-flash")
            {
                let upgraded = crate::ai::model_config::resolve_gemini_model("");
                log::info!(
                    "Migrating Gemini model '{}' in saved settings to '{}'",
                    settings.ai.model,
                    upgraded
                );
                settings.ai.model = upgraded;
            }
            Ok(settings)
        } else {
            Ok(AppSettings::default())
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let raw = serde_json::to_string(settings).map_err(|e| e.to_string())?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO settings (key, value_json, updated_at) VALUES ('app_settings', ?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
            params![raw, now],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn create_conversation(&self, title: Option<String>) -> Result<Conversation, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        let title = title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "New Conversation".to_string());

        conn.execute(
            "INSERT INTO conversations (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
            params![id, title, now, now],
        )
        .map_err(|e| e.to_string())?;

        Ok(Conversation {
            id,
            title,
            created_at: now.clone(),
            updated_at: now,
            message_count: 0,
        })
    }

    pub fn ensure_default_conversation(&self) -> Result<Conversation, String> {
        let existing = self.list_conversations()?;
        if let Some(first) = existing.into_iter().next() {
            Ok(first)
        } else {
            self.create_conversation(Some("SKYDESK Session".to_string()))
        }
    }

    pub fn list_conversations(&self) -> Result<Vec<Conversation>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT c.id, c.title, c.created_at, c.updated_at, COUNT(m.id) as msg_count
                 FROM conversations c
                 LEFT JOIN messages m ON m.conversation_id = c.id
                 GROUP BY c.id
                 ORDER BY c.updated_at DESC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Conversation {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    created_at: row.get(2)?,
                    updated_at: row.get(3)?,
                    message_count: row.get(4)?,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn get_messages(&self, conversation_id: &str) -> Result<Vec<ChatMessage>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, conversation_id, role, content, timestamp, source_mode, execution_tier, tokens_used, has_screenshot
                 FROM messages WHERE conversation_id = ?1 ORDER BY timestamp ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![conversation_id], |row| {
                Ok(ChatMessage {
                    id: row.get(0)?,
                    conversation_id: row.get(1)?,
                    role: row.get(2)?,
                    content: row.get(3)?,
                    timestamp: row.get(4)?,
                    source_mode: row.get(5)?,
                    execution_tier: row.get(6)?,
                    tokens_used: row.get::<_, i64>(7)? as u64,
                    has_screenshot: row.get::<_, i64>(8)? != 0,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn append_message(&self, msg: &ChatMessage, store_locally: bool) -> Result<(), String> {
        if !store_locally {
            return Ok(());
        }
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT OR IGNORE INTO conversations (id, title, created_at, updated_at) VALUES (?1, 'Conversation', ?2, ?2)",
            params![msg.conversation_id, msg.timestamp],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT INTO messages (id, conversation_id, role, content, timestamp, source_mode, execution_tier, tokens_used, has_screenshot)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                msg.id,
                msg.conversation_id,
                msg.role,
                msg.content,
                msg.timestamp,
                msg.source_mode,
                msg.execution_tier,
                msg.tokens_used as i64,
                if msg.has_screenshot { 1 } else { 0 }
            ],
        )
        .map_err(|e| e.to_string())?;

        // Auto-title conversation from first user prompt if still generic
        if msg.role == "user" {
            let preview: String = msg.content.chars().take(42).collect();
            let title = if msg.content.chars().count() > 42 {
                format!("{preview}…")
            } else {
                preview
            };
            conn.execute(
                "UPDATE conversations SET updated_at = ?1,
                 title = CASE WHEN title IN ('New Conversation', 'SKYDESK Session', 'Conversation') THEN ?2 ELSE title END
                 WHERE id = ?3",
                params![msg.timestamp, title, msg.conversation_id],
            )
            .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                "UPDATE conversations SET updated_at = ?1 WHERE id = ?2",
                params![msg.timestamp, msg.conversation_id],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn clear_conversation(&self, conversation_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM messages WHERE conversation_id = ?1",
            params![conversation_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_conversation(&self, conversation_id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM conversations WHERE id = ?1", params![conversation_id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn clear_all_history(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM messages", [])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM conversations", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_quick_actions(&self) -> Result<Vec<QuickAction>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, description, command_prompt, action_type, icon, pinned, usage_count
                 FROM quick_actions ORDER BY pinned DESC, usage_count DESC, name ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(QuickAction {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    description: row.get(2)?,
                    command_prompt: row.get(3)?,
                    action_type: row.get(4)?,
                    icon: row.get(5)?,
                    pinned: row.get::<_, i64>(6)? != 0,
                    usage_count: row.get(7)?,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut list = Vec::new();
        for item in rows {
            list.push(item.map_err(|e| e.to_string())?);
        }
        Ok(list)
    }

    pub fn save_quick_action(&self, action: &QuickAction) -> Result<QuickAction, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let id = if action.id.trim().is_empty() {
            format!("qa-{}", Uuid::new_v4())
        } else {
            action.id.clone()
        };
        conn.execute(
            "INSERT INTO quick_actions (id, name, description, command_prompt, action_type, icon, pinned, usage_count)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               description = excluded.description,
               command_prompt = excluded.command_prompt,
               action_type = excluded.action_type,
               icon = excluded.icon,
               pinned = excluded.pinned",
            params![
                id,
                action.name,
                action.description,
                action.command_prompt,
                action.action_type,
                action.icon,
                if action.pinned { 1 } else { 0 },
                action.usage_count
            ],
        )
        .map_err(|e| e.to_string())?;

        Ok(QuickAction {
            id,
            ..action.clone()
        })
    }

    pub fn increment_quick_action_usage(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            "UPDATE quick_actions SET usage_count = usage_count + 1 WHERE id = ?1",
            params![id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn delete_quick_action(&self, id: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM quick_actions WHERE id = ?1", params![id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn record_usage(&self, tier: &str, tokens_used: u64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now = Utc::now();
        let day = now.format("%Y-%m-%d").to_string();
        conn.execute(
            "INSERT INTO usage_events (day, tier, tokens_used, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![day, tier, tokens_used as i64, now.to_rfc3339()],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_usage_summary(&self, daily_token_limit: u64) -> Result<UsageSummary, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let today = Utc::now().format("%Y-%m-%d").to_string();

        let mut summary = UsageSummary {
            total_requests: 0,
            level1_local_requests: 0,
            level2_local_llm_requests: 0,
            level3_cloud_requests: 0,
            cached_requests: 0,
            estimated_tokens_today: 0,
            estimated_tokens_total: 0,
            daily_token_limit,
        };

        let mut stmt = conn
            .prepare("SELECT tier, COUNT(*), COALESCE(SUM(tokens_used), 0) FROM usage_events GROUP BY tier")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)? as u64,
                    row.get::<_, i64>(2)? as u64,
                ))
            })
            .map_err(|e| e.to_string())?;

        for item in rows {
            let (tier, count, tokens) = item.map_err(|e| e.to_string())?;
            summary.total_requests += count;
            summary.estimated_tokens_total += tokens;
            match tier.as_str() {
                "level1_local" => summary.level1_local_requests += count,
                "level2_local_llm" => summary.level2_local_llm_requests += count,
                "level3_cloud" => summary.level3_cloud_requests += count,
                "cached" => summary.cached_requests += count,
                _ => {}
            }
        }

        let today_tokens: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(tokens_used), 0) FROM usage_events WHERE day = ?1",
                params![today],
                |r| r.get(0),
            )
            .unwrap_or(0);
        summary.estimated_tokens_today = today_tokens as u64;

        Ok(summary)
    }

    pub fn hash_cache_key(prompt: &str, model: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(model.as_bytes());
        hasher.update(b"::");
        hasher.update(prompt.trim().to_lowercase().as_bytes());
        hex::encode(hasher.finalize())
    }

    pub fn get_cached_response(&self, key: &str, ttl_seconds: u64) -> Result<Option<String>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now_epoch = Utc::now().timestamp();
        let mut stmt = conn
            .prepare("SELECT response_text, created_at_epoch FROM response_cache WHERE cache_key = ?1")
            .map_err(|e| e.to_string())?;
        let mut rows = stmt.query(params![key]).map_err(|e| e.to_string())?;
        if let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let text: String = row.get(0).map_err(|e| e.to_string())?;
            let created: i64 = row.get(1).map_err(|e| e.to_string())?;
            if now_epoch - created <= ttl_seconds as i64 {
                return Ok(Some(text));
            }
        }
        Ok(None)
    }

    pub fn set_cached_response(&self, key: &str, response_text: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let now_epoch = Utc::now().timestamp();
        conn.execute(
            "INSERT INTO response_cache (cache_key, response_text, created_at_epoch)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(cache_key) DO UPDATE SET response_text = excluded.response_text, created_at_epoch = excluded.created_at_epoch",
            params![key, response_text, now_epoch],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn clear_cache(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM response_cache", [])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_roundtrip_conversations_and_cache() {
        let tmp = std::env::temp_dir().join(format!("skydesk_test_{}.db", Uuid::new_v4()));
        let store = Storage::open(tmp.clone()).unwrap();
        let conv = store.create_conversation(None).unwrap();
        let msg = ChatMessage {
            id: Uuid::new_v4().to_string(),
            conversation_id: conv.id.clone(),
            role: "user".into(),
            content: "Explain React hooks briefly".into(),
            timestamp: Utc::now().to_rfc3339(),
            source_mode: "chat".into(),
            execution_tier: None,
            tokens_used: 0,
            has_screenshot: false,
        };
        store.append_message(&msg, true).unwrap();
        let msgs = store.get_messages(&conv.id).unwrap();
        assert_eq!(msgs.len(), 1);

        let key = Storage::hash_cache_key("hello", "gpt-4o-mini");
        store.set_cached_response(&key, "world").unwrap();
        assert_eq!(store.get_cached_response(&key, 60).unwrap().as_deref(), Some("world"));

        let _ = std::fs::remove_file(tmp);
    }
}

