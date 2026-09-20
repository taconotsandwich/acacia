use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
enum CfgExpr {
    Atom(String),
    All(Vec<Self>),
    Any(Vec<Self>),
    Not(Box<Self>),
}

impl CfgExpr {
    fn collect_atoms(&self, atoms: &mut BTreeSet<String>) {
        match self {
            Self::Atom(atom) if atom != "test" => {
                atoms.insert(atom.clone());
            }
            Self::Atom(_) => {}
            Self::All(children) | Self::Any(children) => {
                for child in children {
                    child.collect_atoms(atoms);
                }
            }
            Self::Not(child) => child.collect_atoms(atoms),
        }
    }

    fn evaluate(&self, values: &BTreeMap<String, bool>) -> bool {
        match self {
            Self::Atom(atom) if atom == "test" => false,
            Self::Atom(atom) => values.get(atom).copied().unwrap_or(true),
            Self::All(children) => children.iter().all(|child| child.evaluate(values)),
            Self::Any(children) => children.iter().any(|child| child.evaluate(values)),
            Self::Not(child) => !child.evaluate(values),
        }
    }

    fn can_be_true_in_production(&self) -> bool {
        let mut atoms = BTreeSet::new();
        self.collect_atoms(&mut atoms);
        if atoms.len() > 16 {
            return true;
        }
        let atoms = atoms.into_iter().collect::<Vec<_>>();
        (0..1usize << atoms.len()).any(|assignment| {
            let values = atoms
                .iter()
                .enumerate()
                .map(|(index, atom)| (atom.clone(), assignment & (1 << index) != 0))
                .collect();
            self.evaluate(&values)
        })
    }

    fn requires_test(&self) -> bool {
        !self.can_be_true_in_production()
    }
}

fn starts_with(tokens: &[String], expected: &[&str]) -> bool {
    tokens
        .iter()
        .take(expected.len())
        .map(String::as_str)
        .eq(expected.iter().copied())
}

fn parse_cfg(tokens: &[String], cursor: &mut usize) -> CfgExpr {
    let atom_start = *cursor;
    let Some(name) = tokens.get(*cursor).map(String::as_str) else {
        return CfgExpr::Atom("<unknown>".to_string());
    };
    *cursor += 1;
    if tokens.get(*cursor).is_none_or(|token| token != "(") {
        while tokens
            .get(*cursor)
            .is_some_and(|token| !matches!(token.as_str(), "," | ")"))
        {
            *cursor += 1;
        }
        let end = *cursor;
        return CfgExpr::Atom(tokens[atom_start..end].join(""));
    }

    *cursor += 1;
    let mut arguments = Vec::new();
    while tokens.get(*cursor).is_some_and(|token| token != ")") {
        arguments.push(parse_cfg(tokens, cursor));
        if tokens.get(*cursor).is_some_and(|token| token == ",") {
            *cursor += 1;
        }
    }
    if tokens.get(*cursor).is_some_and(|token| token == ")") {
        *cursor += 1;
    }
    match name {
        "all" => CfgExpr::All(arguments),
        "any" => CfgExpr::Any(arguments),
        "not" if arguments.len() == 1 => CfgExpr::Not(Box::new(
            arguments.into_iter().next().expect("one argument"),
        )),
        "cfg" if arguments.len() == 1 => arguments.into_iter().next().expect("one argument"),
        _ => CfgExpr::Atom(format!("{name}(opaque)")),
    }
}

fn skip_meta(tokens: &[String], cursor: &mut usize) {
    let mut delimiters = Vec::new();
    while let Some(token) = tokens.get(*cursor).map(String::as_str) {
        if delimiters.is_empty() && matches!(token, "," | ")") {
            return;
        }
        match token {
            "(" => delimiters.push(")"),
            "[" => delimiters.push("]"),
            "{" => delimiters.push("}"),
            _ if delimiters.last().is_some_and(|close| *close == token) => {
                delimiters.pop();
            }
            _ => {}
        }
        *cursor += 1;
    }
}

fn parse_cfg_attr(tokens: &[String], cursor: &mut usize) -> CfgExpr {
    *cursor += 1;
    if tokens.get(*cursor).is_none_or(|token| token != "(") {
        skip_meta(tokens, cursor);
        return CfgExpr::Atom("<unknown-cfg-attr>".to_string());
    }
    *cursor += 1;
    let condition = parse_cfg(tokens, cursor);
    let mut constraints = Vec::new();
    while tokens.get(*cursor).is_some_and(|token| token != ")") {
        if tokens.get(*cursor).is_some_and(|token| token == ",") {
            *cursor += 1;
            continue;
        }
        let payload = match tokens.get(*cursor).map(String::as_str) {
            Some("cfg") => parse_cfg(tokens, cursor),
            Some("cfg_attr") => parse_cfg_attr(tokens, cursor),
            _ => {
                skip_meta(tokens, cursor);
                continue;
            }
        };
        constraints.push(CfgExpr::Any(vec![
            CfgExpr::Not(Box::new(condition.clone())),
            payload,
        ]));
    }
    if tokens.get(*cursor).is_some_and(|token| token == ")") {
        *cursor += 1;
    }
    CfgExpr::All(constraints)
}

pub(super) fn attributes_require_test(attributes: &[String]) -> bool {
    let mut constraints = Vec::new();
    let mut index = 0usize;
    while index < attributes.len() {
        let bracket = if starts_with(&attributes[index..], &["#", "["]) {
            index + 1
        } else if starts_with(&attributes[index..], &["#", "!", "["]) {
            index + 2
        } else {
            index += 1;
            continue;
        };
        let meta = bracket + 1;
        match attributes.get(meta).map(String::as_str) {
            Some("cfg") if attributes.get(meta + 1).is_some_and(|token| token == "(") => {
                let mut cursor = meta + 2;
                constraints.push(parse_cfg(attributes, &mut cursor));
            }
            Some("cfg_attr") if attributes.get(meta + 1).is_some_and(|token| token == "(") => {
                let mut cursor = meta;
                constraints.push(parse_cfg_attr(attributes, &mut cursor));
            }
            _ => {}
        }
        let mut depth = 1usize;
        index = bracket + 1;
        while index < attributes.len() && depth > 0 {
            match attributes[index].as_str() {
                "[" => depth += 1,
                "]" => depth -= 1,
                _ => {}
            }
            index += 1;
        }
    }
    !constraints.is_empty() && CfgExpr::All(constraints).requires_test()
}

pub(super) fn test_only_cfg(attribute: &[String]) -> bool {
    if !starts_with(attribute, &["#", "[", "cfg", "("]) {
        return false;
    }
    let mut cursor = 4;
    parse_cfg(attribute, &mut cursor).requires_test()
}

pub(super) fn inactive_production_cfg_attr(attribute: &[String]) -> bool {
    if !starts_with(attribute, &["#", "[", "cfg_attr", "("]) {
        return false;
    }
    let mut cursor = 4;
    parse_cfg(attribute, &mut cursor).requires_test()
}

pub(super) fn active_cfg_attr_requires_test(attribute: &[String]) -> bool {
    if !starts_with(attribute, &["#", "[", "cfg_attr", "("]) {
        return false;
    }
    let mut cursor = 2;
    parse_cfg_attr(attribute, &mut cursor).requires_test()
}

#[test]
fn active_cfg_attr_constraints_follow_non_test_semantics() {
    let tokens = |source: &str| super::source_contract::rust_lexemes(source);
    assert!(active_cfg_attr_requires_test(&tokens(
        "#[cfg_attr(not(test), cfg(test))]"
    )));
    assert!(active_cfg_attr_requires_test(&tokens(
        "#[cfg_attr(not(test), cfg_attr(not(test), cfg(test)))]"
    )));
    assert!(!active_cfg_attr_requires_test(&tokens(
        "#[cfg_attr(test, cfg(test))]"
    )));
    assert!(!active_cfg_attr_requires_test(&tokens(
        "#[cfg_attr(feature = \"optional\", cfg(test))]"
    )));
}
