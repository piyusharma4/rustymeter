//! OpenCode's database, `~/.local/share/opencode/opencode.db`, and Kilo's, which is made from it.
//!
//! It is opened for reading only, and the query takes the counts out of a message. Its text stays in the file.

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, Result, Row};

use crate::whole::{Log, Record, told};
use crate::{Names, Tokens, id};

/// The requests since `since` (milliseconds since 1970).
pub fn read(database: &Path, since: i64, names: &mut Names) -> Result<Log> {
    let db = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    db.busy_timeout(Duration::from_millis(500))?;
    let has = |table: &str| db.query_row("SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = ?1", [table], |r| r.get::<_, i64>(0)).map(|n| n > 0);
    let mut log = Log::default();
    let sessions = if has("session")? { "session" } else { "session_v2" };
    if !has(sessions)? {
        return Ok(log);
    }
    // A message is in one table or the other, or for a time in both: then it has the same id.
    for (table, role) in [("message", "json_extract(m.data, '$.role')"), ("session_message", "m.type")] {
        if !has(table)? {
            continue;
        }
        let mut query = db.prepare(&format!(
            "SELECT m.id, m.time_created, s.directory,
                    coalesce(json_extract(m.data, '$.modelID'), json_extract(m.data, '$.model.id')),
                    json_extract(m.data, '$.tokens.input'), json_extract(m.data, '$.tokens.output'), json_extract(m.data, '$.tokens.reasoning'),
                    json_extract(m.data, '$.tokens.cache.read'), json_extract(m.data, '$.tokens.cache.write'), json_extract(m.data, '$.cost')
             FROM {table} m LEFT JOIN {sessions} s ON s.id = m.session_id
             WHERE m.time_created >= ?1 AND {role} = 'assistant'"
        ))?;
        let mut rows = query.query([since])?;
        while let Some(row) = rows.next()? {
            match record(row, names) {
                Ok(r) if r.tokens.total() > 0 => log.records.push(r),
                Ok(_) => {}
                Err(_) => log.unread += 1,
            }
        }
    }
    Ok(log)
}

fn record(row: &Row, names: &mut Names) -> Result<Record> {
    let text = |i| row.get::<_, Option<String>>(i);
    let count = |i| row.get::<_, Option<i64>>(i).map(|n| n.unwrap_or(0).max(0) as u64);
    Ok(Record {
        id: id(&row.get::<_, String>(0)?),
        at: row.get(1)?,
        folder: text(2)?.map(|f| names.get(&f)),
        model: names.get(text(3)?.as_deref().unwrap_or("unknown")),
        // (the five are apart from each other, and thinking is paid as output)
        tokens: Tokens { input: count(4)?, output: count(5)?.saturating_add(count(6)?), read: count(7)?, write_5m: count(8)?, ..Default::default() },
        cost: told(row.get(9)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_tables_are_read_and_a_message_in_both_has_one_id() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("opencode.db");
        // (tables and a message as OpenCode 1.19.6 makes them)
        let message = r#"{"role":"assistant","path":{"cwd":"/work/shop-api"},"cost":0,"tokens":{"total":10503,"input":6003,"output":430,"reasoning":70,"cache":{"write":0,"read":4000}},"modelID":"gpt-5.5","providerID":"fake","finish":"stop"}"#;
        let newer = r#"{"model":{"id":"big-pickle","providerID":"opencode"},"cost":0.5,"tokens":{"input":1,"output":2,"reasoning":0,"cache":{"read":0,"write":3}}}"#;
        let db = Connection::open(&file).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE session (id text PRIMARY KEY, directory text NOT NULL);
             CREATE TABLE message (id text PRIMARY KEY, session_id text, time_created integer, time_updated integer, data text);
             CREATE TABLE session_message (id text PRIMARY KEY, session_id text, type text, time_created integer, data text);
             INSERT INTO session VALUES ('s', '/work/shop-api');",
        )
        .unwrap();
        for (id, at, data) in [("old", 5, message), ("a", 100, message), ("u", 100, r#"{"role":"user"}"#)] {
            db.execute("INSERT INTO message VALUES (?1, 's', ?2, ?2, ?3)", (id, at, data)).unwrap();
        }
        for (id, data) in [("a", message), ("b", newer)] {
            db.execute("INSERT INTO session_message VALUES (?1, 's', 'assistant', 100, ?2)", (id, data)).unwrap();
        }
        // (OpenCode has it open while it is read)
        let log = read(&file, 50, &mut Names::default()).unwrap();
        assert_eq!((log.records.len(), log.unread, log.records[0].id), (3, 0, log.records[1].id));
        assert_eq!(log.records[0].tokens, Tokens { input: 6003, output: 500, read: 4000, ..Default::default() });
        assert_eq!((log.records[0].cost, log.records[2].cost, log.records[2].tokens.write_5m), (None, Some(0.5), 3));
        assert_eq!((&*log.records[2].model, log.records[2].folder.as_deref()), ("big-pickle", Some("/work/shop-api")));
        assert!(read(&dir.path().join("none.db"), 0, &mut Names::default()).is_err());
    }
}
