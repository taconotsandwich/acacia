use std::collections::BTreeSet;

use acacia_validation::{ActionBinding, ActionDisposition, EvidenceDefinitionId};

const CATALOG_EVIDENCE: &str = include_str!("registry/catalog_evidence.tsv");
const STEP_BINDINGS: &str = include_str!("registry/step_bindings.tsv");
const ACTION_BINDINGS: &str = include_str!("registry/action_bindings.tsv");

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CatalogEvidenceRecord {
    pub(crate) id: EvidenceDefinitionId,
    pub(crate) environment: &'static str,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StepBindingRecord {
    pub(crate) step_id: &'static str,
    pub(crate) evidence_id: EvidenceDefinitionId,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ActionBindingRecord {
    pub(crate) category: &'static str,
    pub(crate) action: &'static str,
    pub(crate) binding: ActionBinding,
}

pub(crate) fn catalog_evidence_records() -> Result<Vec<CatalogEvidenceRecord>, String> {
    parse_catalog_evidence(CATALOG_EVIDENCE)
}

pub(crate) fn step_binding_records() -> Result<Vec<StepBindingRecord>, String> {
    parse_step_bindings(STEP_BINDINGS)
}

pub(crate) fn action_binding_records() -> Result<Vec<ActionBindingRecord>, String> {
    parse_action_bindings(ACTION_BINDINGS)
}

pub(crate) fn parse_catalog_evidence(
    source: &'static str,
) -> Result<Vec<CatalogEvidenceRecord>, String> {
    let mut ids = BTreeSet::new();
    let mut records = Vec::new();
    for (index, line) in nonempty_lines(source).enumerate() {
        let fields = line.split('\t').collect::<Vec<_>>();
        let [id, domain, environment] = fields.as_slice() else {
            return Err(format!(
                "catalog evidence row {} must have three tab-separated fields",
                index + 1
            ));
        };
        validate_label("catalog evidence domain", domain)?;
        validate_label("catalog evidence environment", environment)?;
        let derived_domain = formal_evidence_domain(id).map_err(|error| {
            format!(
                "invalid catalog evidence domain identity on row {}: {error}",
                index + 1
            )
        })?;
        if *domain != derived_domain {
            return Err(format!(
                "catalog evidence `{id}` declares domain `{domain}`, but its ID derives exact domain `{derived_domain}`"
            ));
        }
        let id = EvidenceDefinitionId::parse(*id).map_err(|error| {
            format!("invalid catalog evidence ID on row {}: {error}", index + 1)
        })?;
        if !ids.insert(id.clone()) {
            return Err(format!("duplicate catalog evidence definition `{id}`"));
        }
        records.push(CatalogEvidenceRecord { id, environment });
    }
    if records.is_empty() {
        return Err("catalog evidence registry is empty".to_owned());
    }
    Ok(records)
}

pub(super) fn formal_evidence_domain(id: &str) -> Result<&str, String> {
    let mut segments = id.split('.');
    match (segments.next(), segments.next(), segments.next()) {
        (Some("formal"), Some(domain), Some(_)) if !domain.is_empty() => Ok(domain),
        _ => Err(format!(
            "catalog evidence ID `{id}` must have exact `formal.<domain>.<identity>` form"
        )),
    }
}

pub(crate) fn parse_step_bindings(source: &'static str) -> Result<Vec<StepBindingRecord>, String> {
    let mut steps = BTreeSet::new();
    let mut records = Vec::new();
    for (index, line) in nonempty_lines(source).enumerate() {
        let fields = line.split('\t').collect::<Vec<_>>();
        let [step_id, evidence_id] = fields.as_slice() else {
            return Err(format!(
                "step binding row {} must have two tab-separated fields",
                index + 1
            ));
        };
        validate_binding_id("verifier step", step_id)?;
        if !steps.insert(*step_id) {
            return Err(format!(
                "duplicate formal verifier step binding `{step_id}`"
            ));
        }
        let evidence_id = EvidenceDefinitionId::parse(*evidence_id)
            .map_err(|error| format!("invalid step evidence ID on row {}: {error}", index + 1))?;
        records.push(StepBindingRecord {
            step_id,
            evidence_id,
        });
    }
    if records.is_empty() {
        return Err("formal verifier step registry is empty".to_owned());
    }
    Ok(records)
}

pub(crate) fn parse_action_bindings(
    source: &'static str,
) -> Result<Vec<ActionBindingRecord>, String> {
    let mut action_ids = BTreeSet::new();
    let mut displays = BTreeSet::new();
    let mut records = Vec::new();
    for (index, line) in nonempty_lines(source).enumerate() {
        let fields = line.split('\t').collect::<Vec<_>>();
        let [category, action, action_id, disposition, evidence] = fields.as_slice() else {
            return Err(format!(
                "action binding row {} must have five tab-separated fields",
                index + 1
            ));
        };
        validate_label("action category", category)?;
        validate_label("action display", action)?;
        validate_binding_id("action", action_id)?;
        if !displays.insert((*category, *action)) {
            return Err(format!(
                "duplicate formal action display binding `{category}/{action}`"
            ));
        }
        if !action_ids.insert(*action_id) {
            return Err(format!("duplicate formal action ID `{action_id}`"));
        }
        let disposition = parse_disposition(disposition)?;
        let evidence_ids = if *evidence == "-" {
            Vec::new()
        } else {
            evidence
                .split(';')
                .map(EvidenceDefinitionId::parse)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| {
                    format!("invalid action evidence ID on row {}: {error}", index + 1)
                })?
        };
        let unique = evidence_ids.iter().collect::<BTreeSet<_>>();
        if unique.len() != evidence_ids.len() {
            return Err(format!(
                "action `{action_id}` repeats an evidence definition"
            ));
        }
        if evidence_ids.windows(2).any(|pair| pair[0] > pair[1]) {
            return Err(format!(
                "action `{action_id}` evidence definitions must be sorted by ID"
            ));
        }
        records.push(ActionBindingRecord {
            category,
            action,
            binding: ActionBinding {
                action_id: (*action_id).to_owned(),
                disposition,
                evidence_ids,
            },
        });
    }
    if records.is_empty() {
        return Err("formal action registry is empty".to_owned());
    }
    Ok(records)
}

fn nonempty_lines(source: &'static str) -> impl Iterator<Item = &'static str> {
    source.lines().filter(|line| !line.trim().is_empty())
}

fn parse_disposition(value: &str) -> Result<ActionDisposition, String> {
    match value {
        "covered" => Ok(ActionDisposition::Covered),
        "deferred" => Ok(ActionDisposition::Deferred),
        "not-implemented" => Ok(ActionDisposition::NotImplemented),
        other => Err(format!("unknown formal action disposition `{other}`")),
    }
}

fn validate_binding_id(kind: &str, value: &str) -> Result<(), String> {
    let segments = value.split('.').collect::<Vec<_>>();
    let valid = segments.len() >= 2 && segments.iter().all(|segment| valid_segment(segment));
    valid
        .then_some(())
        .ok_or_else(|| format!("invalid formal {kind} ID `{value}`"))
}

fn validate_label(field: &str, value: &str) -> Result<(), String> {
    (!value.trim().is_empty() && !value.contains('\0'))
        .then_some(())
        .ok_or_else(|| format!("{field} is empty or contains NUL"))
}

fn valid_segment(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    !bytes.is_empty()
        && is_lowercase_alphanumeric(bytes[0])
        && is_lowercase_alphanumeric(bytes[bytes.len() - 1])
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

fn is_lowercase_alphanumeric(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit()
}
