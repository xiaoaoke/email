use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub email: String,
    pub display_name: String,
    pub provider_id: String,
    pub auth_type: String, // "password" | "oauth2"
    pub imap_host: String,
    pub imap_port: u16,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub use_ssl: bool,
    pub sort_order: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: i64,
    pub account_id: String,
    pub name: String,
    pub remote_name: String,
    pub role: String,
    pub uid_validity: u32,
    pub last_synced_uid: u32,
    pub unread_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageSummary {
    pub id: i64,
    pub account_id: String,
    pub account_email: String,
    pub folder_id: i64,
    pub uid: u32,
    pub subject: String,
    pub from_name: String,
    pub from_addr: String,
    pub date_ts: i64,
    pub snippet: String,
    pub is_seen: bool,
    pub is_flagged: bool,
    pub has_attachments: bool,
    pub body_fetched: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentRecord {
    pub id: i64,
    pub message_id: i64,
    pub part_id: Option<String>,
    pub filename: String,
    pub content_type: String,
    pub content_id: Option<String>,
    pub size: i64,
    pub saved_path: Option<String>,
    pub is_downloaded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageDetail {
    pub id: i64,
    pub account_id: String,
    pub folder_id: i64,
    pub uid: u32,
    pub message_id: Option<String>,
    pub references: Vec<String>,
    pub subject: String,
    pub from_name: String,
    pub from_addr: String,
    pub reply_to: Option<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub date_ts: i64,
    pub is_seen: bool,
    pub is_flagged: bool,
    pub text_plain: Option<String>,
    pub text_html: Option<String>,
    pub attachments: Vec<AttachmentRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentListItem {
    pub id: i64,
    pub message_id: i64,
    pub filename: String,
    pub content_type: String,
    pub size: i64,
    pub saved_path: Option<String>,
    pub subject: String,
    pub from_name: String,
    pub date_ts: i64,
    pub account_email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactSuggestion {
    pub name: String,
    pub email: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadItem {
    pub id: i64,
    pub subject: String,
    pub from_name: String,
    pub from_addr: String,
    pub date_ts: i64,
    pub snippet: String,
    pub is_seen: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalDraft {
    pub id: String,
    pub account_id: String,
    pub mode: String,
    pub to_text: String,
    pub cc_text: String,
    pub bcc_text: String,
    pub subject: String,
    pub body_html: String,
    pub body_plain: String,
    pub attachments: Vec<String>,
    pub quoted_html: Option<String>,
    pub quoted_plain: Option<String>,
    pub quoted_meta_json: Option<String>,
    pub in_reply_to: Option<String>,
    pub references_header: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone)]
pub struct NewMessageHeader {
    pub uid: u32,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references_json: String,
    pub subject: String,
    pub from_name: String,
    pub from_addr: String,
    pub reply_to: Option<String>,
    pub to_json: String,
    pub cc_json: String,
    pub date_ts: i64,
    pub is_seen: bool,
    pub is_flagged: bool,
    pub has_attachments: bool,
}

#[derive(Debug, Clone)]
pub struct NewAttachment {
    pub filename: String,
    pub content_type: String,
    pub content_id: Option<String>,
    pub size: i64,
    pub saved_path: String,
}

pub struct Database {
    path: PathBuf,
    conn: Mutex<Connection>,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, rusqlite::Error> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Self::init_schema(&conn)?;
        Ok(Self {
            path: path.to_path_buf(),
            conn: Mutex::new(conn),
        })
    }

    fn init_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS accounts (
                id TEXT PRIMARY KEY,
                email TEXT NOT NULL UNIQUE,
                display_name TEXT NOT NULL,
                provider_id TEXT NOT NULL DEFAULT 'custom',
                imap_host TEXT NOT NULL,
                imap_port INTEGER NOT NULL DEFAULT 993,
                smtp_host TEXT NOT NULL,
                smtp_port INTEGER NOT NULL DEFAULT 465,
                use_ssl INTEGER NOT NULL DEFAULT 1,
                created_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS folders (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                account_id TEXT NOT NULL,
                name TEXT NOT NULL,
                remote_name TEXT NOT NULL,
                role TEXT NOT NULL DEFAULT 'custom',
                uid_validity INTEGER NOT NULL DEFAULT 0,
                last_synced_uid INTEGER NOT NULL DEFAULT 0,
                unread_count INTEGER NOT NULL DEFAULT 0,
                UNIQUE(account_id, remote_name),
                FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS messages (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                account_id TEXT NOT NULL,
                folder_id INTEGER NOT NULL,
                uid INTEGER NOT NULL,
                message_id TEXT,
                in_reply_to TEXT,
                references_json TEXT,
                subject TEXT NOT NULL DEFAULT '',
                from_name TEXT NOT NULL DEFAULT '',
                from_addr TEXT NOT NULL DEFAULT '',
                to_json TEXT NOT NULL DEFAULT '[]',
                cc_json TEXT NOT NULL DEFAULT '[]',
                date_ts INTEGER NOT NULL DEFAULT 0,
                snippet TEXT NOT NULL DEFAULT '',
                is_seen INTEGER NOT NULL DEFAULT 0,
                is_flagged INTEGER NOT NULL DEFAULT 0,
                has_attachments INTEGER NOT NULL DEFAULT 0,
                body_fetched INTEGER NOT NULL DEFAULT 0,
                eml_path TEXT,
                UNIQUE(account_id, folder_id, uid),
                FOREIGN KEY(account_id) REFERENCES accounts(id) ON DELETE CASCADE,
                FOREIGN KEY(folder_id) REFERENCES folders(id) ON DELETE CASCADE
            );

            CREATE INDEX IF NOT EXISTS idx_messages_date ON messages(date_ts DESC);
            CREATE INDEX IF NOT EXISTS idx_messages_folder_date ON messages(folder_id, date_ts DESC);

            CREATE TABLE IF NOT EXISTS attachments (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                message_id INTEGER NOT NULL,
                part_id TEXT,
                filename TEXT NOT NULL,
                content_type TEXT NOT NULL DEFAULT 'application/octet-stream',
                content_id TEXT,
                size INTEGER NOT NULL DEFAULT 0,
                saved_path TEXT,
                is_downloaded INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(message_id) REFERENCES messages(id) ON DELETE CASCADE
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
                subject,
                from_name,
                from_addr,
                snippet,
                content='messages',
                content_rowid='id',
                tokenize='trigram'
            );

            CREATE TRIGGER IF NOT EXISTS messages_ai AFTER INSERT ON messages BEGIN
                INSERT INTO messages_fts(rowid, subject, from_name, from_addr, snippet)
                VALUES (new.id, new.subject, new.from_name, new.from_addr, new.snippet);
            END;

            CREATE TRIGGER IF NOT EXISTS messages_ad AFTER DELETE ON messages BEGIN
                INSERT INTO messages_fts(messages_fts, rowid, subject, from_name, from_addr, snippet)
                VALUES ('delete', old.id, old.subject, old.from_name, old.from_addr, old.snippet);
            END;

            CREATE TRIGGER IF NOT EXISTS messages_au AFTER UPDATE OF subject, from_name, from_addr, snippet ON messages BEGIN
                INSERT INTO messages_fts(messages_fts, rowid, subject, from_name, from_addr, snippet)
                VALUES ('delete', old.id, old.subject, old.from_name, old.from_addr, old.snippet);
                INSERT INTO messages_fts(rowid, subject, from_name, from_addr, snippet)
                VALUES (new.id, new.subject, new.from_name, new.from_addr, new.snippet);
            END;

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS local_drafts (
                id TEXT PRIMARY KEY,
                account_id TEXT NOT NULL,
                mode TEXT NOT NULL DEFAULT 'new',
                to_text TEXT NOT NULL DEFAULT '',
                cc_text TEXT NOT NULL DEFAULT '',
                bcc_text TEXT NOT NULL DEFAULT '',
                subject TEXT NOT NULL DEFAULT '',
                body_html TEXT NOT NULL DEFAULT '',
                body_plain TEXT NOT NULL DEFAULT '',
                attachments_json TEXT NOT NULL DEFAULT '[]',
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS message_translations (
                message_id INTEGER NOT NULL,
                engine_key TEXT NOT NULL,
                source_hash TEXT NOT NULL,
                translations_json TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (message_id, engine_key),
                FOREIGN KEY (message_id) REFERENCES messages(id) ON DELETE CASCADE
            );

            INSERT INTO messages_fts(messages_fts) VALUES('rebuild');
            ",
        )?;

        // 兼容老数据库：自动补齐 accounts.sort_order 与 accounts.auth_type
        let cols: Vec<String> = conn
            .prepare("PRAGMA table_info(accounts)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(Result::ok)
            .collect();
        if !cols.iter().any(|c| c == "sort_order") {
            conn.execute(
                "ALTER TABLE accounts ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if !cols.iter().any(|c| c == "auth_type") {
            conn.execute(
                "ALTER TABLE accounts ADD COLUMN auth_type TEXT NOT NULL DEFAULT 'password'",
                [],
            )?;
        }

        // 兼容老数据库：补齐 messages.reply_to 列
        let msg_cols: Vec<String> = conn
            .prepare("PRAGMA table_info(messages)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(Result::ok)
            .collect();
        if !msg_cols.iter().any(|c| c == "reply_to") {
            conn.execute("ALTER TABLE messages ADD COLUMN reply_to TEXT", [])?;
        }

        // 兼容老数据库：补齐 local_drafts 的引用正文与线程关联列
        let draft_cols: Vec<String> = conn
            .prepare("PRAGMA table_info(local_drafts)")?
            .query_map([], |row| row.get::<_, String>(1))?
            .filter_map(Result::ok)
            .collect();
        for (col, ddl) in [
            ("quoted_html", "ALTER TABLE local_drafts ADD COLUMN quoted_html TEXT"),
            ("quoted_plain", "ALTER TABLE local_drafts ADD COLUMN quoted_plain TEXT"),
            ("quoted_meta_json", "ALTER TABLE local_drafts ADD COLUMN quoted_meta_json TEXT"),
            ("in_reply_to", "ALTER TABLE local_drafts ADD COLUMN in_reply_to TEXT"),
            ("references_header", "ALTER TABLE local_drafts ADD COLUMN references_header TEXT"),
        ] {
            if !draft_cols.iter().any(|c| c == col) {
                conn.execute(ddl, [])?;
            }
        }

        // 兼容老数据库：修正历史将「广告邮件」误归为「垃圾邮件」导致的侧栏重复标签
        if let Ok(mut stmt) = conn.prepare(
            "SELECT id, remote_name FROM folders WHERE role = 'junk' AND name = '垃圾邮件'",
        ) {
            let candidates: Vec<(i64, String)> = stmt
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                .ok()
                .map(|iter| iter.filter_map(Result::ok).collect())
                .unwrap_or_default();
            drop(stmt);
            for (fid, remote) in candidates {
                let decoded = crate::core::imap::decode_imap_utf7(&remote);
                let leaf = decoded.rsplit(['/', '.']).next().unwrap_or(&decoded).trim();
                if leaf == "广告邮件" {
                    let _ = conn.execute(
                        "UPDATE folders SET name = '广告邮件', role = 'custom' WHERE id = ?1",
                        params![fid],
                    );
                }
            }
        }

        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn db_path(&self) -> String {
        self.path.to_string_lossy().into_owned()
    }

    pub fn account_count(&self) -> Result<i64, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.query_row("SELECT COUNT(*) FROM accounts", [], |row| row.get(0))
    }

    pub fn insert_account(&self, account: &Account) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let next_order: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM accounts",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);
        conn.execute(
            "INSERT INTO accounts (id, email, display_name, provider_id, auth_type, imap_host, imap_port, smtp_host, smtp_port, use_ssl, sort_order, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                account.id,
                account.email,
                account.display_name,
                account.provider_id,
                account.auth_type,
                account.imap_host,
                account.imap_port,
                account.smtp_host,
                account.smtp_port,
                if account.use_ssl { 1 } else { 0 },
                next_order,
                account.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn list_accounts(&self) -> Result<Vec<Account>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let mut stmt = conn.prepare(
            "SELECT id, email, display_name, provider_id, auth_type, imap_host, imap_port, smtp_host, smtp_port, use_ssl, sort_order, created_at
             FROM accounts ORDER BY sort_order ASC, created_at ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Account {
                id: row.get(0)?,
                email: row.get(1)?,
                display_name: row.get(2)?,
                provider_id: row.get(3)?,
                auth_type: row.get(4)?,
                imap_host: row.get(5)?,
                imap_port: row.get::<_, i64>(6)? as u16,
                smtp_host: row.get(7)?,
                smtp_port: row.get::<_, i64>(8)? as u16,
                use_ssl: row.get::<_, i64>(9)? != 0,
                sort_order: row.get(10)?,
                created_at: row.get(11)?,
            })
        })?;
        rows.collect()
    }

    pub fn get_account(&self, account_id: &str) -> Result<Option<Account>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.query_row(
            "SELECT id, email, display_name, provider_id, auth_type, imap_host, imap_port, smtp_host, smtp_port, use_ssl, sort_order, created_at
             FROM accounts WHERE id = ?1",
            params![account_id],
            |row| {
                Ok(Account {
                    id: row.get(0)?,
                    email: row.get(1)?,
                    display_name: row.get(2)?,
                    provider_id: row.get(3)?,
                    auth_type: row.get(4)?,
                    imap_host: row.get(5)?,
                    imap_port: row.get::<_, i64>(6)? as u16,
                    smtp_host: row.get(7)?,
                    smtp_port: row.get::<_, i64>(8)? as u16,
                    use_ssl: row.get::<_, i64>(9)? != 0,
                    sort_order: row.get(10)?,
                    created_at: row.get(11)?,
                })
            },
        )
        .optional()
    }

    pub fn rename_account(
        &self,
        account_id: &str,
        display_name: &str,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.execute(
            "UPDATE accounts SET display_name = ?1 WHERE id = ?2",
            params![display_name, account_id],
        )?;
        Ok(())
    }

    pub fn update_account(
        &self,
        account_id: &str,
        display_name: &str,
        imap_host: &str,
        imap_port: u16,
        smtp_host: &str,
        smtp_port: u16,
        use_ssl: bool,
    ) -> Result<(), rusqlite::Error> {
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;
        let changed: bool = tx.query_row(
            "SELECT imap_host <> ?1 OR imap_port <> ?2 FROM accounts WHERE id = ?3",
            params![imap_host, imap_port, account_id],
            |row| row.get(0),
        )?;
        if changed {
            Self::reset_sync_in(&tx, account_id)?;
        }
        tx.execute(
            "UPDATE accounts
             SET display_name = ?1, imap_host = ?2, imap_port = ?3, smtp_host = ?4, smtp_port = ?5, use_ssl = ?6
             WHERE id = ?7",
            params![
                display_name,
                imap_host,
                imap_port,
                smtp_host,
                smtp_port,
                if use_ssl { 1 } else { 0 },
                account_id
            ],
        )?;
        tx.commit()
    }

    pub fn reorder_accounts(&self, account_ids: &[String]) -> Result<(), rusqlite::Error> {
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;
        {
            let mut stmt =
                tx.prepare("UPDATE accounts SET sort_order = ?1 WHERE id = ?2")?;
            for (idx, aid) in account_ids.iter().enumerate() {
                stmt.execute(params![idx as i64, aid])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_account(&self, account_id: &str) -> Result<usize, rusqlite::Error> {
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM local_drafts WHERE account_id = ?1",
            params![account_id],
        )?;
        let deleted = tx.execute("DELETE FROM accounts WHERE id = ?1", params![account_id])?;
        tx.commit()?;
        Ok(deleted)
    }

    #[cfg(test)]
    pub fn reset_account_sync_state(&self, account_id: &str) -> Result<(), rusqlite::Error> {
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;
        Self::reset_sync_in(&tx, account_id)?;
        tx.commit()
    }

    // 配置与同步代次在同一事务内切换，避免在新服务器上复用旧 UID。
    fn reset_sync_in(
        tx: &rusqlite::Transaction<'_>,
        account_id: &str,
    ) -> Result<(), rusqlite::Error> {
        tx.execute(
            "DELETE FROM messages WHERE account_id = ?1",
            params![account_id],
        )?;
        tx.execute(
            "UPDATE folders SET uid_validity = 0, last_synced_uid = 0, unread_count = 0 WHERE account_id = ?1",
            params![account_id],
        )?;
        Ok(())
    }

    pub fn upsert_folder(
        &self,
        account_id: &str,
        name: &str,
        remote_name: &str,
        role: &str,
    ) -> Result<Folder, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.execute(
            "INSERT INTO folders (account_id, name, remote_name, role)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(account_id, remote_name) DO UPDATE SET name = excluded.name, role = excluded.role",
            params![account_id, name, remote_name, role],
        )?;
        conn.query_row(
            "SELECT id, account_id, name, remote_name, role, uid_validity, last_synced_uid, unread_count
             FROM folders WHERE account_id = ?1 AND remote_name = ?2",
            params![account_id, remote_name],
            |row| {
                Ok(Folder {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    name: row.get(2)?,
                    remote_name: row.get(3)?,
                    role: row.get(4)?,
                    uid_validity: row.get::<_, i64>(5)? as u32,
                    last_synced_uid: row.get::<_, i64>(6)? as u32,
                    unread_count: row.get(7)?,
                })
            },
        )
    }

    pub fn list_folders(&self, account_id: Option<&str>) -> Result<Vec<Folder>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let query = if account_id.is_some() {
            "SELECT id, account_id, name, remote_name, role, uid_validity, last_synced_uid, unread_count
             FROM folders WHERE account_id = ?1
             ORDER BY CASE role WHEN 'inbox' THEN 0 WHEN 'sent' THEN 1 WHEN 'drafts' THEN 2 WHEN 'trash' THEN 3 WHEN 'junk' THEN 4 ELSE 5 END, name ASC"
        } else {
            "SELECT id, account_id, name, remote_name, role, uid_validity, last_synced_uid, unread_count
             FROM folders
             ORDER BY account_id, CASE role WHEN 'inbox' THEN 0 WHEN 'sent' THEN 1 WHEN 'drafts' THEN 2 WHEN 'trash' THEN 3 WHEN 'junk' THEN 4 ELSE 5 END, name ASC"
        };
        let mut stmt = conn.prepare(query)?;
        let map_row = |row: &rusqlite::Row<'_>| {
            Ok(Folder {
                id: row.get(0)?,
                account_id: row.get(1)?,
                name: row.get(2)?,
                remote_name: row.get(3)?,
                role: row.get(4)?,
                uid_validity: row.get::<_, i64>(5)? as u32,
                last_synced_uid: row.get::<_, i64>(6)? as u32,
                unread_count: row.get(7)?,
            })
        };
        let rows = if let Some(aid) = account_id {
            stmt.query_map(params![aid], map_row)?
                .collect::<Result<Vec<_>, _>>()?
        } else {
            stmt.query_map([], map_row)?
                .collect::<Result<Vec<_>, _>>()?
        };
        Ok(rows)
    }

    pub fn get_folder(&self, folder_id: i64) -> Result<Option<Folder>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.query_row(
            "SELECT id, account_id, name, remote_name, role, uid_validity, last_synced_uid, unread_count
             FROM folders WHERE id = ?1",
            params![folder_id],
            |row| {
                Ok(Folder {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    name: row.get(2)?,
                    remote_name: row.get(3)?,
                    role: row.get(4)?,
                    uid_validity: row.get::<_, i64>(5)? as u32,
                    last_synced_uid: row.get::<_, i64>(6)? as u32,
                    unread_count: row.get(7)?,
                })
            },
        )
        .optional()
    }

    /// 事务提交增量同步到的邮件头并更新文件夹游标与未读数；
    /// 事务内校验出发时的 (expected_uid_validity, expected_last_uid)，防止迟到的并发同步倒退代次或游标。
    pub fn commit_synced_headers(
        &self,
        account_id: &str,
        folder_id: i64,
        expected_uid_validity: u32,
        expected_last_uid: u32,
        uid_validity: u32,
        reset_folder: bool,
        new_last_uid: u32,
        headers: &[NewMessageHeader],
    ) -> Result<usize, rusqlite::Error> {
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;

        let current_state: Option<(u32, u32)> = tx
            .query_row(
                "SELECT uid_validity, last_synced_uid FROM folders WHERE id = ?1",
                params![folder_id],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)? as u32,
                        row.get::<_, i64>(1)? as u32,
                    ))
                },
            )
            .optional()?;
        let Some((cur_uv, cur_last)) = current_state else {
            return Ok(0);
        };
        if cur_uv != expected_uid_validity || cur_last != expected_last_uid {
            // 文件夹在本次网络同步期间已被更新的请求推进或重置，丢弃过期结果防止代次/游标倒退
            return Ok(0);
        }

        if reset_folder {
            tx.execute(
                "DELETE FROM messages WHERE folder_id = ?1",
                params![folder_id],
            )?;
        }

        let mut inserted = 0usize;
        {
            let mut insert_stmt = tx.prepare(
                "INSERT OR IGNORE INTO messages (
                    account_id, folder_id, uid, message_id, in_reply_to, references_json,
                    subject, from_name, from_addr, reply_to, to_json, cc_json, date_ts,
                    is_seen, is_flagged, has_attachments
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            )?;
            let mut update_stmt = tx.prepare(
                "UPDATE messages
                 SET is_seen = ?1, is_flagged = ?2, reply_to = COALESCE(NULLIF(reply_to, ''), ?3)
                 WHERE account_id = ?4 AND folder_id = ?5 AND uid = ?6",
            )?;

            for h in headers {
                let changed = insert_stmt.execute(params![
                    account_id,
                    folder_id,
                    h.uid as i64,
                    h.message_id,
                    h.in_reply_to,
                    h.references_json,
                    h.subject,
                    h.from_name,
                    h.from_addr,
                    h.reply_to,
                    h.to_json,
                    h.cc_json,
                    h.date_ts,
                    if h.is_seen { 1 } else { 0 },
                    if h.is_flagged { 1 } else { 0 },
                    if h.has_attachments { 1 } else { 0 },
                ])?;
                if changed > 0 {
                    inserted += 1;
                } else {
                    // 已存在的邮件只同步标志位并补全缺失的 reply_to，绝不计入新邮件数量
                    let _ = update_stmt.execute(params![
                        if h.is_seen { 1 } else { 0 },
                        if h.is_flagged { 1 } else { 0 },
                        h.reply_to,
                        account_id,
                        folder_id,
                        h.uid as i64,
                    ]);
                }
            }
        }

        let unread_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM messages WHERE folder_id = ?1 AND is_seen = 0",
            params![folder_id],
            |row| row.get(0),
        )?;

        tx.execute(
            "UPDATE folders SET uid_validity = ?1, last_synced_uid = ?2, unread_count = ?3 WHERE id = ?4",
            params![uid_validity as i64, new_last_uid as i64, unread_count, folder_id],
        )?;

        tx.commit()?;
        Ok(inserted)
    }

    pub fn list_messages(
        &self,
        scope: &str,
        account_id: Option<&str>,
        folder_id: Option<i64>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<MessageSummary>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let map_row = |row: &rusqlite::Row<'_>| {
            Ok(MessageSummary {
                id: row.get(0)?,
                account_id: row.get(1)?,
                account_email: row.get(2)?,
                folder_id: row.get(3)?,
                uid: row.get::<_, i64>(4)? as u32,
                subject: row.get(5)?,
                from_name: row.get(6)?,
                from_addr: row.get(7)?,
                date_ts: row.get(8)?,
                snippet: row.get(9)?,
                is_seen: row.get::<_, i64>(10)? != 0,
                is_flagged: row.get::<_, i64>(11)? != 0,
                has_attachments: row.get::<_, i64>(12)? != 0,
                body_fetched: row.get::<_, i64>(13)? != 0,
            })
        };

        let base_select = "
            SELECT m.id, m.account_id, a.email, m.folder_id, m.uid,
                   m.subject, m.from_name, m.from_addr, m.date_ts, m.snippet,
                   m.is_seen, m.is_flagged, m.has_attachments, m.body_fetched
            FROM messages m
            JOIN accounts a ON a.id = m.account_id
            JOIN folders f ON f.id = m.folder_id
        ";

        match scope {
            "all_inboxes" => {
                let sql = format!(
                    "{base_select} WHERE f.role = 'inbox' ORDER BY m.date_ts DESC, m.uid DESC LIMIT ?1 OFFSET ?2"
                );
                let mut stmt = conn.prepare(&sql)?;
                let rows = stmt
                    .query_map(params![limit, offset], map_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(rows)
            }
            "flagged" => {
                let sql = format!(
                    "{base_select} WHERE m.is_flagged = 1 ORDER BY m.date_ts DESC, m.uid DESC LIMIT ?1 OFFSET ?2"
                );
                let mut stmt = conn.prepare(&sql)?;
                let rows = stmt
                    .query_map(params![limit, offset], map_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(rows)
            }
            "folder" => {
                let fid = folder_id.unwrap_or(0);
                let sql = format!(
                    "{base_select} WHERE m.folder_id = ?1 ORDER BY m.date_ts DESC, m.uid DESC LIMIT ?2 OFFSET ?3"
                );
                let mut stmt = conn.prepare(&sql)?;
                let rows = stmt
                    .query_map(params![fid, limit, offset], map_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(rows)
            }
            "account_inbox" => {
                let aid = account_id.unwrap_or("");
                let sql = format!(
                    "{base_select} WHERE m.account_id = ?1 AND f.role = 'inbox' ORDER BY m.date_ts DESC, m.uid DESC LIMIT ?2 OFFSET ?3"
                );
                let mut stmt = conn.prepare(&sql)?;
                let rows = stmt
                    .query_map(params![aid, limit, offset], map_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(rows)
            }
            _ => Ok(vec![]),
        }
    }

    pub fn get_message_meta(
        &self,
        message_id: i64,
    ) -> Result<
        Option<(
            String,
            i64,
            u32,
            Option<String>,
            String,
            String,
            String,
            Option<String>,
            String,
            String,
            i64,
            bool,
            bool,
            bool,
            Option<String>,
        )>,
        rusqlite::Error,
    > {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.query_row(
            "SELECT account_id, folder_id, uid, message_id, subject, from_name, from_addr,
                    reply_to, to_json, cc_json, date_ts, is_seen, is_flagged, body_fetched, eml_path
             FROM messages WHERE id = ?1",
            params![message_id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get::<_, i64>(2)? as u32,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                    row.get(10)?,
                    row.get::<_, i64>(11)? != 0,
                    row.get::<_, i64>(12)? != 0,
                    row.get::<_, i64>(13)? != 0,
                    row.get(14)?,
                ))
            },
        )
        .optional()
    }

    /// 获取某文件夹本地最早与最晚 UID（用于刷新标志与向前加载历史邮件）
    pub fn get_folder_uid_bounds(
        &self,
        folder_id: i64,
    ) -> Result<Option<(u32, u32, i64)>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.query_row(
            "SELECT MIN(uid), MAX(uid), COUNT(*) FROM messages WHERE folder_id = ?1",
            params![folder_id],
            |row| {
                let min_uid: Option<i64> = row.get(0)?;
                let max_uid: Option<i64> = row.get(1)?;
                let count: i64 = row.get(2)?;
                Ok(match (min_uid, max_uid) {
                    (Some(a), Some(b)) => Some((a as u32, b as u32, count)),
                    _ => None,
                })
            },
        )
    }

    /// 批量同步远端最新已读/星标标志，并对账清理在 [range_min, range_max] 区间内已被远端删除/移走的邮件
    pub fn sync_remote_flags(
        &self,
        folder_id: i64,
        range_min: u32,
        range_max: u32,
        flags: &[(u32, bool, bool)],
    ) -> Result<usize, rusqlite::Error> {
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;

        let mut alive_uids = std::collections::HashSet::with_capacity(flags.len());
        {
            let mut stmt = tx.prepare(
                "UPDATE messages SET is_seen = ?1, is_flagged = ?2 WHERE folder_id = ?3 AND uid = ?4",
            )?;
            for &(uid, is_seen, is_flagged) in flags {
                alive_uids.insert(uid);
                stmt.execute(params![
                    if is_seen { 1 } else { 0 },
                    if is_flagged { 1 } else { 0 },
                    folder_id,
                    uid as i64,
                ])?;
            }
        }

        // 找出本地落在该同步区间但服务端已不存在的 UID，执行对账清理
        let mut removed = 0usize;
        if range_min <= range_max && range_max > 0 {
            let local_rows: Vec<(i64, u32)> = {
                let mut stmt = tx.prepare(
                    "SELECT id, uid FROM messages WHERE folder_id = ?1 AND uid BETWEEN ?2 AND ?3",
                )?;
                let mapped = stmt
                    .query_map(params![folder_id, range_min as i64, range_max as i64], |row| {
                        Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)? as u32))
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                mapped
            };

            let mut del_stmt = tx.prepare("DELETE FROM messages WHERE id = ?1")?;
            for (msg_id, uid) in local_rows {
                if !alive_uids.contains(&uid) {
                    removed += del_stmt.execute(params![msg_id])?;
                }
            }
        }

        let unread_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM messages WHERE folder_id = ?1 AND is_seen = 0",
            params![folder_id],
            |row| row.get(0),
        )?;
        tx.execute(
            "UPDATE folders SET unread_count = ?1 WHERE id = ?2",
            params![unread_count, folder_id],
        )?;
        tx.commit()?;
        Ok(removed)
    }

    /// 插入历史更早邮件头（不倒退 last_synced_uid 游标，并在事务内校验 UIDVALIDITY 代次）
    pub fn insert_older_headers(
        &self,
        account_id: &str,
        folder_id: i64,
        expected_uid_validity: u32,
        headers: &[NewMessageHeader],
    ) -> Result<usize, rusqlite::Error> {
        if headers.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;

        // 事务内校验当前文件夹代次，防止邮箱重建或账号重置后将旧代次历史邮件头写进新代次
        let current_uid_validity: Option<u32> = tx
            .query_row(
                "SELECT uid_validity FROM folders WHERE id = ?1",
                params![folder_id],
                |row| Ok(row.get::<_, i64>(0)? as u32),
            )
            .optional()?;
        let Some(current_uv) = current_uid_validity else {
            tx.commit()?;
            return Ok(0);
        };
        if expected_uid_validity != 0 && current_uv != expected_uid_validity {
            tx.commit()?;
            return Ok(0);
        }

        let mut inserted = 0usize;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO messages (
                    account_id, folder_id, uid, message_id, in_reply_to, references_json,
                    subject, from_name, from_addr, reply_to, to_json, cc_json, date_ts,
                    is_seen, is_flagged, has_attachments
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            )?;
            for h in headers {
                let changed = stmt.execute(params![
                    account_id,
                    folder_id,
                    h.uid as i64,
                    h.message_id,
                    h.in_reply_to,
                    h.references_json,
                    h.subject,
                    h.from_name,
                    h.from_addr,
                    h.reply_to,
                    h.to_json,
                    h.cc_json,
                    h.date_ts,
                    if h.is_seen { 1 } else { 0 },
                    if h.is_flagged { 1 } else { 0 },
                    if h.has_attachments { 1 } else { 0 },
                ])?;
                if changed > 0 {
                    inserted += 1;
                }
            }
        }
        let unread_count: i64 = tx.query_row(
            "SELECT COUNT(*) FROM messages WHERE folder_id = ?1 AND is_seen = 0",
            params![folder_id],
            |row| row.get(0),
        )?;
        tx.execute(
            "UPDATE folders SET unread_count = ?1 WHERE id = ?2",
            params![unread_count, folder_id],
        )?;
        tx.commit()?;
        Ok(inserted)
    }

    pub fn update_message_body_cache(
        &self,
        message_id: i64,
        eml_path: &str,
        snippet: &str,
        attachments: &[NewAttachment],
    ) -> Result<(), rusqlite::Error> {
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;

        tx.execute(
            "UPDATE messages
             SET body_fetched = 1, eml_path = ?1, snippet = ?2, has_attachments = ?3
             WHERE id = ?4",
            params![
                eml_path,
                snippet,
                if attachments.is_empty() { 0 } else { 1 },
                message_id
            ],
        )?;

        tx.execute(
            "DELETE FROM attachments WHERE message_id = ?1",
            params![message_id],
        )?;

        {
            let mut stmt = tx.prepare(
                "INSERT INTO attachments (message_id, filename, content_type, content_id, size, saved_path, is_downloaded)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)",
            )?;
            for att in attachments {
                stmt.execute(params![
                    message_id,
                    att.filename,
                    att.content_type,
                    att.content_id,
                    att.size,
                    att.saved_path,
                ])?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    pub fn update_message_snippet(
        &self,
        message_id: i64,
        snippet: &str,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.execute(
            "UPDATE messages SET snippet = ?1 WHERE id = ?2",
            params![snippet, message_id],
        )?;
        Ok(())
    }

    pub fn list_attachments(
        &self,
        message_id: i64,
    ) -> Result<Vec<AttachmentRecord>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let mut stmt = conn.prepare(
            "SELECT id, message_id, part_id, filename, content_type, content_id, size, saved_path, is_downloaded
             FROM attachments WHERE message_id = ?1 ORDER BY id ASC",
        )?;
        let rows = stmt.query_map(params![message_id], |row| {
            Ok(AttachmentRecord {
                id: row.get(0)?,
                message_id: row.get(1)?,
                part_id: row.get(2)?,
                filename: row.get(3)?,
                content_type: row.get(4)?,
                content_id: row.get(5)?,
                size: row.get(6)?,
                saved_path: row.get(7)?,
                is_downloaded: row.get::<_, i64>(8)? != 0,
            })
        })?;
        rows.collect()
    }

    pub fn set_message_seen(&self, message_id: i64, is_seen: bool) -> Result<(), rusqlite::Error> {
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;
        let folder_id: Option<i64> = tx
            .query_row(
                "SELECT folder_id FROM messages WHERE id = ?1",
                params![message_id],
                |row| row.get(0),
            )
            .optional()?;
        tx.execute(
            "UPDATE messages SET is_seen = ?1 WHERE id = ?2",
            params![if is_seen { 1 } else { 0 }, message_id],
        )?;
        if let Some(fid) = folder_id {
            let unread: i64 = tx.query_row(
                "SELECT COUNT(*) FROM messages WHERE folder_id = ?1 AND is_seen = 0",
                params![fid],
                |row| row.get(0),
            )?;
            tx.execute(
                "UPDATE folders SET unread_count = ?1 WHERE id = ?2",
                params![unread, fid],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_message_flagged(
        &self,
        message_id: i64,
        is_flagged: bool,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.execute(
            "UPDATE messages SET is_flagged = ?1 WHERE id = ?2",
            params![if is_flagged { 1 } else { 0 }, message_id],
        )?;
        Ok(())
    }

    pub fn delete_message_local(&self, message_id: i64) -> Result<Option<String>, rusqlite::Error> {
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;
        let row: Option<(i64, Option<String>)> = tx
            .query_row(
                "SELECT folder_id, eml_path FROM messages WHERE id = ?1",
                params![message_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;

        tx.execute("DELETE FROM messages WHERE id = ?1", params![message_id])?;

        if let Some((fid, eml_path)) = row {
            let unread: i64 = tx.query_row(
                "SELECT COUNT(*) FROM messages WHERE folder_id = ?1 AND is_seen = 0",
                params![fid],
                |r| r.get(0),
            )?;
            tx.execute(
                "UPDATE folders SET unread_count = ?1 WHERE id = ?2",
                params![unread, fid],
            )?;
            tx.commit()?;
            return Ok(eml_path);
        }

        tx.commit()?;
        Ok(None)
    }

    pub fn find_folder_by_role(
        &self,
        account_id: &str,
        role: &str,
    ) -> Result<Option<Folder>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.query_row(
            "SELECT id, account_id, name, remote_name, role, uid_validity, last_synced_uid, unread_count
             FROM folders WHERE account_id = ?1 AND role = ?2 LIMIT 1",
            params![account_id, role],
            |row| {
                Ok(Folder {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    name: row.get(2)?,
                    remote_name: row.get(3)?,
                    role: row.get(4)?,
                    uid_validity: row.get::<_, i64>(5)? as u32,
                    last_synced_uid: row.get::<_, i64>(6)? as u32,
                    unread_count: row.get(7)?,
                })
            },
        )
        .optional()
    }

    pub fn get_attachment(
        &self,
        attachment_id: i64,
    ) -> Result<Option<AttachmentRecord>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.query_row(
            "SELECT id, message_id, part_id, filename, content_type, content_id, size, saved_path, is_downloaded
             FROM attachments WHERE id = ?1",
            params![attachment_id],
            |row| {
                Ok(AttachmentRecord {
                    id: row.get(0)?,
                    message_id: row.get(1)?,
                    part_id: row.get(2)?,
                    filename: row.get(3)?,
                    content_type: row.get(4)?,
                    content_id: row.get(5)?,
                    size: row.get(6)?,
                    saved_path: row.get(7)?,
                    is_downloaded: row.get::<_, i64>(8)? != 0,
                })
            },
        )
        .optional()
    }

    /// 中英文全文搜索：>= 3 字符走 FTS5 trigram 索引，< 3 字符自动回退 LIKE 保证“发票/账单”等双字词可搜
    pub fn search_messages(
        &self,
        query: &str,
        account_id: Option<&str>,
        limit: i64,
    ) -> Result<Vec<MessageSummary>, rusqlite::Error> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(vec![]);
        }

        let conn = self.conn.lock().expect("数据库锁异常");
        let map_row = |row: &rusqlite::Row<'_>| {
            Ok(MessageSummary {
                id: row.get(0)?,
                account_id: row.get(1)?,
                account_email: row.get(2)?,
                folder_id: row.get(3)?,
                uid: row.get::<_, i64>(4)? as u32,
                subject: row.get(5)?,
                from_name: row.get(6)?,
                from_addr: row.get(7)?,
                date_ts: row.get(8)?,
                snippet: row.get(9)?,
                is_seen: row.get::<_, i64>(10)? != 0,
                is_flagged: row.get::<_, i64>(11)? != 0,
                has_attachments: row.get::<_, i64>(12)? != 0,
                body_fetched: row.get::<_, i64>(13)? != 0,
            })
        };

        let has_like_special = trimmed.contains('%') || trimmed.contains('_');
        let use_fts = trimmed.chars().count() >= 3 && !trimmed.contains('"') && !has_like_special;

        if use_fts {
            let fts_query = format!("\"{}\"", trimmed.replace('"', "\"\""));
            if let Some(aid) = account_id {
                let mut stmt = conn.prepare(
                    "SELECT m.id, m.account_id, a.email, m.folder_id, m.uid,
                            m.subject, m.from_name, m.from_addr, m.date_ts, m.snippet,
                            m.is_seen, m.is_flagged, m.has_attachments, m.body_fetched
                     FROM messages_fts fts
                     JOIN messages m ON m.id = fts.rowid
                     JOIN accounts a ON a.id = m.account_id
                     WHERE messages_fts MATCH ?1 AND m.account_id = ?2
                     ORDER BY m.date_ts DESC
                     LIMIT ?3",
                )?;
                let rows = stmt
                    .query_map(params![fts_query, aid, limit], map_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                return Ok(rows);
            } else {
                let mut stmt = conn.prepare(
                    "SELECT m.id, m.account_id, a.email, m.folder_id, m.uid,
                            m.subject, m.from_name, m.from_addr, m.date_ts, m.snippet,
                            m.is_seen, m.is_flagged, m.has_attachments, m.body_fetched
                     FROM messages_fts fts
                     JOIN messages m ON m.id = fts.rowid
                     JOIN accounts a ON a.id = m.account_id
                     WHERE messages_fts MATCH ?1
                     ORDER BY m.date_ts DESC
                     LIMIT ?2",
                )?;
                let rows = stmt
                    .query_map(params![fts_query, limit], map_row)?
                    .collect::<Result<Vec<_>, _>>()?;
                return Ok(rows);
            }
        }

        let escaped = trimmed
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let like_pat = format!("%{escaped}%");
        if let Some(aid) = account_id {
            let mut stmt = conn.prepare(
                "SELECT m.id, m.account_id, a.email, m.folder_id, m.uid,
                        m.subject, m.from_name, m.from_addr, m.date_ts, m.snippet,
                        m.is_seen, m.is_flagged, m.has_attachments, m.body_fetched
                 FROM messages m
                 JOIN accounts a ON a.id = m.account_id
                 WHERE m.account_id = ?1
                   AND (
                     m.subject LIKE ?2 ESCAPE '\\'
                     OR m.from_name LIKE ?2 ESCAPE '\\'
                     OR m.from_addr LIKE ?2 ESCAPE '\\'
                     OR m.snippet LIKE ?2 ESCAPE '\\'
                   )
                 ORDER BY m.date_ts DESC
                 LIMIT ?3",
            )?;
            let rows = stmt
                .query_map(params![aid, like_pat, limit], map_row)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        } else {
            let mut stmt = conn.prepare(
                "SELECT m.id, m.account_id, a.email, m.folder_id, m.uid,
                        m.subject, m.from_name, m.from_addr, m.date_ts, m.snippet,
                        m.is_seen, m.is_flagged, m.has_attachments, m.body_fetched
                 FROM messages m
                 JOIN accounts a ON a.id = m.account_id
                 WHERE m.subject LIKE ?1 ESCAPE '\\'
                    OR m.from_name LIKE ?1 ESCAPE '\\'
                    OR m.from_addr LIKE ?1 ESCAPE '\\'
                    OR m.snippet LIKE ?1 ESCAPE '\\'
                 ORDER BY m.date_ts DESC
                 LIMIT ?2",
            )?;
            let rows = stmt
                .query_map(params![like_pat, limit], map_row)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        }
    }

    /// 优先按完整引用链关联同账号邮件，再以规范化主题补充。仅在精确过滤后限制数量。
    pub fn list_thread_messages(
        &self,
        message_id: i64,
    ) -> Result<Vec<ThreadItem>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let seed: Option<(String, String)> = conn
            .query_row(
                "SELECT account_id, subject FROM messages WHERE id = ?1",
                [message_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((account_id, subject)) = seed else {
            return Ok(vec![]);
        };
        let subject = normalize_subject(&subject);
        let use_subject = !subject.is_empty() && subject != "(无主题)";
        let mut stmt=conn.prepare(
            "WITH seed AS (
                SELECT message_id, in_reply_to, references_json FROM messages WHERE id = ?1
             ), links(value) AS (
                SELECT message_id FROM seed WHERE message_id <> ''
                UNION SELECT in_reply_to FROM seed WHERE in_reply_to <> ''
                UNION SELECT j.value FROM seed, json_each(
                    CASE WHEN json_valid(seed.references_json) THEN seed.references_json ELSE '[]' END
                ) j WHERE j.value <> ''
             )
             SELECT id, subject, from_name, from_addr, date_ts, snippet, is_seen,
                (coalesce(message_id IN links, 0) OR coalesce(in_reply_to IN links, 0)
                    OR EXISTS (SELECT 1 FROM json_each(
                        CASE WHEN json_valid(m.references_json) THEN m.references_json ELSE '[]' END
                    ) j WHERE j.value IN links)) AS linked
             FROM messages m
             WHERE account_id = ?2 AND (id = ?1 OR linked OR (?3 AND instr(subject, ?4) > 0))
             ORDER BY (id = ?1) DESC, linked DESC, date_ts DESC, uid DESC"
        )?;
        let mut rows = stmt.query(params![message_id, account_id, use_subject, subject])?;
        let mut items = Vec::new();
        while let Some(row) = rows.next()? {
            let id = row.get(0)?;
            let title: String = row.get(1)?;
            if id != message_id && !row.get::<_, bool>(7)? && normalize_subject(&title) != subject {
                continue;
            }
            items.push(ThreadItem {
                id,
                subject: title,
                from_name: row.get(2)?,
                from_addr: row.get(3)?,
                date_ts: row.get(4)?,
                snippet: row.get(5)?,
                is_seen: row.get(6)?,
            });
            if items.len() == 50 {
                break;
            }
        }
        items.sort_by_key(|item| (item.date_ts, item.id));
        Ok(items)
    }

    pub fn get_message_references(
        &self,
        message_id: i64,
    ) -> Result<Vec<String>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let raw: Option<Option<String>> = conn
            .query_row(
                "SELECT references_json FROM messages WHERE id = ?1",
                params![message_id],
                |row| row.get(0),
            )
            .optional()?;
        let refs_json = raw.flatten().unwrap_or_default();
        Ok(serde_json::from_str(&refs_json).unwrap_or_default())
    }

    pub fn get_messages_rfc_ids(
        &self,
        message_ids: &[i64],
    ) -> Result<std::collections::HashMap<u32, String>, rusqlite::Error> {
        let mut map = std::collections::HashMap::new();
        if message_ids.is_empty() {
            return Ok(map);
        }
        let conn = self.conn.lock().expect("数据库锁异常");
        let mut stmt = conn.prepare("SELECT uid, message_id FROM messages WHERE id = ?1")?;
        for &id in message_ids {
            if let Some((uid, mid)) = stmt
                .query_row(params![id], |r| {
                    Ok((r.get::<_, i64>(0)? as u32, r.get::<_, Option<String>>(1)?))
                })
                .optional()?
            {
                if let Some(m) = mid.filter(|s| !s.trim().is_empty()) {
                    map.insert(uid, m);
                }
            }
        }
        Ok(map)
    }

    pub fn list_all_attachments(
        &self,
        limit: i64,
    ) -> Result<Vec<AttachmentListItem>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let mut stmt = conn.prepare(
            "SELECT att.id, att.message_id, att.filename, att.content_type, att.size, att.saved_path,
                    m.subject, m.from_name, m.date_ts, a.email
             FROM attachments att
             JOIN messages m ON m.id = att.message_id
             JOIN accounts a ON a.id = m.account_id
             ORDER BY m.date_ts DESC, att.id DESC
             LIMIT ?1",
        )?;
        let rows = stmt
            .query_map(params![limit], |row| {
                Ok(AttachmentListItem {
                    id: row.get(0)?,
                    message_id: row.get(1)?,
                    filename: row.get(2)?,
                    content_type: row.get(3)?,
                    size: row.get(4)?,
                    saved_path: row.get(5)?,
                    subject: row.get(6)?,
                    from_name: row.get(7)?,
                    date_ts: row.get(8)?,
                    account_email: row.get(9)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// 批量获取邮件的 (id, account_id, folder_id, uid)
    pub fn get_messages_meta(
        &self,
        message_ids: &[i64],
    ) -> Result<Vec<(i64, String, i64, u32)>, rusqlite::Error> {
        if message_ids.is_empty() {
            return Ok(vec![]);
        }
        let conn = self.conn.lock().expect("数据库锁异常");
        let mut stmt =
            conn.prepare("SELECT id, account_id, folder_id, uid FROM messages WHERE id = ?1")?;
        let mut out = Vec::with_capacity(message_ids.len());
        let mut seen = std::collections::HashSet::new();
        for &mid in message_ids {
            if !seen.insert(mid) {
                continue;
            }
            if let Some(row) = stmt
                .query_row(params![mid], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)? as u32,
                    ))
                })
                .optional()?
            {
                out.push(row);
            }
        }
        Ok(out)
    }

    /// 批量设置已读/未读状态并同步重算涉及文件夹的未读数
    pub fn set_messages_seen(
        &self,
        message_ids: &[i64],
        is_seen: bool,
    ) -> Result<(), rusqlite::Error> {
        if message_ids.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;
        let mut touched_folders = std::collections::HashSet::new();
        {
            let mut get_f = tx.prepare("SELECT folder_id FROM messages WHERE id = ?1")?;
            let mut upd = tx.prepare("UPDATE messages SET is_seen = ?1 WHERE id = ?2")?;
            let seen_val = if is_seen { 1 } else { 0 };
            for &mid in message_ids {
                if let Some(fid) = get_f
                    .query_row(params![mid], |r| r.get::<_, i64>(0))
                    .optional()?
                {
                    touched_folders.insert(fid);
                    upd.execute(params![seen_val, mid])?;
                }
            }
        }
        for fid in touched_folders {
            let unread: i64 = tx.query_row(
                "SELECT COUNT(*) FROM messages WHERE folder_id = ?1 AND is_seen = 0",
                params![fid],
                |r| r.get(0),
            )?;
            tx.execute(
                "UPDATE folders SET unread_count = ?1 WHERE id = ?2",
                params![unread, fid],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// 批量删除本地邮件记录并重算涉及文件夹的未读数
    pub fn delete_messages_local(&self, message_ids: &[i64]) -> Result<(), rusqlite::Error> {
        if message_ids.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;
        let mut touched_folders = std::collections::HashSet::new();
        {
            let mut get_f = tx.prepare("SELECT folder_id FROM messages WHERE id = ?1")?;
            let mut del = tx.prepare("DELETE FROM messages WHERE id = ?1")?;
            for &mid in message_ids {
                if let Some(fid) = get_f
                    .query_row(params![mid], |r| r.get::<_, i64>(0))
                    .optional()?
                {
                    touched_folders.insert(fid);
                    del.execute(params![mid])?;
                }
            }
        }
        for fid in touched_folders {
            let unread: i64 = tx.query_row(
                "SELECT COUNT(*) FROM messages WHERE folder_id = ?1 AND is_seen = 0",
                params![fid],
                |r| r.get(0),
            )?;
            tx.execute(
                "UPDATE folders SET unread_count = ?1 WHERE id = ?2",
                params![unread, fid],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// 查询当前视图下的所有未读邮件（用于“一键全部标为已读”）
    pub fn list_unread_for_scope(
        &self,
        scope: &str,
        account_id: Option<&str>,
        folder_id: Option<i64>,
    ) -> Result<Vec<(i64, String, i64, u32)>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let map_row = |r: &rusqlite::Row<'_>| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)? as u32,
            ))
        };
        match scope {
            "unified_inbox" => {
                let mut stmt = conn.prepare(
                    "SELECT m.id, m.account_id, m.folder_id, m.uid
                     FROM messages m JOIN folders f ON f.id = m.folder_id
                     WHERE f.role = 'inbox' AND m.is_seen = 0",
                )?;
                let rows = stmt.query_map([], map_row)?.collect::<Result<Vec<_>, _>>()?;
                Ok(rows)
            }
            "starred" => {
                let mut stmt = conn.prepare(
                    "SELECT id, account_id, folder_id, uid FROM messages WHERE is_flagged = 1 AND is_seen = 0",
                )?;
                let rows = stmt.query_map([], map_row)?.collect::<Result<Vec<_>, _>>()?;
                Ok(rows)
            }
            "folder" => {
                let fid = folder_id.unwrap_or(-1);
                let mut stmt = conn.prepare(
                    "SELECT id, account_id, folder_id, uid FROM messages WHERE folder_id = ?1 AND is_seen = 0",
                )?;
                let rows = stmt.query_map(params![fid], map_row)?.collect::<Result<Vec<_>, _>>()?;
                Ok(rows)
            }
            "account_inbox" => {
                let aid = account_id.unwrap_or("");
                let mut stmt = conn.prepare(
                    "SELECT m.id, m.account_id, m.folder_id, m.uid
                     FROM messages m JOIN folders f ON f.id = m.folder_id
                     WHERE m.account_id = ?1 AND f.role = 'inbox' AND m.is_seen = 0",
                )?;
                let rows = stmt.query_map(params![aid], map_row)?.collect::<Result<Vec<_>, _>>()?;
                Ok(rows)
            }
            _ => Ok(vec![]),
        }
    }

    pub fn save_draft(&self, draft: &LocalDraft) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let attachments_json =
            serde_json::to_string(&draft.attachments).unwrap_or_else(|_| "[]".to_string());
        conn.execute(
            "INSERT INTO local_drafts (
                id, account_id, mode, to_text, cc_text, bcc_text,
                subject, body_html, body_plain, attachments_json,
                quoted_html, quoted_plain, quoted_meta_json, in_reply_to, references_header,
                updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(id) DO UPDATE SET
                account_id = excluded.account_id,
                mode = excluded.mode,
                to_text = excluded.to_text,
                cc_text = excluded.cc_text,
                bcc_text = excluded.bcc_text,
                subject = excluded.subject,
                body_html = excluded.body_html,
                body_plain = excluded.body_plain,
                attachments_json = excluded.attachments_json,
                quoted_html = excluded.quoted_html,
                quoted_plain = excluded.quoted_plain,
                quoted_meta_json = excluded.quoted_meta_json,
                in_reply_to = excluded.in_reply_to,
                references_header = excluded.references_header,
                updated_at = excluded.updated_at",
            params![
                draft.id,
                draft.account_id,
                draft.mode,
                draft.to_text,
                draft.cc_text,
                draft.bcc_text,
                draft.subject,
                draft.body_html,
                draft.body_plain,
                attachments_json,
                draft.quoted_html,
                draft.quoted_plain,
                draft.quoted_meta_json,
                draft.in_reply_to,
                draft.references_header,
                draft.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn get_cached_translation(
        &self,
        message_id: i64,
        engine_key: &str,
        source_hash: &str,
    ) -> Result<Option<Vec<String>>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT source_hash, translations_json
                 FROM message_translations
                 WHERE message_id = ?1 AND engine_key = ?2",
                params![message_id, engine_key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((saved_hash, json_str)) = row else {
            return Ok(None);
        };
        if saved_hash != source_hash {
            return Ok(None);
        }
        Ok(serde_json::from_str::<Vec<String>>(&json_str).ok())
    }

    pub fn save_cached_translation(
        &self,
        message_id: i64,
        engine_key: &str,
        source_hash: &str,
        translations: &[String],
        updated_at: i64,
    ) -> Result<(), rusqlite::Error> {
        let json_str = serde_json::to_string(translations).unwrap_or_else(|_| "[]".to_string());
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.execute(
            "INSERT INTO message_translations (message_id, engine_key, source_hash, translations_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(message_id, engine_key) DO UPDATE SET
               source_hash = excluded.source_hash,
               translations_json = excluded.translations_json,
               updated_at = excluded.updated_at",
            params![message_id, engine_key, source_hash, json_str, updated_at],
        )?;
        Ok(())
    }

    pub fn list_drafts(&self) -> Result<Vec<LocalDraft>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let mut stmt = conn.prepare(
            "SELECT id, account_id, mode, to_text, cc_text, bcc_text,
                    subject, body_html, body_plain, attachments_json,
                    quoted_html, quoted_plain, quoted_meta_json, in_reply_to, references_header,
                    updated_at
             FROM local_drafts ORDER BY updated_at DESC",
        )?;
        let rows = stmt
            .query_map([], |row| {
                let att_json: String = row.get(9)?;
                let attachments: Vec<String> = serde_json::from_str(&att_json).map_err(|err| {
                    rusqlite::Error::FromSqlConversionFailure(
                        9,
                        rusqlite::types::Type::Text,
                        Box::new(err),
                    )
                })?;
                Ok(LocalDraft {
                    id: row.get(0)?,
                    account_id: row.get(1)?,
                    mode: row.get(2)?,
                    to_text: row.get(3)?,
                    cc_text: row.get(4)?,
                    bcc_text: row.get(5)?,
                    subject: row.get(6)?,
                    body_html: row.get(7)?,
                    body_plain: row.get(8)?,
                    attachments,
                    quoted_html: row.get(10)?,
                    quoted_plain: row.get(11)?,
                    quoted_meta_json: row.get(12)?,
                    in_reply_to: row.get(13)?,
                    references_header: row.get(14)?,
                    updated_at: row.get(15)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn delete_draft(&self, id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.execute("DELETE FROM local_drafts WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// 从本地历史邮件聚合高频联系人（用于写信自动补全）
    pub fn list_contacts(
        &self,
        query: &str,
        limit: i64,
    ) -> Result<Vec<ContactSuggestion>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let q = query.trim().to_lowercase();
        let pattern = format!("%{q}%");
        let mut stmt = conn.prepare(
            "SELECT
                COALESCE(NULLIF(MAX(from_name), ''), from_addr) AS display_name,
                LOWER(TRIM(from_addr)) AS email_norm,
                COUNT(*) AS cnt
             FROM messages
             WHERE TRIM(from_addr) != ''
               AND (?1 = '' OR LOWER(from_addr) LIKE ?2 OR LOWER(from_name) LIKE ?2)
             GROUP BY email_norm
             ORDER BY cnt DESC, MAX(date_ts) DESC
             LIMIT ?3",
        )?;
        let rows = stmt
            .query_map(params![q, pattern, limit], |row| {
                Ok(ContactSuggestion {
                    name: row.get(0)?,
                    email: row.get(1)?,
                    count: row.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// 根据 (folder_id, uid) 查询本地邮件主键 ID
    pub fn get_message_id_by_uid(
        &self,
        folder_id: i64,
        uid: u32,
    ) -> Result<Option<i64>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.query_row(
            "SELECT id FROM messages WHERE folder_id = ?1 AND uid = ?2",
            params![folder_id, uid as i64],
            |row| row.get(0),
        )
        .optional()
    }

    /// 清理本地正文与附件缓存记录（保留账号、文件夹与邮件列表索引）
    pub fn clear_body_cache_records(&self) -> Result<(), rusqlite::Error> {
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM attachments", [])?;
        tx.execute("UPDATE messages SET body_fetched = 0, eml_path = NULL", [])?;
        tx.commit()?;
        Ok(())
    }
}

fn normalize_subject(subject: &str) -> String {
    let mut s = subject.trim().to_string();
    loop {
        let lower = s.to_ascii_lowercase();
        let next = if lower.starts_with("re:") {
            s[3..].trim().to_string()
        } else if lower.starts_with("fwd:") {
            s[4..].trim().to_string()
        } else if lower.starts_with("fw:") {
            s[3..].trim().to_string()
        } else if let Some(rest) = s.strip_prefix("回复：").or_else(|| s.strip_prefix("回复:")) {
            rest.trim().to_string()
        } else if let Some(rest) = s.strip_prefix("转发：").or_else(|| s.strip_prefix("转发:")) {
            rest.trim().to_string()
        } else {
            break;
        };
        s = next;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_temp_db(tag: &str) -> Database {
        let mut p = std::env::temp_dir();
        p.push(format!("hubmail_test_{tag}_{}.db", uuid::Uuid::new_v4()));
        Database::open(&p).expect("open temp db")
    }

    fn make_account(id: &str) -> Account {
        Account {
            id: id.to_string(),
            email: format!("{id}@example.com"),
            display_name: "测试账号".to_string(),
            provider_id: "custom".to_string(),
            auth_type: "password".to_string(),
            imap_host: "imap.example.com".to_string(),
            imap_port: 993,
            smtp_host: "smtp.example.com".to_string(),
            smtp_port: 465,
            use_ssl: true,
            sort_order: 0,
            created_at: 1000,
        }
    }

    fn make_header(uid: u32) -> NewMessageHeader {
        NewMessageHeader {
            uid,
            message_id: Some(format!("<m{uid}@example.com>")),
            in_reply_to: None,
            references_json: "[]".to_string(),
            subject: format!("主题 {uid}"),
            from_name: "发件人".to_string(),
            from_addr: "sender@example.com".to_string(),
            reply_to: None,
            to_json: "[]".to_string(),
            cc_json: "[]".to_string(),
            date_ts: 1700000000 + uid as i64,
            is_seen: false,
            is_flagged: false,
            has_attachments: false,
        }
    }

    #[test]
    fn stale_sync_cannot_regress_uid_validity_or_cursor() {
        let db = open_temp_db("stale_sync");
        let acc = make_account("acc-stale");
        db.insert_account(&acc).unwrap();
        let folder = db.upsert_folder(&acc.id, "收件箱", "INBOX", "inbox").unwrap();

        // 较新的同步先完成：从 (0, 0) 推进到 (代次 2, 游标 9)
        let n1 = db
            .commit_synced_headers(&acc.id, folder.id, 0, 0, 2, false, 9, &[make_header(9)])
            .unwrap();
        assert_eq!(n1, 1);

        // 迟到的旧同步（出发时看到 0, 0）试图写回 (代次 1, 游标 4) -> 必须被拒绝
        let n2 = db
            .commit_synced_headers(&acc.id, folder.id, 0, 0, 1, false, 4, &[make_header(4)])
            .unwrap();
        assert_eq!(n2, 0);

        let updated = db.get_folder(folder.id).unwrap().unwrap();
        assert_eq!(updated.uid_validity, 2);
        assert_eq!(updated.last_synced_uid, 9);
        let bounds = db.get_folder_uid_bounds(folder.id).unwrap().unwrap();
        assert_eq!(bounds, (9, 9, 1));
    }

    #[test]
    fn delete_account_cleans_local_drafts() {
        let db = open_temp_db("del_drafts");
        let acc = make_account("acc-draft");
        db.insert_account(&acc).unwrap();
        db.save_draft(&LocalDraft {
            id: "d-1".to_string(),
            account_id: acc.id.clone(),
            mode: "reply".to_string(),
            to_text: "a@example.com".to_string(),
            cc_text: String::new(),
            bcc_text: "secret@example.com".to_string(),
            subject: "Re: 测试".to_string(),
            body_html: "<p>正文</p>".to_string(),
            body_plain: "正文".to_string(),
            attachments: vec![],
            quoted_html: Some("<p>原文</p>".to_string()),
            quoted_plain: Some("原文".to_string()),
            quoted_meta_json: None,
            in_reply_to: Some("<orig@example.com>".to_string()),
            references_header: Some("<orig@example.com>".to_string()),
            updated_at: 2000,
        })
        .unwrap();
        assert_eq!(db.list_drafts().unwrap().len(), 1);

        let deleted = db.delete_account(&acc.id).unwrap();
        assert_eq!(deleted, 1);
        assert_eq!(db.list_drafts().unwrap().len(), 0);
    }

    #[test]
    fn reset_account_sync_state_clears_cursor_and_messages() {
        let db = open_temp_db("reset_sync");
        let acc = make_account("acc-reset");
        db.insert_account(&acc).unwrap();
        let folder = db.upsert_folder(&acc.id, "收件箱", "INBOX", "inbox").unwrap();
        db.commit_synced_headers(&acc.id, folder.id, 0, 0, 7, false, 10, &[make_header(10)])
            .unwrap();

        db.reset_account_sync_state(&acc.id).unwrap();
        let f = db.get_folder(folder.id).unwrap().unwrap();
        assert_eq!(f.uid_validity, 0);
        assert_eq!(f.last_synced_uid, 0);
        assert!(db.get_folder_uid_bounds(folder.id).unwrap().is_none());
    }

    #[test]
    fn insert_older_headers_rejects_stale_uid_validity() {
        let db = open_temp_db("older_stale_uv");
        let acc = make_account("acc-older");
        db.insert_account(&acc).unwrap();
        let folder = db.upsert_folder(&acc.id, "收件箱", "INBOX", "inbox").unwrap();

        // 文件夹已推进至第 11 代，当前仅有 UID 20
        db.commit_synced_headers(&acc.id, folder.id, 0, 0, 11, false, 20, &[make_header(20)])
            .unwrap();

        // 迟到的第 10 代历史邮件头必须被事务拦截，不能写入新代次文件夹
        let stale_inserted = db
            .insert_older_headers(&acc.id, folder.id, 10, &[make_header(5)])
            .unwrap();
        assert_eq!(stale_inserted, 0);
        assert_eq!(db.get_folder_uid_bounds(folder.id).unwrap(), Some((20, 20, 1)));

        // 同代次（第 11 代）历史邮件头正常写入
        let valid_inserted = db
            .insert_older_headers(&acc.id, folder.id, 11, &[make_header(5)])
            .unwrap();
        assert_eq!(valid_inserted, 1);
        assert_eq!(db.get_folder_uid_bounds(folder.id).unwrap(), Some((5, 20, 2)));

        // 账号重置将 uid_validity 清零后，携带原代次 11 的旧历史回填必须被拦截
        db.reset_account_sync_state(&acc.id).unwrap();
        let after_reset = db
            .insert_older_headers(&acc.id, folder.id, 11, &[make_header(3)])
            .unwrap();
        assert_eq!(after_reset, 0);
        assert!(db.get_folder_uid_bounds(folder.id).unwrap().is_none());
    }

    #[test]
    fn thread_retains_ancestors_and_older_exact_match() {
        let db = Database::open(Path::new(":memory:")).unwrap();
        let acc = make_account("thread");
        db.insert_account(&acc).unwrap();
        let folder = db
            .upsert_folder(&acc.id, "Inbox", "INBOX", "inbox")
            .unwrap();
        let mut headers: Vec<_> = (1..=65)
            .map(|uid| {
                let mut h = make_header(uid);
                h.subject = format!("Invoice May extra {uid}");
                h.message_id = Some(format!("m{uid}"));
                h.date_ts = uid as i64;
                h
            })
            .collect();
        headers[0].subject = "Invoice May".into();
        headers[1].subject = "Re: Invoice May".into();
        headers[2].subject = "Another topic".into();
        headers[2].references_json = r#"["m1","missing"]"#.into();
        headers[2].in_reply_to = Some("missing".into());
        db.commit_synced_headers(&acc.id, folder.id, 0, 0, 1, false, 65, &headers)
            .unwrap();
        let key = |uid| db.get_message_id_by_uid(folder.id, uid).unwrap().unwrap();
        let ids = |uid| {
            db.list_thread_messages(key(uid))
                .unwrap()
                .into_iter()
                .map(|i| i.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(1), [key(1), key(2), key(3)]);
        assert_eq!(ids(3), [key(1), key(3)]);
    }

    #[test]
    fn search_messages_escapes_literal_percent_and_long_thread_includes_current() {
        let db = open_temp_db("search_thread");
        let acc = make_account("acc-st");
        db.insert_account(&acc).unwrap();
        let folder = db.upsert_folder(&acc.id, "收件箱", "INBOX", "inbox").unwrap();

        let mut headers = Vec::new();
        for uid in 1..=60u32 {
            let mut h = make_header(uid);
            h.subject = if uid == 60 {
                "Re: 长会话进度 100% 完成".to_string()
            } else {
                "Re: 长会话进度".to_string()
            };
            h.date_ts = 1000 + uid as i64;
            headers.push(h);
        }
        db.commit_synced_headers(&acc.id, folder.id, 0, 0, 5, false, 60, &headers)
            .unwrap();

        // 字面 "%" 只能匹配真正包含 "%" 的那 1 封，绝不能当作 SQL 通配符匹配全部 60 封
        let matched = db.search_messages("%", Some(&acc.id), 100).unwrap();
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].uid, 60);

        // 60 封长会话查询必须包含最新的第 60 封当前邮件，且按时间升序排列
        let list = db.list_messages("folder", Some(&acc.id), Some(folder.id), 10, 0).unwrap();
        let newest_id = list[0].id;
        let thread = db.list_thread_messages(newest_id).unwrap();
        assert!(thread.iter().any(|t| t.id == newest_id));
        assert!(thread.windows(2).all(|w| w[0].date_ts <= w[1].date_ts));
    }

    #[test]
    fn translation_cache_roundtrip_and_invalidates_on_hash_change() {
        let db = open_temp_db("trans_cache");
        let acc = make_account("acc-tr");
        db.insert_account(&acc).unwrap();
        let folder = db.upsert_folder(&acc.id, "收件箱", "INBOX", "inbox").unwrap();
        db.commit_synced_headers(&acc.id, folder.id, 0, 0, 1, false, 1, &[make_header(1)])
            .unwrap();
        let msg_id = db
            .list_messages("folder", Some(&acc.id), Some(folder.id), 10, 0)
            .unwrap()[0]
            .id;

        assert!(db
            .get_cached_translation(msg_id, "free:zh-CN", "hash-a")
            .unwrap()
            .is_none());

        let items = vec!["你好".to_string(), "世界".to_string()];
        db.save_cached_translation(msg_id, "free:zh-CN", "hash-a", &items, 1000)
            .unwrap();

        assert_eq!(
            db.get_cached_translation(msg_id, "free:zh-CN", "hash-a")
                .unwrap(),
            Some(items)
        );
        // 源文本哈希变化时必须视为缓存失效
        assert!(db
            .get_cached_translation(msg_id, "free:zh-CN", "hash-b")
            .unwrap()
            .is_none());
    }
}
