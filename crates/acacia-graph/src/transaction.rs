use serde::{Deserialize, Serialize};

use crate::command::apply_command;
use crate::{
    GraphChangeSet, GraphCommand, GraphCommandError, GraphCommandOutcome, GraphDocument,
    GraphValidationError, TransactionId, validate_core_result,
};

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CoalesceKey(Option<String>);

impl CoalesceKey {
    pub const fn none() -> Self {
        Self(None)
    }

    pub fn named(value: impl Into<String>) -> Result<Self, CoalesceKeyError> {
        let value = value.into();
        if value.is_empty() {
            return Err(CoalesceKeyError::Empty);
        }
        if value.trim() != value {
            return Err(CoalesceKeyError::Whitespace(value));
        }
        if value.chars().any(char::is_control) {
            return Err(CoalesceKeyError::ControlCharacter(value));
        }
        Ok(Self(Some(value)))
    }

    pub fn as_str(&self) -> Option<&str> {
        self.0.as_deref()
    }

    pub fn is_none(&self) -> bool {
        self.0.is_none()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CoalesceKeyError {
    #[error("coalesce key cannot be empty")]
    Empty,
    #[error("coalesce key contains leading or trailing whitespace: {0}")]
    Whitespace(String),
    #[error("coalesce key contains a control character: {0}")]
    ControlCharacter(String),
}

pub struct GraphTransactionBuilder<'a> {
    document: &'a GraphDocument,
    revision: u64,
    label: String,
    coalesce: CoalesceKey,
    transaction: TransactionId,
}

impl<'a> GraphTransactionBuilder<'a> {
    pub fn coalesce(mut self, coalesce: CoalesceKey) -> Self {
        self.coalesce = coalesce;
        self
    }

    pub fn transaction_id(mut self, transaction: TransactionId) -> Self {
        self.transaction = transaction;
        self
    }

    pub fn begin(self) -> Result<GraphTransaction, GraphTransactionError> {
        GraphTransaction::from_builder(self)
    }
}

pub struct GraphTransaction {
    transaction: TransactionId,
    label: String,
    coalesce: CoalesceKey,
    revision_before: u64,
    before: GraphDocument,
    candidate: GraphDocument,
    commands: Vec<GraphCommand>,
}

impl GraphTransaction {
    pub fn builder<'a>(
        document: &'a GraphDocument,
        revision: u64,
        label: impl Into<String>,
    ) -> GraphTransactionBuilder<'a> {
        GraphTransactionBuilder {
            document,
            revision,
            label: label.into(),
            coalesce: CoalesceKey::none(),
            transaction: TransactionId::new(),
        }
    }

    pub fn begin(
        document: &GraphDocument,
        revision: u64,
        label: impl Into<String>,
        coalesce: CoalesceKey,
    ) -> Result<Self, GraphTransactionError> {
        Self::builder(document, revision, label)
            .coalesce(coalesce)
            .begin()
    }

    fn from_builder(builder: GraphTransactionBuilder<'_>) -> Result<Self, GraphTransactionError> {
        validate_core_result(builder.document)
            .map_err(GraphTransactionError::InvalidStartingDocument)?;
        Ok(Self {
            transaction: builder.transaction,
            label: builder.label,
            coalesce: builder.coalesce,
            revision_before: builder.revision,
            before: builder.document.clone(),
            candidate: builder.document.clone(),
            commands: Vec::new(),
        })
    }

    pub fn id(&self) -> TransactionId {
        self.transaction
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn coalesce_key(&self) -> &CoalesceKey {
        &self.coalesce
    }

    pub fn revision_before(&self) -> u64 {
        self.revision_before
    }

    pub fn commands(&self) -> &[GraphCommand] {
        &self.commands
    }

    pub fn preview_document(&self) -> &GraphDocument {
        &self.candidate
    }

    pub fn apply(
        &mut self,
        command: GraphCommand,
    ) -> Result<GraphCommandOutcome, GraphTransactionError> {
        let mut outcomes = self.apply_all([command])?;
        Ok(outcomes.remove(0))
    }

    /// Apply a command batch atomically. Commands may temporarily depend on
    /// elements created earlier in the same batch; only the complete candidate
    /// is core-validated. Any command or validation error leaves the current
    /// preview and command list unchanged.
    pub fn apply_all(
        &mut self,
        commands: impl IntoIterator<Item = GraphCommand>,
    ) -> Result<Vec<GraphCommandOutcome>, GraphTransactionError> {
        let commands = commands.into_iter().collect::<Vec<_>>();
        let mut candidate = self.candidate.clone();
        let mut outcomes = Vec::with_capacity(commands.len());
        for (offset, command) in commands.iter().enumerate() {
            let index = self.commands.len() + offset;
            let outcome = apply_command(&mut candidate, command, self.transaction, index)
                .map_err(|source| GraphTransactionError::Command { index, source })?;
            outcomes.push(outcome);
        }
        validate_core_result(&candidate).map_err(GraphTransactionError::InvalidCandidate)?;
        self.candidate = candidate;
        self.commands.extend(commands);
        Ok(outcomes)
    }

    pub fn preview(&self) -> GraphPreview<'_> {
        GraphPreview {
            document: &self.candidate,
            changes: GraphChangeSet::between(
                self.transaction,
                self.revision_before,
                self.revision_before,
                &self.before,
                &self.candidate,
            ),
        }
    }

    pub fn cancel(self) -> GraphCancelled {
        GraphCancelled {
            transaction: self.transaction,
            label: self.label,
            revision: self.revision_before,
            document: self.before,
        }
    }

    pub fn commit(self) -> Result<GraphCommit, GraphTransactionError> {
        validate_core_result(&self.candidate).map_err(GraphTransactionError::InvalidCandidate)?;
        if self.before == self.candidate {
            return Err(GraphTransactionError::NoChanges);
        }
        let revision_after = self
            .revision_before
            .checked_add(1)
            .ok_or(GraphTransactionError::RevisionOverflow)?;
        let changes = GraphChangeSet::between(
            self.transaction,
            self.revision_before,
            revision_after,
            &self.before,
            &self.candidate,
        );
        Ok(GraphCommit {
            transaction: self.transaction,
            label: self.label,
            coalesce: self.coalesce,
            revision_before: self.revision_before,
            revision_after,
            before: self.before,
            after: self.candidate,
            commands: self.commands,
            changes,
        })
    }
}

pub struct GraphPreview<'a> {
    document: &'a GraphDocument,
    changes: GraphChangeSet,
}

impl<'a> GraphPreview<'a> {
    pub fn document(&self) -> &'a GraphDocument {
        self.document
    }

    pub fn changes(&self) -> &GraphChangeSet {
        &self.changes
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphCancelled {
    pub transaction: TransactionId,
    pub label: String,
    pub revision: u64,
    document: GraphDocument,
}

impl GraphCancelled {
    pub fn document(&self) -> &GraphDocument {
        &self.document
    }

    pub fn into_document(self) -> GraphDocument {
        self.document
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphCommit {
    pub transaction: TransactionId,
    pub label: String,
    pub coalesce: CoalesceKey,
    pub revision_before: u64,
    pub revision_after: u64,
    before: GraphDocument,
    after: GraphDocument,
    commands: Vec<GraphCommand>,
    changes: GraphChangeSet,
}

impl GraphCommit {
    pub fn before(&self) -> &GraphDocument {
        &self.before
    }

    pub fn after(&self) -> &GraphDocument {
        &self.after
    }

    pub fn commands(&self) -> &[GraphCommand] {
        &self.commands
    }

    pub fn changes(&self) -> &GraphChangeSet {
        &self.changes
    }

    pub fn undo_document(&self) -> GraphDocument {
        self.before.clone()
    }

    pub fn redo_document(&self) -> GraphDocument {
        self.after.clone()
    }

    pub fn into_after(self) -> GraphDocument {
        self.after
    }

    pub fn can_coalesce_with(&self, next: &Self) -> bool {
        !self.coalesce.is_none()
            && self.coalesce == next.coalesce
            && self.revision_after == next.revision_before
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GraphTransactionError {
    #[error("cannot begin transaction from an invalid Graph document: {0}")]
    InvalidStartingDocument(GraphValidationError),
    #[error("Graph command {index} failed: {source}")]
    Command {
        index: usize,
        #[source]
        source: GraphCommandError,
    },
    #[error("Graph transaction candidate violates core invariants: {0}")]
    InvalidCandidate(GraphValidationError),
    #[error("Graph transaction has no authored changes")]
    NoChanges,
    #[error("Graph revision overflow")]
    RevisionOverflow,
}
