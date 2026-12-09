use super::canonical::*;
use cssparser::{ToCss, serialize_identifier, serialize_string};
use std::fmt;

impl fmt::Display for CanonicalSelector {
    fn fmt(&self, dest: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.to_css(dest)
    }
}

impl ToCss for CanonicalSelector {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        write_compounds(&self.compounds, dest, false)?;
        if let Some(pseudo) = self.pseudo {
            pseudo.to_css(dest)?;
            for state in &self.pseudo_states {
                state.to_css(dest)?;
            }
        }
        Ok(())
    }
}

fn write_compounds<W: fmt::Write>(compounds: &[Compound], dest: &mut W, relative: bool) -> fmt::Result {
    for (index, compound) in compounds.iter().enumerate().rev() {
        let is_leading_anchor =
            relative && index + 1 == compounds.len() && compound.simple.as_slice() == [Simple::RelativeAnchor];
        if !is_leading_anchor {
            for simple in &compound.simple {
                simple.to_css(dest)?;
            }
        }
        if index > 0 {
            dest.write_str(match (is_leading_anchor, compounds[index - 1].relation) {
                (true, Some(Relation::Child)) => "> ",
                (true, Some(Relation::Descendant)) => "",
                (true, Some(Relation::NextSibling)) => "+ ",
                (true, Some(Relation::LaterSibling)) => "~ ",
                (false, Some(Relation::Child)) => " > ",
                (false, Some(Relation::Descendant)) => " ",
                (false, Some(Relation::NextSibling)) => " + ",
                (false, Some(Relation::LaterSibling)) => " ~ ",
                (_, None) => return Err(fmt::Error),
            })?;
        }
    }
    Ok(())
}

fn write_selector_list<W: fmt::Write>(selectors: &[CanonicalSelector], dest: &mut W) -> fmt::Result {
    for (index, selector) in selectors.iter().enumerate() {
        if index != 0 {
            dest.write_str(", ")?;
        }
        selector.to_css(dest)?;
    }
    Ok(())
}

impl ToCss for Simple {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        match self {
            Self::Type(name) => serialize_identifier(name, dest),
            Self::Universal => dest.write_str("*"),
            Self::AnyNamespace => dest.write_str("*|"),
            Self::NoNamespace => dest.write_str("|"),
            Self::Id(name) => {
                dest.write_str("#")?;
                serialize_identifier(name, dest)
            }
            Self::Class(name) => {
                dest.write_str(".")?;
                serialize_identifier(name, dest)
            }
            Self::Attribute {
                name,
                wildcard_namespace,
                operation,
            } => {
                dest.write_str("[")?;
                if *wildcard_namespace {
                    dest.write_str("*|")?;
                }
                serialize_identifier(name, dest)?;
                if let AttributeOperation::Value { operator, value, case } = operation {
                    dest.write_str(match operator {
                        AttributeOperator::Equal => "=",
                        AttributeOperator::Includes => "~=",
                        AttributeOperator::DashMatch => "|=",
                        AttributeOperator::Prefix => "^=",
                        AttributeOperator::Substring => "*=",
                        AttributeOperator::Suffix => "$=",
                    })?;
                    serialize_string(value, dest)?;
                    dest.write_str(match case {
                        AttributeCase::Sensitive => "",
                        AttributeCase::ExplicitSensitive => " s",
                        AttributeCase::AsciiInsensitive => " i",
                    })?;
                }
                dest.write_str("]")
            }
            Self::Root => dest.write_str(":root"),
            Self::Empty => dest.write_str(":empty"),
            Self::Scope => dest.write_str(":scope"),
            Self::State(state) => state.to_css(dest),
            Self::Not(nested) => {
                dest.write_str(":not(")?;
                write_selector_list(nested, dest)?;
                dest.write_str(")")
            }
            Self::Is(nested) => {
                dest.write_str(":is(")?;
                write_selector_list(nested, dest)?;
                dest.write_str(")")
            }
            Self::Where(nested) => {
                dest.write_str(":where(")?;
                write_selector_list(nested, dest)?;
                dest.write_str(")")
            }
            Self::Has(nested) => {
                dest.write_str(":has(")?;
                for (index, rel) in nested.iter().enumerate() {
                    if index != 0 {
                        dest.write_str(", ")?;
                    }
                    write_compounds(&rel.selector.compounds, dest, true)?;
                }
                dest.write_str(")")
            }
            Self::Nth { kind, a, b, function } => {
                let name = match (kind, function) {
                    (NthKind::OnlyChild, _) => ":only-child",
                    (NthKind::OnlyOfType, _) => ":only-of-type",
                    (NthKind::Child, false) => ":first-child",
                    (NthKind::LastChild, false) => ":last-child",
                    (NthKind::OfType, false) => ":first-of-type",
                    (NthKind::LastOfType, false) => ":last-of-type",
                    (NthKind::Child, true) => ":nth-child",
                    (NthKind::LastChild, true) => ":nth-last-child",
                    (NthKind::OfType, true) => ":nth-of-type",
                    (NthKind::LastOfType, true) => ":nth-last-of-type",
                };
                dest.write_str(name)?;
                if *function {
                    dest.write_str("(")?;
                    selectors::parser::AnPlusB(*a, *b).to_css(dest)?;
                    dest.write_str(")")?;
                }
                Ok(())
            }
            Self::NthOf { kind, a, b, of } => {
                let name = match kind {
                    NthKind::Child => ":nth-child(",
                    NthKind::LastChild => ":nth-last-child(",
                    NthKind::OnlyChild => ":only-child(",
                    NthKind::OfType => ":nth-of-type(",
                    NthKind::LastOfType => ":nth-last-of-type(",
                    NthKind::OnlyOfType => ":only-of-type(",
                };
                dest.write_str(name)?;
                selectors::parser::AnPlusB(*a, *b).to_css(dest)?;
                dest.write_str(" of ")?;
                write_selector_list(of, dest)?;
                dest.write_str(")")
            }
            Self::RelativeAnchor => Ok(()),
            Self::Invalid(raw) => dest.write_str(raw),
        }
    }
}
