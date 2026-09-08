use super::canonical::*;
use cssparser::{serialize_identifier, serialize_string, ToCss};
use std::fmt;

impl fmt::Display for CanonicalSelector {
    fn fmt(&self, dest: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.to_css(dest)
    }
}

impl ToCss for CanonicalSelector {
    fn to_css<W: fmt::Write>(&self, dest: &mut W) -> fmt::Result {
        for (index, compound) in self.compounds.iter().enumerate().rev() {
            for simple in &compound.simple {
                simple.to_css(dest)?;
            }
            if index > 0 {
                dest.write_str(match self.compounds[index - 1].relation {
                    Some(Relation::Child) => " > ",
                    Some(Relation::Descendant) => " ",
                    Some(Relation::NextSibling) => " + ",
                    Some(Relation::LaterSibling) => " ~ ",
                    None => return Err(fmt::Error),
                })?;
            }
        }
        if let Some(pseudo) = self.pseudo {
            pseudo.to_css(dest)?;
        }
        Ok(())
    }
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
                if let AttributeOperation::Value {
                    operator,
                    value,
                    case,
                } = operation
                {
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
                for (index, selector) in nested.iter().enumerate() {
                    if index != 0 {
                        dest.write_str(", ")?;
                    }
                    selector.to_css(dest)?;
                }
                dest.write_str(")")
            }
            Self::Nth {
                kind,
                a,
                b,
                function,
            } => {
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
        }
    }
}
