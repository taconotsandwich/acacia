use acacia_script_fields::reference_table::table_tail::ReferenceTableError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PreparedTransactionError {
    #[error(transparent)]
    Reference(#[from] ReferenceTableError),
    #[error("a new reference table can only be prepared for a script source")]
    NewTableRequiresScriptSource,
    #[error("the staged mark/sweep plan has already been derived")]
    SweepAlreadyStaged,
    #[error("the prepared plan has not staged mark/sweep")]
    SweepNotStaged,
    #[error("the prepared plan has already been fetched")]
    PlanAlreadyFetched,
    #[error("the prepared plan must be fetched before commit validation")]
    PlanNotFetched,
    #[error("the prepared plan must be fully validated before commit")]
    PlanNotReady,
    #[error("prepared plan digest does not match")]
    PlanDigestMismatch,
    #[error("prepared retirement acknowledgement digest does not match")]
    RetirementDigestMismatch,
    #[error("prepared plan expected {expected} validated retirements, got {actual}")]
    RetirementCountMismatch { expected: usize, actual: usize },
    #[error("prepared plan expected {expected} adoption handles, got {actual}")]
    HandleCountMismatch { expected: usize, actual: usize },
    #[error("invalid or aliased adoption handle {handle:#018x} for local RID {local_id}")]
    InvalidAdoptionHandle { local_id: u32, handle: u64 },
    #[error("commit handle identity does not match adopted local RID {local_id}")]
    AdoptionIdentityMismatch { local_id: u32 },
    #[error("adopted local RID {local_id} already has a different handle")]
    HandleAlreadyInstalled { local_id: u32 },
    #[error("detached local RID {0} does not fit the nonzero packet u32 identity space")]
    LocalIdOutOfRange(u64),
    #[error("detached adoption local RID is duplicated")]
    DuplicateLocalId,
    #[error("staged adoption RID {reference_id} is absent from its table")]
    MissingStagedAdoption { reference_id: u64 },
    #[error("canonical transaction digest length {0} exceeds u32")]
    DigestLengthOutOfRange(usize),
    #[error("prepared transaction targets an existing table, not a new table")]
    ExpectedNewTable,
}
