use std::{fmt, num::NonZeroUsize, str::FromStr};

use cucumber::gherkin::Scenario;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ScenarioId(String);

impl ScenarioId {
    pub fn parse(value: impl Into<String>) -> Result<Self, String> {
        let value = value.into();
        if !valid_case_id(&value) {
            return Err(format!(
                "malformed scenario ID `{value}`; expected nonempty lowercase kebab-case"
            ));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ScenarioId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for ScenarioId {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ScenarioCaseId(String);

impl ScenarioCaseId {
    pub fn parse(value: impl Into<String>) -> Result<Self, String> {
        let value = value.into();
        if !valid_case_id(&value) {
            return Err(format!(
                "malformed Scenario Outline case ID `{value}`; expected nonempty lowercase \
                 kebab-case"
            ));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ScenarioCaseId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for ScenarioCaseId {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioCaseMetadata {
    case_id: ScenarioCaseId,
    row_ordinal: NonZeroUsize,
}

impl ScenarioCaseMetadata {
    pub(crate) fn new(case_id: ScenarioCaseId, row_ordinal: usize) -> Result<Self, String> {
        let row_ordinal =
            NonZeroUsize::new(row_ordinal).ok_or_else(|| "Scenario Outline row ordinal must be positive".to_owned())?;
        Ok(Self { case_id, row_ordinal })
    }

    #[must_use]
    pub const fn case_id(&self) -> &ScenarioCaseId {
        &self.case_id
    }

    #[must_use]
    pub const fn row_ordinal(&self) -> usize {
        self.row_ordinal.get()
    }
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ScenarioExecutionId {
    scenario_id: ScenarioId,
    case_id: Option<ScenarioCaseId>,
}

impl ScenarioExecutionId {
    #[must_use]
    pub const fn ordinary(scenario_id: ScenarioId) -> Self {
        Self {
            scenario_id,
            case_id: None,
        }
    }

    #[must_use]
    pub const fn outline(scenario_id: ScenarioId, case_id: ScenarioCaseId) -> Self {
        Self {
            scenario_id,
            case_id: Some(case_id),
        }
    }

    #[must_use]
    pub const fn scenario_id(&self) -> &ScenarioId {
        &self.scenario_id
    }

    #[must_use]
    pub const fn case_id(&self) -> Option<&ScenarioCaseId> {
        self.case_id.as_ref()
    }
}

impl fmt::Display for ScenarioExecutionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.scenario_id)?;
        if let Some(case_id) = &self.case_id {
            write!(formatter, "[{case_id}]")?;
        }
        Ok(())
    }
}

pub fn runtime_scenario_execution_id(scenario: &Scenario) -> Result<ScenarioExecutionId, String> {
    let scenario_id = runtime_scenario_id(&scenario.tags)?;
    match scenario.keyword.trim() {
        "Scenario" => {
            if !scenario.examples.is_empty() {
                return Err(format!(
                    "runtime `Scenario` `{scenario_id}` must not declare Examples; use \
                     `Scenario Outline`"
                ));
            }
            Ok(ScenarioExecutionId::ordinary(scenario_id))
        }
        "Scenario Outline" => {
            if scenario.examples.is_empty() {
                return Err(format!(
                    "runtime scenario `{scenario_id}` is an unexpanded Scenario Outline"
                ));
            }
            let case_id = expanded_case_id(scenario, &scenario_id)?;
            Ok(ScenarioExecutionId::outline(scenario_id, case_id))
        }
        keyword => Err(format!(
            "runtime scenario `{scenario_id}` uses noncanonical keyword `{keyword}`; expected \
             `Scenario` or `Scenario Outline`"
        )),
    }
}

fn runtime_scenario_id(tags: &[String]) -> Result<ScenarioId, String> {
    let ids = tags
        .iter()
        .filter_map(|tag| tag.strip_prefix("scenario:"))
        .collect::<Vec<_>>();
    let [id] = ids.as_slice() else {
        return Err(format!(
            "runtime scenario must carry exactly one scenario ID, found {}",
            ids.len()
        ));
    };
    ScenarioId::parse(*id).map_err(|error| format!("runtime scenario ID `{id}` is invalid: {error}"))
}

fn expanded_case_id(scenario: &Scenario, scenario_id: &ScenarioId) -> Result<ScenarioCaseId, String> {
    let [examples] = scenario.examples.as_slice() else {
        return Err(format!(
            "runtime Scenario Outline `{scenario_id}` must carry exactly one expanded Examples \
             row, found {} tables",
            scenario.examples.len()
        ));
    };
    let Some(minimum_row_line) = examples.position.line.checked_add(2) else {
        return Err(format!(
            "runtime Scenario Outline `{scenario_id}` has an invalid Examples position"
        ));
    };
    if scenario.position.line < minimum_row_line {
        return Err(format!(
            "runtime Scenario Outline `{scenario_id}` was not expanded to an Examples row"
        ));
    }
    let table = examples
        .table
        .as_ref()
        .ok_or_else(|| format!("runtime Scenario Outline `{scenario_id}` has no expanded Examples table"))?;
    let [header, row] = table.rows.as_slice() else {
        return Err(format!(
            "runtime Scenario Outline `{scenario_id}` must carry one expanded Examples row, \
             found {} table rows including the header",
            table.rows.len()
        ));
    };
    if row.len() != header.len() {
        return Err(format!(
            "runtime Scenario Outline `{scenario_id}` Examples row has {} cells but its header \
             has {}",
            row.len(),
            header.len()
        ));
    }
    let case_columns = header
        .iter()
        .enumerate()
        .filter_map(|(index, name)| (name == "case_id").then_some(index))
        .collect::<Vec<_>>();
    let [case_column] = case_columns.as_slice() else {
        return Err(format!(
            "runtime Scenario Outline `{scenario_id}` Examples header must contain exactly one \
             `case_id` column"
        ));
    };
    ScenarioCaseId::parse(row[*case_column].clone())
        .map_err(|error| format!("runtime Scenario Outline `{scenario_id}`: {error}"))
}

pub(crate) fn valid_case_id(value: &str) -> bool {
    value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && value.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}
