//! A trigram index over each message's searched text, so a search across
//! the archive reads only the rows that can match instead of every row.
//!
//! `message_search` holds, per message rowid, the same folded text the
//! search compares ([`super::SEARCHED_TEXT`]: text, caption, file name, poll
//! question, contact and place names, lowercased with accents removed).
//! FTS5's trigram tokenizer answers `LIKE '%…%'` from the index when the
//! pattern has three characters in a row, which every search of three or
//! more letters does; shorter ones scan the index's text, still far less
//! than the messages' JSON.
//!
//! Triggers keep it in step with `messages`, so no write path has to
//! remember it, and a search answered from it finds exactly what reading
//! every row would. The triggers call `search_key`, which every Chirpy build
//! registers on its connection, so an older build still writes to an archive
//! a newer one indexed; another SQLite tool cannot, which none should.

use rusqlite::{Connection, Result};

/// The index table and the triggers that maintain it.
fn schema() -> String {
    let text = super::searched_text_of("new.content");
    format!(
        "CREATE VIRTUAL TABLE IF NOT EXISTS message_search USING fts5(
             body, tokenize = 'trigram'
         );
         CREATE TRIGGER IF NOT EXISTS message_search_insert
         AFTER INSERT ON messages BEGIN
             DELETE FROM message_search WHERE rowid = new.rowid;
             INSERT INTO message_search (rowid, body)
             SELECT new.rowid, {text} WHERE json_valid(new.content);
         END;
         CREATE TRIGGER IF NOT EXISTS message_search_update
         AFTER UPDATE OF content ON messages BEGIN
             DELETE FROM message_search WHERE rowid = old.rowid;
             INSERT INTO message_search (rowid, body)
             SELECT new.rowid, {text} WHERE json_valid(new.content);
         END;
         CREATE TRIGGER IF NOT EXISTS message_search_delete
         AFTER DELETE ON messages BEGIN
             DELETE FROM message_search WHERE rowid = old.rowid;
         END;"
    )
}

/// Creates the index on an archive that has none and fills it from the
/// messages already there, in one transaction.
pub(super) fn prepare(connection: &Connection) -> Result<()> {
    let existed: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name = 'message_search')",
        [],
        |row| row.get(0),
    )?;
    if existed {
        return connection.execute_batch(&schema());
    }
    let fill = format!(
        "BEGIN;
         {schema}
         INSERT INTO message_search (rowid, body)
         SELECT rowid, {text} FROM messages WHERE json_valid(content);
         COMMIT;",
        schema = schema(),
        text = super::SEARCHED_TEXT,
    );
    connection.execute_batch(&fill).inspect_err(|_| {
        let _ = connection.execute_batch("ROLLBACK");
    })
}

/// The `LIKE` pattern the index can answer for a folded needle, or `None`
/// when the needle holds `%`, `_` or a backslash: FTS5 does not use the index for a
/// `LIKE` with an `ESCAPE` clause, so such a rare search reads every row.
pub(super) fn pattern(key: &str) -> Option<String> {
    (!key.is_empty() && !key.contains(['%', '_', '\\'])).then(|| format!("%{key}%"))
}

#[cfg(test)]
mod tests {
    use super::super::Archive;
    use super::super::testing::message;
    use crate::model::{Content, Message};
    use std::time::Instant;

    const CHAT: &str = "1@s.whatsapp.net";

    fn text(id: &str, timestamp: i64, body: &str) -> Message {
        let mut row = message(CHAT, id, timestamp, false);
        row.content = Content::text(body);
        row
    }

    fn ids(archive: &Archive, needle: &str) -> Vec<String> {
        let hits = archive.search_messages(needle, 50).expect("search");
        hits.into_iter().map(|hit| hit.id).collect()
    }

    fn indexed(archive: &Archive) -> i64 {
        archive
            .connection
            .query_row("SELECT COUNT(*) FROM message_search", [], |row| row.get(0))
            .expect("count")
    }

    /// Edits and deletions reach the index, so a search finds the new text
    /// and never the old.
    #[test]
    fn the_index_follows_edits_and_deletions() {
        let archive = Archive::in_memory().expect("opens");
        archive.ensure_chat(CHAT, "Ada").expect("chat");
        archive
            .insert_message(&text("m1", 10, "meet at the harbour"), None)
            .expect("insert");
        archive
            .insert_message(&text("m2", 20, "bring the lantern"), None)
            .expect("insert");
        assert_eq!(ids(&archive, "harbour"), ["m1"]);

        archive
            .insert_message(&text("m1", 10, "meet at the station"), None)
            .expect("replace");
        assert!(ids(&archive, "harbour").is_empty(), "the old text is gone");
        assert_eq!(ids(&archive, "station"), ["m1"]);
        assert_eq!(indexed(&archive), 2, "a replaced row is indexed once");

        assert!(archive.delete_message(CHAT, "m2").expect("delete"));
        assert!(ids(&archive, "lantern").is_empty());
        assert_eq!(indexed(&archive), 1);
    }

    /// An archive made before the index gets one on open, filled from the
    /// messages it already holds.
    #[test]
    fn an_older_archive_is_indexed_on_open() {
        let archive = Archive::in_memory().expect("opens");
        archive.ensure_chat(CHAT, "Ada").expect("chat");
        archive
            .insert_message(&text("m1", 10, "Você vem amanhã?"), None)
            .expect("insert");
        archive.execute_for_tests(
            "DROP TRIGGER message_search_insert;
             DROP TRIGGER message_search_update;
             DROP TRIGGER message_search_delete;
             DROP TABLE message_search;",
        );
        archive
            .insert_message(&text("m2", 20, "amanhã cedo"), None)
            .expect("insert");
        super::prepare(&archive.connection).expect("indexes");
        assert_eq!(indexed(&archive), 2);
        assert_eq!(ids(&archive, "amanha"), ["m2", "m1"]);
        assert_eq!(ids(&archive, "VOCÊ"), ["m1"]);
    }

    /// Wildcards in the needle skip the index and still match literally.
    #[test]
    fn wildcards_bypass_the_index() {
        assert_eq!(super::pattern("ab"), Some("%ab%".into()));
        assert_eq!(super::pattern("100%"), None);
        assert_eq!(super::pattern("a_b"), None);
        assert_eq!(super::pattern(""), None);

        let archive = Archive::in_memory().expect("opens");
        archive.ensure_chat(CHAT, "Ada").expect("chat");
        for (id, timestamp, body) in [("m1", 10, "file_name.txt"), ("m2", 20, "filexname")] {
            archive
                .insert_message(&text(id, timestamp, body), None)
                .expect("insert");
        }
        assert_eq!(ids(&archive, "file_name"), ["m1"]);
    }

    /// A search of 100,000 messages answers in under 100 ms, for a rare word
    /// and for words in nearly every message alike.
    ///
    /// `cargo test --release -p chirpy-core --lib search_index_bench -- --ignored --nocapture`
    #[test]
    #[ignore = "a benchmark: run it in release"]
    fn search_index_bench() {
        const MESSAGES: i64 = 100_000;
        const WORDS: [&str; 12] = [
            "tomorrow", "lunch", "meeting", "photos", "train", "weekend", "invoice", "coffee",
            "birthday", "garden", "station", "harbour",
        ];
        let archive = Archive::in_memory().expect("opens");
        for chat in 0..50 {
            archive
                .ensure_chat(&format!("{chat}@s.whatsapp.net"), "Synthetic")
                .expect("chat");
        }
        archive.begin_batch().expect("batch");
        for n in 0..MESSAGES {
            let chat = format!("{}@s.whatsapp.net", n % 50);
            let mut row = message(&chat, &format!("m{n}"), n, n % 3 == 0);
            let body: Vec<&str> = (0..8)
                .map(|k| WORDS[((n * 7 + k * 13) % 12) as usize])
                .collect();
            let rare = if n % 20_000 == 7 { " zanzibar" } else { "" };
            row.content = Content::text(format!("{}{rare}", body.join(" ")));
            archive.insert_message(&row, None).expect("insert");
        }
        archive.end_batch().expect("commit");

        for needle in ["zanzibar", "Zanzíbar", "harbour", "lu"] {
            let started = Instant::now();
            let hits = archive.search_messages(needle, 200).expect("search");
            let took = started.elapsed();
            println!("{needle:>10}: {:>4} hits in {took:?}", hits.len());
            assert!(took.as_millis() < 100, "{needle} took {took:?}");
            if needle.to_lowercase().starts_with('z') {
                assert_eq!(hits.len(), 5);
            }
        }
    }
}
