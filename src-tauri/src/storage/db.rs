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
    pub subject: String,
    pub from_name: String,
    pub from_addr: String,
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
pub struct ThreadItem {
    pub id: i64,
    pub subject: String,
    pub from_name: String,
    pub from_addr: String,
    pub date_ts: i64,
    pub snippet: String,
    pub is_seen: bool,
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

    pub fn delete_account(&self, account_id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        conn.execute("DELETE FROM accounts WHERE id = ?1", params![account_id])?;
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

    /// 事务提交增量同步到的邮件头并更新文件夹游标与未读数
    pub fn commit_synced_headers(
        &self,
        account_id: &str,
        folder_id: i64,
        uid_validity: u32,
        reset_folder: bool,
        new_last_uid: u32,
        headers: &[NewMessageHeader],
    ) -> Result<usize, rusqlite::Error> {
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;

        if reset_folder {
            tx.execute(
                "DELETE FROM messages WHERE folder_id = ?1",
                params![folder_id],
            )?;
        }

        let mut inserted = 0usize;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO messages (
                    account_id, folder_id, uid, message_id, in_reply_to, references_json,
                    subject, from_name, from_addr, to_json, cc_json, date_ts,
                    is_seen, is_flagged, has_attachments
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                 ON CONFLICT(account_id, folder_id, uid) DO UPDATE SET
                    is_seen = excluded.is_seen,
                    is_flagged = excluded.is_flagged",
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
                    to_json, cc_json, date_ts, is_seen, is_flagged, body_fetched, eml_path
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
                    row.get::<_, i64>(10)? != 0,
                    row.get::<_, i64>(11)? != 0,
                    row.get::<_, i64>(12)? != 0,
                    row.get(13)?,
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

    /// 批量同步远端最新已读/星标标志回本地数据库
    pub fn sync_remote_flags(
        &self,
        folder_id: i64,
        flags: &[(u32, bool, bool)],
    ) -> Result<(), rusqlite::Error> {
        if flags.is_empty() {
            return Ok(());
        }
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "UPDATE messages SET is_seen = ?1, is_flagged = ?2 WHERE folder_id = ?3 AND uid = ?4",
            )?;
            for &(uid, is_seen, is_flagged) in flags {
                stmt.execute(params![
                    if is_seen { 1 } else { 0 },
                    if is_flagged { 1 } else { 0 },
                    folder_id,
                    uid as i64,
                ])?;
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
        Ok(())
    }

    /// 插入历史更早邮件头（不倒退 last_synced_uid 游标）
    pub fn insert_older_headers(
        &self,
        account_id: &str,
        folder_id: i64,
        headers: &[NewMessageHeader],
    ) -> Result<usize, rusqlite::Error> {
        if headers.is_empty() {
            return Ok(0);
        }
        let mut conn = self.conn.lock().expect("数据库锁异常");
        let tx = conn.transaction()?;
        let mut inserted = 0usize;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO messages (
                    account_id, folder_id, uid, message_id, in_reply_to, references_json,
                    subject, from_name, from_addr, to_json, cc_json, date_ts,
                    is_seen, is_flagged, has_attachments
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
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

        let use_fts = trimmed.chars().count() >= 3 && !trimmed.contains('"');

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

        let like_pat = format!("%{trimmed}%");
        if let Some(aid) = account_id {
            let mut stmt = conn.prepare(
                "SELECT m.id, m.account_id, a.email, m.folder_id, m.uid,
                        m.subject, m.from_name, m.from_addr, m.date_ts, m.snippet,
                        m.is_seen, m.is_flagged, m.has_attachments, m.body_fetched
                 FROM messages m
                 JOIN accounts a ON a.id = m.account_id
                 WHERE m.account_id = ?1
                   AND (m.subject LIKE ?2 OR m.from_name LIKE ?2 OR m.from_addr LIKE ?2 OR m.snippet LIKE ?2)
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
                 WHERE m.subject LIKE ?1 OR m.from_name LIKE ?1 OR m.from_addr LIKE ?1 OR m.snippet LIKE ?1
                 ORDER BY m.date_ts DESC
                 LIMIT ?2",
            )?;
            let rows = stmt
                .query_map(params![like_pat, limit], map_row)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(rows)
        }
    }

    /// 按 Message-ID / In-Reply-To / 规范化主题聚合同一账号的往来会话邮件
    pub fn list_thread_messages(&self, message_id: i64) -> Result<Vec<ThreadItem>, rusqlite::Error> {
        let conn = self.conn.lock().expect("数据库锁异常");
        let seed: Option<(String, Option<String>, Option<String>, String)> = conn
            .query_row(
                "SELECT account_id, message_id, in_reply_to, subject FROM messages WHERE id = ?1",
                params![message_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;

        let Some((account_id, rfc_id, in_reply_to, subject)) = seed else {
            return Ok(vec![]);
        };

        let norm_subject = normalize_subject(&subject);
        let like_subject = if norm_subject.is_empty() || norm_subject == "(无主题)" {
            String::new()
        } else {
            format!("%{norm_subject}%")
        };

        let mut stmt = conn.prepare(
            "SELECT id, subject, from_name, from_addr, date_ts, snippet, is_seen, message_id, in_reply_to
             FROM messages
             WHERE account_id = ?1
               AND (
                 id = ?2
                 OR (?3 != '' AND (message_id = ?3 OR in_reply_to = ?3 OR references_json LIKE ?4))
                 OR (?5 != '' AND (message_id = ?5 OR in_reply_to = ?5 OR references_json LIKE ?6))
                 OR (?7 != '' AND subject LIKE ?7)
               )
             ORDER BY date_ts ASC, uid ASC
             LIMIT 50",
        )?;

        let rfc_val = rfc_id.unwrap_or_default();
        let rfc_like = if rfc_val.is_empty() {
            String::new()
        } else {
            format!("%{rfc_val}%")
        };
        let reply_val = in_reply_to.unwrap_or_default();
        let reply_like = if reply_val.is_empty() {
            String::new()
        } else {
            format!("%{reply_val}%")
        };

        let rows = stmt
            .query_map(
                params![
                    account_id,
                    message_id,
                    rfc_val,
                    rfc_like,
                    reply_val,
                    reply_like,
                    like_subject
                ],
                |row| {
                    Ok((
                        ThreadItem {
                            id: row.get(0)?,
                            subject: row.get(1)?,
                            from_name: row.get(2)?,
                            from_addr: row.get(3)?,
                            date_ts: row.get(4)?,
                            snippet: row.get(5)?,
                            is_seen: row.get::<_, i64>(6)? != 0,
                        },
                        row.get::<_, Option<String>>(7)?,
                        row.get::<_, Option<String>>(8)?,
                    ))
                },
            )?
            .collect::<Result<Vec<_>, _>>()?;

        let mut filtered = Vec::new();
        for (item, mid, irt) in rows {
            let same_ref = (!rfc_val.is_empty()
                && (mid.as_deref() == Some(rfc_val.as_str())
                    || irt.as_deref() == Some(rfc_val.as_str())))
                || (!reply_val.is_empty()
                    && (mid.as_deref() == Some(reply_val.as_str())
                        || irt.as_deref() == Some(reply_val.as_str())));
            let same_subj =
                !norm_subject.is_empty() && normalize_subject(&item.subject) == norm_subject;
            if item.id == message_id || same_ref || same_subj {
                filtered.push(item);
            }
        }
        Ok(filtered)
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
