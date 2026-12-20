use std::fs::OpenOptions;
use std::io::Write;

use crate::store::Store;

/// Appends one line to the outbox. The courier service reads this file.
pub fn publish(store: &Store, kind: &str, id: &str, detail: &str) -> Result<(), String> {
    let mut file = OpenOptions::new().create(true).append(true).open(store.dir().join("outbox.log")).map_err(|e| format!("cannot publish: {e}"))?;
    writeln!(file, "{kind}\t{id}\t{detail}").map_err(|e| format!("cannot publish: {e}"))
}
