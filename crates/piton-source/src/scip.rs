//! The index of a compiler or an indexer, in the SCIP format.
//!
//! piton: ImportAnalysis.resolution
//!
//! SCIP is a protocol buffer. This reader takes only the occurrences, so it
//! needs no generated code. See https://github.com/sourcegraph/scip for the
//! numbers of the fields.

use std::collections::HashMap;

/// The definitions and the occurrences of an index. Lines and columns start
/// at zero, and the columns count bytes.
#[derive(Debug, Clone, Default)]
pub struct Semantic {
    occurrences: HashMap<(String, usize, usize), String>,
    definitions: HashMap<String, (String, usize)>,
    files: std::collections::HashSet<String>,
    /// The symbols that a line defines.
    defined: HashMap<(String, usize), Vec<String>>,
    /// The places that use a symbol.
    uses: HashMap<String, Vec<(String, usize)>>,
}

/// The last name of a symbol: `save` of `` app `a.ts`/Store#save(). ``.
fn last_name(symbol: &str) -> &str {
    let name = symbol.trim_end_matches(['.', ')', '(', '#', ':']);
    name.rsplit(['/', '#', '.']).next().unwrap_or(name).trim_matches('`')
}

impl Semantic {
    /// The definition of the symbol at a place. `None` when the index has
    /// nothing there, and `Some(None)` when the symbol is outside.
    pub fn target(&self, file: &str, line: usize, column: usize) -> Option<Option<(String, usize)>> {
        let symbol = self.occurrences.get(&(file.to_string(), line, column))?;
        Some(self.definitions.get(symbol).cloned())
    }

    /// The places that use the definition with this name on a line. `None`
    /// when the index has no such definition.
    pub fn uses(&self, file: &str, line: usize, name: &str) -> Option<Vec<(String, usize)>> {
        let symbol = self.defined.get(&(file.to_string(), line))?.iter().find(|s| last_name(s) == name)?;
        Some(self.uses.get(symbol).cloned().unwrap_or_default())
    }

    /// True when the index read this file.
    pub fn has(&self, file: &str) -> bool {
        self.files.contains(file)
    }

    pub fn is_empty(&self) -> bool {
        self.occurrences.is_empty()
    }

    pub fn parse(bytes: &[u8]) -> Result<Semantic, String> {
        let mut out = Semantic::default();
        for field in Fields(bytes) {
            let (2, Value::Bytes(document)) = field? else { continue };
            let mut path = String::new();
            let mut found = Vec::new();
            for field in Fields(document) {
                match field? {
                    (1, Value::Bytes(b)) => path = String::from_utf8_lossy(b).into_owned(),
                    (2, Value::Bytes(b)) => found.push(b),
                    _ => {}
                }
            }
            out.files.insert(path.clone());
            for occurrence in found {
                let (mut range, mut symbol, mut roles) = (Vec::new(), String::new(), 0);
                for field in Fields(occurrence) {
                    match field? {
                        (1, Value::Bytes(b)) => {
                            let mut rest = b;
                            while !rest.is_empty() {
                                range.push(varint(&mut rest)? as usize);
                            }
                        }
                        (1, Value::Number(n)) => range.push(n as usize),
                        (2, Value::Bytes(b)) => symbol = String::from_utf8_lossy(b).into_owned(),
                        (3, Value::Number(n)) => roles = n,
                        _ => {}
                    }
                }
                let [line, column, ..] = range[..] else { continue };
                // A local symbol has its name only in its document.
                if symbol.starts_with("local ") {
                    symbol = format!("{path} {symbol}");
                }
                if roles & 1 == 1 {
                    out.definitions.insert(symbol.clone(), (path.clone(), line));
                    out.defined.entry((path.clone(), line)).or_default().push(symbol.clone());
                } else {
                    out.uses.entry(symbol.clone()).or_default().push((path.clone(), line));
                }
                out.occurrences.insert((path.clone(), line, column), symbol);
            }
        }
        Ok(out)
    }
}

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Skipped,
}

struct Fields<'a>(&'a [u8]);

fn varint(rest: &mut &[u8]) -> Result<u64, String> {
    let mut out = 0u64;
    for shift in (0..64).step_by(7) {
        let (first, tail) = rest.split_first().ok_or("the index ends inside of a number")?;
        *rest = tail;
        out |= u64::from(first & 0x7f) << shift;
        if first & 0x80 == 0 {
            return Ok(out);
        }
    }
    Err("the index has a number that is too long".into())
}

impl<'a> Iterator for Fields<'a> {
    type Item = Result<(u64, Value<'a>), String>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() {
            return None;
        }
        let mut read = || -> Result<(u64, Value<'a>), String> {
            let key = varint(&mut self.0)?;
            let mut take = |count: usize| -> Result<&'a [u8], String> {
                if count > self.0.len() {
                    return Err("the index ends inside of a field".to_string());
                }
                let (head, tail) = self.0.split_at(count);
                self.0 = tail;
                Ok(head)
            };
            let value = match key & 7 {
                0 => Value::Number(varint(&mut self.0)?),
                1 => take(8).map(|_| Value::Skipped)?,
                2 => {
                    let count = varint(&mut self.0)? as usize;
                    if count > self.0.len() {
                        return Err("the index ends inside of a field".into());
                    }
                    let (head, tail) = self.0.split_at(count);
                    self.0 = tail;
                    Value::Bytes(head)
                }
                5 => take(4).map(|_| Value::Skipped)?,
                other => return Err(format!("the index has an unknown wire type {other}")),
            };
            Ok((key >> 3, value))
        };
        let out = read();
        if out.is_err() {
            self.0 = &[];
        }
        Some(out)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn field(number: u8, bytes: &[u8]) -> Vec<u8> {
        [&[number << 3 | 2, bytes.len() as u8][..], bytes].concat()
    }

    /// One document with occurrences: line, column, symbol, definition.
    pub fn document(path: &str, occurrences: &[(u8, u8, &str, bool)]) -> Vec<u8> {
        let mut out = field(1, path.as_bytes());
        for (line, column, symbol, defines) in occurrences {
            let body = [field(1, &[*line, *column, column + 1]), field(2, symbol.as_bytes()), vec![3 << 3, u8::from(*defines)]].concat();
            out.extend(field(2, &body));
        }
        field(2, &out)
    }

    #[test]
    fn an_index_gives_definitions_and_outside_symbols() {
        let bytes = [document("src/a.rs", &[(3, 7, "s a/f().", true)]), document("src/b.rs", &[(9, 4, "s a/f().", false), (10, 4, "std x().", false)])].concat();
        let index = Semantic::parse(&bytes).unwrap();
        assert_eq!(index.target("src/b.rs", 9, 4), Some(Some(("src/a.rs".into(), 3))));
        assert_eq!(index.target("src/b.rs", 10, 4), Some(None));
        assert_eq!(index.target("src/b.rs", 1, 1), None);
        assert!(Semantic::parse(&bytes[..bytes.len() - 3]).is_err(), "a cut index is an error");
        assert_eq!(index.uses("src/a.rs", 3, "f"), Some(vec![("src/b.rs".into(), 9)]));
        assert_eq!((index.uses("src/a.rs", 3, "g"), index.uses("src/b.rs", 9, "f")), (None, None));
        assert!(index.has("src/a.rs") && !index.has("src/c.rs"));
        for (symbol, name) in [("scip-typescript npm m 1 src/`a.ts`/createNote().", "createNote"), ("x `a.ts`/Store#save().", "save"), ("x `a.ts`/Store#", "Store"), ("x `a.ts`/LIMIT.", "LIMIT")] {
            assert_eq!(last_name(symbol), name);
        }
    }
}
