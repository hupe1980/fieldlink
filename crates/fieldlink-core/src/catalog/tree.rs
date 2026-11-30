//! Reading a parsed TOML file by hand: every mistake is collected with its place, and
//! only a syntax error ends the reading of a file.

use std::collections::BTreeMap;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use super::parse::{CompileCode, CompileError, Shape, SourceFile};
use crate::explain;
use crate::ids::Id;
use crate::limits::{Limit, MAX_LABEL_CHARS, MAX_TEXT_CHARS, exceeds_chars};

/// One table of a file.
#[derive(Clone, Copy)]
pub(crate) struct Table<'t> {
    pub(crate) file: &'t str,
    /// Where the table begins; a key it lacks is reported here.
    pub(crate) at: usize,
    entries: &'t DeTable<'t>,
}

impl<'t> Table<'t> {
    /// The table a whole file is.
    pub(crate) fn root(file: &'t str, entries: &'t DeTable<'t>) -> Self {
        Self {
            file,
            at: 0,
            entries,
        }
    }

    /// Every entry, in key order.
    pub(crate) fn entries(self) -> impl Iterator<Item = Entry<'t>> {
        self.entries.iter().map(move |(key, value)| Entry {
            file: self.file,
            key: key.get_ref().as_ref(),
            key_at: key.span().start,
            value,
        })
    }

    pub(crate) fn get(self, key: &str) -> Option<Entry<'t>> {
        self.entries().find(|entry| entry.key == key)
    }
}

/// One value with the key it stands under; an item of a list stands under the list's key.
#[derive(Clone, Copy)]
pub(crate) struct Entry<'t> {
    pub(crate) file: &'t str,
    pub(crate) key: &'t str,
    pub(crate) key_at: usize,
    value: &'t Spanned<DeValue<'t>>,
}

impl<'t> Entry<'t> {
    /// Where the value begins.
    pub(crate) fn at(self) -> usize {
        self.value.span().start
    }

    pub(crate) fn value(self) -> &'t DeValue<'t> {
        self.value.get_ref()
    }

    /// The key as a text of the file, for a table whose keys are names.
    pub(crate) fn name(self) -> Placed<'t> {
        Placed {
            file: self.file,
            text: self.key,
            at: self.key_at,
        }
    }
}

/// A string of a file with its place.
#[derive(Clone, Copy)]
pub(crate) struct Placed<'t> {
    pub(crate) file: &'t str,
    pub(crate) text: &'t str,
    pub(crate) at: usize,
}

struct Pending {
    file: String,
    offset: usize,
    code: CompileCode,
    sentence: String,
}

/// Collects errors with byte offsets; lines and columns are computed once at the end,
/// so many errors in one long line stay cheap.
#[derive(Default)]
pub(crate) struct Errors {
    pending: Vec<Pending>,
}

impl Errors {
    pub(crate) fn push(&mut self, file: &str, offset: usize, code: CompileCode, detail: &str) {
        self.push_sentence(file, offset, code, explain::compile_error(code, detail));
    }

    /// An error whose sentence needs more than the offending key or id.
    pub(crate) fn push_sentence(
        &mut self,
        file: &str,
        offset: usize,
        code: CompileCode,
        sentence: String,
    ) {
        self.pending.push(Pending {
            file: file.to_owned(),
            offset,
            code,
            sentence,
        });
    }

    pub(crate) fn len(&self) -> usize {
        self.pending.len()
    }

    /// Parses a file into its tree; a syntax error is the one mistake that hides the rest.
    pub(crate) fn parse<'t>(&mut self, file: &'t SourceFile) -> Option<DeTable<'t>> {
        match DeTable::parse(&file.text) {
            Ok(tree) => Some(tree.into_inner()),
            Err(error) => {
                let offset = error.span().map_or(0, |span| span.start);
                self.push(&file.path, offset, CompileCode::TomlSyntax, "");
                None
            }
        }
    }

    /// Reports every key of `table` that is not one of `known`.
    pub(crate) fn known(&mut self, table: Table<'_>, known: &[&str]) {
        for entry in table.entries() {
            if !known.contains(&entry.key) {
                self.push(entry.file, entry.key_at, CompileCode::UnknownKey, entry.key);
            }
        }
    }

    /// The entry under `key`, or a `missing-key` error at the table.
    pub(crate) fn need<'t>(&mut self, table: Table<'t>, key: &str) -> Option<Entry<'t>> {
        let entry = table.get(key);
        if entry.is_none() {
            self.push(table.file, table.at, CompileCode::MissingKey, key);
        }
        entry
    }

    /// A `wrong-type` error: the entry's value is not of `shape`.
    pub(crate) fn wrong(&mut self, entry: Entry<'_>, shape: Shape) {
        self.push(
            entry.file,
            entry.at(),
            CompileCode::WrongType(shape),
            entry.key,
        );
    }

    pub(crate) fn text<'t>(&mut self, entry: Entry<'t>) -> Option<Placed<'t>> {
        let DeValue::String(text) = entry.value() else {
            self.wrong(entry, Shape::Text);
            return None;
        };
        Some(Placed {
            file: entry.file,
            text,
            at: entry.at(),
        })
    }

    /// The required string under `key`.
    pub(crate) fn need_text<'t>(&mut self, table: Table<'t>, key: &str) -> Option<Placed<'t>> {
        self.need(table, key).and_then(|entry| self.text(entry))
    }

    /// The optional string under `key`.
    pub(crate) fn opt_text<'t>(&mut self, table: Table<'t>, key: &str) -> Option<Placed<'t>> {
        table.get(key).and_then(|entry| self.text(entry))
    }

    pub(crate) fn table<'t>(&mut self, entry: Entry<'t>) -> Option<Table<'t>> {
        let DeValue::Table(entries) = entry.value() else {
            self.wrong(entry, Shape::Table);
            return None;
        };
        Some(Table {
            file: entry.file,
            at: entry.at(),
            entries,
        })
    }

    /// The items of a list, each read with `read`; every item is read even after one fails.
    fn list<'t, T>(
        &mut self,
        entry: Entry<'t>,
        mut read: impl FnMut(&mut Self, Entry<'t>) -> Option<T>,
    ) -> Option<Vec<T>> {
        let DeValue::Array(items) = entry.value() else {
            self.wrong(entry, Shape::List);
            return None;
        };
        let items: Vec<Option<T>> = items
            .iter()
            .map(|value| read(self, Entry { value, ..entry }))
            .collect();
        items.into_iter().collect()
    }

    /// A list of tables.
    pub(crate) fn tables<'t>(&mut self, entry: Entry<'t>) -> Option<Vec<Table<'t>>> {
        self.list(entry, Self::table)
    }

    /// A list of strings.
    pub(crate) fn texts<'t>(&mut self, entry: Entry<'t>) -> Option<Vec<Placed<'t>>> {
        self.list(entry, Self::text)
    }

    /// The id, or an `invalid-id` error at its place.
    pub(crate) fn id(&mut self, raw: Placed<'_>) -> Option<Id> {
        let id = Id::parse(raw.text).ok();
        if id.is_none() {
            self.push(raw.file, raw.at, CompileCode::InvalidId, raw.text);
        }
        id
    }

    pub(crate) fn label(&mut self, raw: Placed<'_>) -> String {
        if exceeds_chars(raw.text, MAX_LABEL_CHARS) {
            self.push(raw.file, raw.at, CompileCode::Limit(Limit::Label), "");
        }
        raw.text.to_owned()
    }

    /// One line of text a person reads: not blank, without control characters and
    /// within the limit of a record's text.
    pub(crate) fn line(&mut self, raw: Placed<'_>, key: &str) -> Option<String> {
        if exceeds_chars(raw.text, MAX_TEXT_CHARS) {
            self.push(raw.file, raw.at, CompileCode::Limit(Limit::Text), "");
            return None;
        }
        if raw.text.trim().is_empty() || raw.text.chars().any(char::is_control) {
            self.push(raw.file, raw.at, CompileCode::InvalidText, key);
            return None;
        }
        Some(raw.text.to_owned())
    }

    /// The required line of text under `key`.
    pub(crate) fn need_line(&mut self, table: Table<'_>, key: &str) -> Option<String> {
        let raw = self.need_text(table, key)?;
        self.line(raw, key)
    }

    /// A whole number written in decimal.
    pub(crate) fn whole(&mut self, entry: Entry<'_>) -> Option<u64> {
        let value = match entry.value() {
            DeValue::Integer(integer) if integer.radix() == 10 => integer.as_str().parse().ok(),
            _ => None,
        };
        if value.is_none() {
            self.wrong(entry, Shape::Whole);
        }
        value
    }

    pub(crate) fn finish(mut self, files: &[&SourceFile]) -> Vec<CompileError> {
        self.pending.sort_by(|a, b| {
            (&a.file, a.offset, a.code.as_str(), &a.sentence).cmp(&(
                &b.file,
                b.offset,
                b.code.as_str(),
                &b.sentence,
            ))
        });
        let mut texts: BTreeMap<&str, &str> = BTreeMap::new();
        for file in files {
            texts.entry(&file.path).or_insert(&file.text);
        }
        let mut out = Vec::with_capacity(self.pending.len());
        let mut current: Option<(&str, Cursor<'_>)> = None;
        for p in &self.pending {
            if current.as_ref().is_none_or(|(file, _)| *file != p.file) {
                let text = texts.get(p.file.as_str()).copied().unwrap_or_default();
                current = Some((&p.file, Cursor::new(text)));
            }
            let (line, column) = current
                .as_mut()
                .map_or((1, 1), |(_, cursor)| cursor.advance_to(p.offset));
            out.push(CompileError {
                file: p.file.clone(),
                line,
                column,
                code: p.code,
                sentence: p.sentence.clone(),
            });
        }
        out
    }
}

/// Walks a text once, turning ascending byte offsets into lines and columns.
struct Cursor<'a> {
    chars: std::iter::Peekable<std::str::CharIndices<'a>>,
    line: usize,
    column: usize,
}

impl<'a> Cursor<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            chars: text.char_indices().peekable(),
            line: 1,
            column: 1,
        }
    }

    fn advance_to(&mut self, offset: usize) -> (usize, usize) {
        while let Some((_, c)) = self.chars.next_if(|(i, _)| *i < offset) {
            if c == '\n' {
                self.line = self.line.saturating_add(1);
                self.column = 1;
            } else {
                self.column = self.column.saturating_add(1);
            }
        }
        (self.line, self.column)
    }
}
