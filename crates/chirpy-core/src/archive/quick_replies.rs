//! Quick replies synced with the phone (`quick_reply` app state).
//!
//! The text is the person's own, so it lives in the encrypted archive. Each
//! row keeps the time of the change it came from: a replayed change older
//! than the one already applied is ignored, so a full sync cannot bring back
//! a reply that was edited or deleted since.

use super::{Archive, OptionalExtension as _, Result, params};
use crate::model::QuickReply;

pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS quick_replies (
    id TEXT PRIMARY KEY,
    shortcut TEXT NOT NULL,
    message TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL DEFAULT 0
);
";

impl Archive {
    /// Every quick reply that is not deleted, by shortcut.
    pub fn quick_replies(&self) -> Result<Vec<QuickReply>> {
        let mut statement = self.connection.prepare(
            "SELECT id, shortcut, message FROM quick_replies
             WHERE deleted = 0 ORDER BY lower(shortcut), id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(QuickReply {
                id: row.get(0)?,
                shortcut: row.get(1)?,
                message: row.get(2)?,
            })
        })?;
        rows.collect()
    }

    /// Files a change to a quick reply made at `at` (ms): saved, or deleted
    /// when `reply` is `None`. Returns whether it applied, which an older
    /// change than the one already filed does not.
    pub fn file_quick_reply(&self, id: &str, reply: Option<&QuickReply>, at: i64) -> Result<bool> {
        let newest: Option<i64> = self
            .connection
            .query_row(
                "SELECT updated_at FROM quick_replies WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        if newest.is_some_and(|newest| newest > at) {
            return Ok(false);
        }
        let (shortcut, message, deleted) = match reply {
            Some(reply) => (reply.shortcut.as_str(), reply.message.as_str(), false),
            None => ("", "", true),
        };
        self.connection.execute(
            "INSERT INTO quick_replies (id, shortcut, message, deleted, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                shortcut = excluded.shortcut,
                message = excluded.message,
                deleted = excluded.deleted,
                updated_at = excluded.updated_at",
            params![id, shortcut, message, deleted, at],
        )?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(id: &str, shortcut: &str, message: &str) -> QuickReply {
        QuickReply {
            id: id.into(),
            shortcut: shortcut.into(),
            message: message.into(),
        }
    }

    #[test]
    fn quick_replies_are_saved_edited_deleted_and_kept_across_a_restart() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("fixture.db");
        let key = [17; 32];
        {
            let archive = Archive::open_with_key(&path, &key).unwrap();
            let hours = reply("1", "hours", "Open 9 to 5");
            assert!(archive.file_quick_reply("1", Some(&hours), 10).unwrap());
            let thanks = reply("2", "Thanks", "Thank you!");
            assert!(archive.file_quick_reply("2", Some(&thanks), 10).unwrap());
            let edited = reply("1", "hours", "Open 8 to 6");
            assert!(archive.file_quick_reply("1", Some(&edited), 20).unwrap());
        }
        let archive = Archive::open_with_key(&path, &key).unwrap();
        assert_eq!(
            archive.quick_replies().unwrap(),
            vec![
                reply("1", "hours", "Open 8 to 6"),
                reply("2", "Thanks", "Thank you!")
            ]
        );
        assert!(archive.file_quick_reply("2", None, 30).unwrap());
        assert_eq!(archive.quick_replies().unwrap().len(), 1);
    }

    #[test]
    fn an_older_change_does_not_undo_a_newer_one() {
        let root = tempfile::tempdir().unwrap();
        let archive = Archive::open_with_key(&root.path().join("fixture.db"), &[17; 32]).unwrap();
        assert!(archive.file_quick_reply("1", None, 50).unwrap());
        let replayed = reply("1", "hours", "Open 9 to 5");
        assert!(!archive.file_quick_reply("1", Some(&replayed), 40).unwrap());
        assert!(archive.quick_replies().unwrap().is_empty());
    }
}
