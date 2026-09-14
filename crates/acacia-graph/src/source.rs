use std::collections::BTreeMap;
use std::ops::Range;
use std::str::FromStr;

mod empty_arrays;
mod splices;

use acacia_api_desc::DescriptorRef;
use serde::{Deserialize, Serialize};
use toml_edit::{Document, Item};

use crate::{
    validate_core_result, EdgeId, GraphDocument, GraphEdge, GraphElementId, GraphGroup, GraphId,
    GraphNode, GraphNote, GraphValidationError, GraphVariable, GroupId, NodeId, NoteId,
    OpaqueTable, PortId, PropertyMap, VariableId, GRAPH_SCHEMA, GRAPH_SOURCE_TYPE,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceSpan(pub Range<usize>);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GraphSourceIndex {
    pub header: Option<SourceSpan>,
    pub header_values: BTreeMap<String, SourceSpan>,
    pub settings: BTreeMap<acacia_api_desc::DescriptorKey, SourceSpan>,
    pub extensions: Option<SourceSpan>,
    pub nodes: BTreeMap<NodeId, SourceSpan>,
    pub ports: BTreeMap<PortId, SourceSpan>,
    pub edges: BTreeMap<EdgeId, SourceSpan>,
    pub variables: BTreeMap<VariableId, SourceSpan>,
    pub groups: BTreeMap<GroupId, SourceSpan>,
    pub notes: BTreeMap<NoteId, SourceSpan>,
}

impl GraphSourceIndex {
    pub fn element(&self, element: GraphElementId) -> Option<&SourceSpan> {
        match element {
            GraphElementId::Node(id) => self.nodes.get(&id),
            GraphElementId::Port(id) => self.ports.get(&id),
            GraphElementId::Edge(id) => self.edges.get(&id),
            GraphElementId::Variable(id) => self.variables.get(&id),
            GraphElementId::Group(id) => self.groups.get(&id),
            GraphElementId::Note(id) => self.notes.get(&id),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphSourceSplice {
    pub range: Range<usize>,
    pub replacement: Vec<u8>,
}

impl GraphSourceSplice {
    pub fn new(range: Range<usize>, replacement: impl Into<Vec<u8>>) -> Self {
        Self {
            range,
            replacement: replacement.into(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GraphSourceEditError {
    #[error("Graph source element {0:?} is not indexed")]
    MissingElement(GraphElementId),
    #[error("Graph source splice range {start}..{end} exceeds source length {source_len}")]
    InvalidRange {
        start: usize,
        end: usize,
        source_len: usize,
    },
    #[error("Graph source splices overlap or have an ambiguous shared insertion offset")]
    OverlappingSplices,
    #[error(transparent)]
    InvalidCandidate(#[from] GraphSourceError),
}

#[derive(Debug, thiserror::Error)]
pub enum GraphDocumentApplyError {
    #[error("cannot splice an invalid Graph document: {0}")]
    InvalidDocument(GraphValidationError),
    #[error("Graph source has no indexed span for {kind} {id}")]
    MissingSpan { kind: &'static str, id: String },
    #[error("Graph source has no indexed '{0}' header value")]
    MissingHeader(&'static str),
    #[error("failed to serialize changed Graph block: {0}")]
    Encode(#[from] toml::ser::Error),
    #[error(transparent)]
    Edit(#[from] GraphSourceEditError),
    #[error("spliced Graph source reparsed but did not reproduce the candidate model")]
    CandidateMismatch,
}

/// A batch of surgical source edits. Splices are applied from the end of the
/// file to the beginning, then the complete candidate is parsed and core
/// validated before it can become a new source document.
pub struct GraphSourceEdit<'a> {
    source: &'a GraphSourceDocument,
    splices: Vec<GraphSourceSplice>,
}

impl<'a> GraphSourceEdit<'a> {
    fn new(source: &'a GraphSourceDocument) -> Self {
        Self {
            source,
            splices: Vec::new(),
        }
    }

    pub fn splice(&mut self, range: Range<usize>, replacement: impl Into<Vec<u8>>) -> &mut Self {
        self.splices
            .push(GraphSourceSplice::new(range, replacement));
        self
    }

    pub fn replace_block(
        &mut self,
        element: GraphElementId,
        replacement: impl Into<Vec<u8>>,
    ) -> Result<&mut Self, GraphSourceEditError> {
        let span = self
            .source
            .index
            .element(element)
            .ok_or(GraphSourceEditError::MissingElement(element))?;
        Ok(self.splice(span.0.clone(), replacement))
    }

    pub fn remove_block(
        &mut self,
        element: GraphElementId,
    ) -> Result<&mut Self, GraphSourceEditError> {
        self.replace_block(element, Vec::new())
    }

    pub fn append_block(&mut self, block: impl Into<Vec<u8>>) -> &mut Self {
        let end = self.source.original.len();
        self.splice(end..end, block)
    }

    pub fn splices(&self) -> &[GraphSourceSplice] {
        &self.splices
    }

    pub fn candidate_bytes(&self) -> Result<Vec<u8>, GraphSourceEditError> {
        let mut splices = self.splices.clone();
        for splice in &splices {
            if splice.range.start > splice.range.end
                || splice.range.end > self.source.original.len()
            {
                return Err(GraphSourceEditError::InvalidRange {
                    start: splice.range.start,
                    end: splice.range.end,
                    source_len: self.source.original.len(),
                });
            }
        }
        splices.sort_by_key(|splice| (splice.range.start, splice.range.end));
        for pair in splices.windows(2) {
            let first = &pair[0].range;
            let second = &pair[1].range;
            let ambiguous_insertions =
                first.is_empty() && second.is_empty() && first.start == second.start;
            if first.end > second.start || ambiguous_insertions {
                return Err(GraphSourceEditError::OverlappingSplices);
            }
        }

        let mut candidate = self.source.original.clone();
        for splice in splices.into_iter().rev() {
            candidate.splice(splice.range, splice.replacement);
        }
        Ok(candidate)
    }

    pub fn commit(self) -> Result<GraphSourceDocument, GraphSourceEditError> {
        let candidate = self.candidate_bytes()?;
        Ok(GraphSourceDocument::parse(&candidate)?)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GraphSourceError {
    #[error("Graph source is not valid UTF-8")]
    Utf8(#[from] std::str::Utf8Error),
    #[error("failed to parse Graph TOML syntax: {0}")]
    Syntax(#[from] toml_edit::TomlError),
    #[error("failed to decode Graph source: {0}")]
    Decode(#[from] toml::de::Error),
    #[error("source type must be '{GRAPH_SOURCE_TYPE}', got '{actual}'")]
    WrongType { actual: String },
    #[error("Graph schema must be '{GRAPH_SCHEMA}', got '{actual}'")]
    WrongSchema { actual: String },
    #[error(transparent)]
    Validation(#[from] GraphValidationError),
    #[error("failed to encode Graph source: {0}")]
    Encode(#[from] toml::ser::Error),
}

/// Parsed typed model plus the untouched source representation used for exact
/// source fidelity and future surgical splices.
#[derive(Debug, Clone)]
pub struct GraphSourceDocument {
    original: Vec<u8>,
    syntax: Document<String>,
    graph: GraphDocument,
    index: GraphSourceIndex,
}

impl GraphSourceDocument {
    pub fn parse(bytes: &[u8]) -> Result<Self, GraphSourceError> {
        let source = std::str::from_utf8(bytes)?;
        let syntax = Document::parse(source.to_string())?;
        let envelope: GraphEnvelope = toml::from_str(source)?;
        if envelope.type_name != GRAPH_SOURCE_TYPE {
            return Err(GraphSourceError::WrongType {
                actual: envelope.type_name,
            });
        }
        if envelope.schema != GRAPH_SCHEMA {
            return Err(GraphSourceError::WrongSchema {
                actual: envelope.schema,
            });
        }
        let graph = envelope.into_graph();
        validate_core_result(&graph)?;
        let index = GraphSourceIndex::scan(&syntax, source);
        Ok(Self {
            original: bytes.to_vec(),
            syntax,
            graph,
            index,
        })
    }

    pub fn parse_str(source: &str) -> Result<Self, GraphSourceError> {
        Self::parse(source.as_bytes())
    }

    pub fn from_graph(graph: GraphDocument) -> Result<Self, GraphSourceError> {
        validate_core_result(&graph)?;
        let envelope = GraphEnvelope::from_graph(graph);
        let mut source = toml::to_string_pretty(&envelope)?;
        if !source.ends_with('\n') {
            source.push('\n');
        }
        Self::parse(source.as_bytes())
    }

    /// Exact original bytes. Merely opening/parsing a source never reformats it.
    pub fn source_bytes(&self) -> &[u8] {
        &self.original
    }

    pub fn source_text(&self) -> &str {
        // Construction accepts only valid UTF-8.
        std::str::from_utf8(&self.original).expect("validated Graph source UTF-8")
    }

    pub fn syntax(&self) -> &Document<String> {
        &self.syntax
    }

    pub fn graph(&self) -> &GraphDocument {
        &self.graph
    }

    pub fn into_graph(self) -> GraphDocument {
        self.graph
    }

    pub fn index(&self) -> &GraphSourceIndex {
        &self.index
    }

    pub fn edit(&self) -> GraphSourceEdit<'_> {
        GraphSourceEdit::new(self)
    }

    pub fn canonical_bytes(&self) -> Result<Vec<u8>, GraphSourceError> {
        Ok(Self::from_graph(self.graph.clone())?.original)
    }

    /// Surgically project a validated candidate model back into this source.
    ///
    /// Existing blocks are compared by stable id. Only changed/removed blocks
    /// are replaced, new blocks are appended at a deterministic insertion
    /// point, and the complete result is reparsed and core-validated before it
    /// is returned. Normal authoring therefore preserves comments, formatting,
    /// and unknown data in every untouched block byte-for-byte.
    pub fn apply_document_change(
        &self,
        candidate: &GraphDocument,
    ) -> Result<Self, GraphDocumentApplyError> {
        validate_core_result(candidate).map_err(GraphDocumentApplyError::InvalidDocument)?;

        if let Some(source) = self.without_replaced_empty_arrays(candidate)? {
            return source.apply_document_change(candidate);
        }
        let mut edit = self.edit();
        splices::splice_header_changes(self, candidate, &mut edit)?;
        splices::splice_node_changes(self, candidate, &mut edit)?;
        splices::splice_edge_changes(self, candidate, &mut edit)?;
        splices::splice_variable_changes(self, candidate, &mut edit)?;
        splices::splice_group_changes(self, candidate, &mut edit)?;
        splices::splice_note_changes(self, candidate, &mut edit)?;

        let updated = edit.commit()?;
        if updated.graph() != candidate {
            return Err(GraphDocumentApplyError::CandidateMismatch);
        }
        Ok(updated)
    }
}

impl GraphSourceIndex {
    fn scan(document: &Document<String>, source: &str) -> Self {
        let mut index = Self::default();
        for key in [
            "type",
            "schema",
            "format_version",
            "graph_id",
            "domain",
            "domain_version",
        ] {
            if let Some(span) = document.get(key).and_then(Item::span) {
                index
                    .header_values
                    .insert(key.to_string(), SourceSpan(span));
            }
        }

        if let Some(settings) = document.get("settings").and_then(Item::as_table) {
            for (key, item) in settings.iter() {
                let Ok(key) = key.parse() else { continue };
                if let Some(span) = logical_item_span(source, item) {
                    index.settings.insert(key, SourceSpan(span));
                }
            }
        }
        index.extensions = document
            .get("extensions")
            .and_then(|item| logical_item_span(source, item))
            .map(SourceSpan);

        let mut blocks = Vec::<(&str, usize)>::new();
        if let Some(nodes) = document.get("nodes").and_then(Item::as_array_of_tables) {
            for node in nodes {
                if let Some(start) = table_header_start(source, node) {
                    blocks.push(("node", start));
                }
                if let Some(ports) = node.get("ports").and_then(Item::as_array_of_tables) {
                    for port in ports {
                        if let Some(start) = table_header_start(source, port) {
                            blocks.push(("port", start));
                        }
                    }
                }
            }
        }
        collect_table_starts(document, source, "edges", "edge", &mut blocks);
        collect_table_starts(document, source, "variables", "variable", &mut blocks);
        collect_table_starts(document, source, "groups", "group", &mut blocks);
        collect_table_starts(document, source, "notes", "note", &mut blocks);
        blocks.sort_by_key(|(_, start)| *start);

        for (block_index, (kind, start)) in blocks.iter().copied().enumerate() {
            let end = blocks
                .get(block_index + 1)
                .map(|(_, start)| *start)
                .unwrap_or(source.len());
            let span = SourceSpan(start..end);
            let body = &source[start..end];
            match kind {
                "node" => insert_block_id::<NodeId>(body, span, &mut index.nodes),
                "port" => insert_block_id::<PortId>(body, span, &mut index.ports),
                "edge" => insert_block_id::<EdgeId>(body, span, &mut index.edges),
                "variable" => insert_block_id::<VariableId>(body, span, &mut index.variables),
                "group" => insert_block_id::<GroupId>(body, span, &mut index.groups),
                "note" => insert_block_id::<NoteId>(body, span, &mut index.notes),
                _ => unreachable!("known Graph block kind"),
            }
        }

        let first_block = blocks
            .first()
            .map(|(_, start)| *start)
            .unwrap_or(source.len());
        index.header = Some(SourceSpan(0..first_block));
        index
    }
}

fn collect_table_starts(
    document: &Document<String>,
    source: &str,
    key: &str,
    kind: &'static str,
    blocks: &mut Vec<(&'static str, usize)>,
) {
    let Some(tables) = document.get(key).and_then(Item::as_array_of_tables) else {
        return;
    };
    for table in tables {
        if let Some(start) = table_header_start(source, table) {
            blocks.push((kind, start));
        }
    }
}

fn table_header_start(source: &str, table: &toml_edit::Table) -> Option<usize> {
    let start = table.span()?.start;
    preceding_header_start(source, start)
}

fn preceding_header_start(source: &str, before: usize) -> Option<usize> {
    let before = before.min(source.len());
    let mut line_start = source[..before]
        .rfind('\n')
        .map(|position| position + 1)
        .unwrap_or(0);
    loop {
        let line_end = source[line_start..]
            .find('\n')
            .map(|offset| line_start + offset)
            .unwrap_or(source.len());
        let line = source[line_start..line_end].trim();
        if line.starts_with('[') && line.ends_with(']') {
            return Some(line_start);
        }
        if line_start == 0 {
            break;
        }
        let previous_end = line_start - 1;
        line_start = source[..previous_end]
            .rfind('\n')
            .map(|position| position + 1)
            .unwrap_or(0);
    }
    None
}

fn logical_item_span(source: &str, item: &Item) -> Option<Range<usize>> {
    let raw = item_full_span(item)?;
    let start = match item {
        Item::Table(_) | Item::ArrayOfTables(_) => preceding_header_start(source, raw.start)?,
        Item::Value(_) => raw.start,
        Item::None => return None,
    };
    Some(start..raw.end)
}

fn item_full_span(item: &Item) -> Option<Range<usize>> {
    let mut span = item.span();
    match item {
        Item::Table(table) => {
            for (_, child) in table.iter() {
                merge_span(&mut span, item_full_span(child));
            }
        }
        Item::ArrayOfTables(tables) => {
            for table in tables {
                let child = Item::Table(table.clone());
                merge_span(&mut span, item_full_span(&child));
            }
        }
        Item::Value(_) | Item::None => {}
    }
    span
}

fn merge_span(target: &mut Option<Range<usize>>, candidate: Option<Range<usize>>) {
    let Some(candidate) = candidate else { return };
    match target {
        Some(target) => {
            target.start = target.start.min(candidate.start);
            target.end = target.end.max(candidate.end);
        }
        None => *target = Some(candidate),
    }
}

fn insert_block_id<T: FromStr + Ord>(
    body: &str,
    span: SourceSpan,
    output: &mut BTreeMap<T, SourceSpan>,
) {
    let id = body.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once('=')?;
        if key.trim() != "id" {
            return None;
        }
        value
            .trim()
            .strip_prefix('"')?
            .strip_suffix('"')?
            .parse()
            .ok()
    });
    if let Some(id) = id {
        output.insert(id, span);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GraphEnvelope {
    #[serde(rename = "type")]
    type_name: String,
    schema: String,
    format_version: u32,
    graph_id: GraphId,
    #[serde(with = "crate::descriptor::descriptor_ref_serde")]
    domain: DescriptorRef,
    domain_version: u32,
    #[serde(default)]
    settings: PropertyMap,
    #[serde(default)]
    nodes: Vec<GraphNode>,
    #[serde(default)]
    edges: Vec<GraphEdge>,
    #[serde(default)]
    variables: Vec<GraphVariable>,
    #[serde(default)]
    groups: Vec<GraphGroup>,
    #[serde(default)]
    notes: Vec<GraphNote>,
    #[serde(default)]
    extensions: OpaqueTable,
}

impl GraphEnvelope {
    fn into_graph(self) -> GraphDocument {
        GraphDocument {
            format_version: self.format_version,
            id: self.graph_id,
            domain: self.domain,
            domain_version: self.domain_version,
            settings: self.settings,
            nodes: self.nodes,
            edges: self.edges,
            variables: self.variables,
            groups: self.groups,
            notes: self.notes,
            extensions: self.extensions,
        }
    }

    fn from_graph(graph: GraphDocument) -> Self {
        Self {
            type_name: GRAPH_SOURCE_TYPE.to_string(),
            schema: GRAPH_SCHEMA.to_string(),
            format_version: graph.format_version,
            graph_id: graph.id,
            domain: graph.domain,
            domain_version: graph.domain_version,
            settings: graph.settings,
            nodes: graph.nodes,
            edges: graph.edges,
            variables: graph.variables,
            groups: graph.groups,
            notes: graph.notes,
            extensions: graph.extensions,
        }
    }
}
