//! A node file cut into the parts a merge compares, each holding the text the
//! file spells it with, so that putting the parts together gives the file back.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use uuid::Uuid;

/// What a part is within the table that holds it, the same in every version of
/// a file.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Key {
    /// The header line of the table.
    Header,
    /// A key of the table, by its dotted path.
    Value(Vec<String>),
    /// A table under it, by its path from there. A table whose parent has no
    /// header of its own belongs to the closest table above that has one.
    Table(Vec<String>),
    /// A node of the file.
    Node(Uuid),
}

impl Key {
    /// Where TOML has the part within its table: the header, then the keys,
    /// which the next table's header ends.
    pub(super) fn rank(&self) -> u8 {
        match self {
            Self::Header => 0,
            Self::Value(_) => 1,
            Self::Table(_) | Self::Node(_) => 2,
        }
    }
}

/// A key with its value or a table's header line, as the file spells it.
#[derive(Clone, Debug, Default)]
pub(super) struct Statement {
    /// The blank lines and comments above it.
    pub(super) comments: String,
    pub(super) body: String,
    /// What follows it on its last line, the line's end included.
    pub(super) line_end: String,
}

impl Statement {
    /// Cut `text`, which ends with a statement's line. The statement itself
    /// ends at `body_end`.
    fn cut(text: &str, body_end: usize) -> Self {
        let comments = text
            .split_inclusive('\n')
            .take_while(|line| line.trim().is_empty() || line.trim_start().starts_with('#'))
            .map(str::len)
            .sum();
        Self {
            comments: text[..comments].to_string(),
            body: text[comments..body_end].to_string(),
            line_end: text[body_end..].to_string(),
        }
    }

    pub(super) fn line(&self) -> String {
        [self.body.as_str(), &self.line_end].concat()
    }

    pub(super) fn text(&self) -> String {
        [self.comments.as_str(), &self.body, &self.line_end].concat()
    }
}

#[derive(Clone, Debug)]
pub(super) enum Part {
    /// A key or a header line. An array of tables is one too: its elements have
    /// no name to tell them apart by, so they stand or fall together.
    Statement(Statement),
    Table(Parts),
}

/// The parts of a table, in the order of the file.
pub(super) type Parts = Vec<(Key, Part)>;

impl Part {
    pub(super) fn text(&self) -> String {
        match self {
            Self::Statement(statement) => statement.text(),
            Self::Table(parts) => parts.iter().map(|(_, part)| part.text()).collect(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Document {
    pub(super) parts: Parts,
    /// The comments after the last statement, with nothing under them.
    pub(super) closing: Statement,
}

impl Document {
    /// Cut up `text`, or `None` when it is not TOML or a node has no id.
    pub(super) fn read(text: &str) -> Option<Self> {
        let mut text = text.to_string();
        if !text.ends_with('\n') {
            text.push('\n');
        }
        let document = toml_edit::Document::parse(text.as_str()).ok()?;
        let mut places = Vec::new();
        place_table(document.as_table(), &[], &[], &mut places)?;
        places.sort_by_key(|place| place.end);

        let mut parts = Parts::new();
        let mut start = 0;
        for place in places {
            let line_end = text[place.end..].find('\n').map_or(text.len(), |at| place.end + at + 1);
            let statement = Statement::cut(&text[start..line_end], place.end - start);
            insert(&mut parts, &place.table, place.key, statement);
            start = line_end;
        }
        Some(Self {
            parts,
            closing: Statement {
                comments: text[start..].to_string(),
                ..Statement::default()
            },
        })
    }
}

/// Where a statement ends in the text, and which part of the file it is.
struct Place {
    end: usize,
    /// The tables that hold it, outermost first.
    table: Vec<Key>,
    key: Key,
}

/// Place everything in `table`, which lies at `path` below the last of
/// `holders`, the closest table that has a header.
fn place_table(table: &toml_edit::Table, holders: &[Key], path: &[String], places: &mut Vec<Place>) -> Option<()> {
    for (name, item) in table.iter() {
        let path = [path, &[name.to_string()]].concat();
        match item {
            toml_edit::Item::None => {}
            toml_edit::Item::Value(value) => places.push(Place {
                end: value.span()?.end,
                table: holders.to_vec(),
                key: Key::Value(path),
            }),
            toml_edit::Item::Table(table) if table.is_implicit() || table.is_dotted() => {
                place_table(table, holders, &path, places)?;
            }
            toml_edit::Item::Table(table) => place_headed(table, holders, Key::Table(path), places)?,
            toml_edit::Item::ArrayOfTables(nodes) if holders.is_empty() && path == ["node"] => {
                for node in nodes {
                    let id = node.get("id")?.as_str()?.parse().ok()?;
                    place_headed(node, holders, Key::Node(id), places)?;
                }
            }
            toml_edit::Item::ArrayOfTables(elements) => {
                let mut inside = Vec::new();
                for element in elements {
                    place_headed(element, holders, Key::Table(path.clone()), &mut inside)?;
                }
                places.extend(inside.into_iter().map(|place| Place {
                    end: place.end,
                    table: holders.to_vec(),
                    key: Key::Table(path.clone()),
                }));
            }
        }
    }
    Some(())
}

/// Place a table that has a header line, and everything in it.
fn place_headed(table: &toml_edit::Table, holders: &[Key], key: Key, places: &mut Vec<Place>) -> Option<()> {
    let holders = [holders, &[key]].concat();
    places.push(Place {
        end: table.span()?.end,
        table: holders.clone(),
        key: Key::Header,
    });
    place_table(table, &holders, &[], places)
}

/// Put a statement under the tables that hold it. One whose key is there
/// already is a further line of the same array of tables.
fn insert(parts: &mut Parts, table: &[Key], key: Key, statement: Statement) {
    if let Some((holder, inner)) = table.split_first() {
        let at = parts.iter().rposition(|(key, _)| key == holder).unwrap_or_else(|| {
            parts.push((holder.clone(), Part::Table(Parts::new())));
            parts.len() - 1
        });
        if let Part::Table(held) = &mut parts[at].1 {
            insert(held, inner, key, statement);
        }
        return;
    }
    match parts.iter_mut().rfind(|(held, _)| *held == key) {
        Some((_, Part::Statement(array))) => {
            array.body = [&array.line(), statement.comments.as_str(), &statement.body].concat();
            array.line_end = statement.line_end;
        }
        _ => parts.push((key, Part::Statement(statement))),
    }
}
