use super::cfg_token_contract::{
    active_cfg_attr_requires_test, attributes_require_test as token_attributes_require_test,
    inactive_production_cfg_attr, test_only_cfg,
};
pub(super) use super::production_modules::rust_sources;
use syn::ext::IdentExt;

pub(super) fn rust_lexemes(source: &str) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index].is_ascii_whitespace() {
            index += 1;
        } else if bytes[index..].starts_with(b"//") {
            index += 2;
            while index < bytes.len() && bytes[index] != b'\n' {
                index += 1;
            }
        } else if bytes[index..].starts_with(b"/*") {
            index += 2;
            let mut depth = 1;
            while index < bytes.len() && depth > 0 {
                if bytes[index..].starts_with(b"/*") {
                    depth += 1;
                    index += 2;
                } else if bytes[index..].starts_with(b"*/") {
                    depth -= 1;
                    index += 2;
                } else {
                    index += 1;
                }
            }
        } else if let Some((prefix, hashes)) = raw_string_prefix(&bytes[index..]) {
            let start = index;
            index += prefix;
            while index < bytes.len() {
                if bytes[index] == b'"'
                    && bytes[index + 1..]
                        .iter()
                        .take(hashes)
                        .all(|byte| *byte == b'#')
                    && bytes.len().saturating_sub(index + 1) >= hashes
                {
                    index += hashes + 1;
                    break;
                }
                index += 1;
            }
            tokens.push(source[start..index].to_string());
        } else if bytes[index..].starts_with(b"r#")
            && bytes
                .get(index + 2)
                .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_')
        {
            index += 2;
            let start = index;
            index += 1;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
            {
                index += 1;
            }
            tokens.push(source[start..index].to_string());
        } else if bytes[index] == b'"' {
            let start = index;
            index = quoted_literal_end(bytes, index + 1, b'"');
            tokens.push(source[start..index].to_string());
        } else if bytes[index] == b'\'' && char_literal_end(bytes, index).is_some() {
            let start = index;
            index = char_literal_end(bytes, index).expect("checked char literal");
            tokens.push(source[start..index].to_string());
        } else if bytes[index].is_ascii_alphabetic() || bytes[index] == b'_' {
            let start = index;
            index += 1;
            while index < bytes.len()
                && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_')
            {
                index += 1;
            }
            tokens.push(source[start..index].to_string());
        } else {
            tokens.push((bytes[index] as char).to_string());
            index += 1;
        }
    }
    tokens
}

fn raw_string_prefix(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut index = if bytes.starts_with(b"br") {
        2
    } else if bytes.starts_with(b"r") {
        1
    } else {
        return None;
    };
    let hash_start = index;
    while bytes.get(index) == Some(&b'#') {
        index += 1;
    }
    (bytes.get(index) == Some(&b'"')).then_some((index + 1, index - hash_start))
}

fn quoted_literal_end(bytes: &[u8], mut index: usize, quote: u8) -> usize {
    while index < bytes.len() {
        if bytes[index] == b'\\' {
            index = (index + 2).min(bytes.len());
        } else if bytes[index] == quote {
            return index + 1;
        } else {
            index += 1;
        }
    }
    index
}

fn char_literal_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut index = start + 1;
    if bytes.get(index) == Some(&b'\\') {
        index += 2;
    } else {
        index += 1;
    }
    (bytes.get(index) == Some(&b'\'')).then_some(index + 1)
}

fn attribute_end(tokens: &[String], start: usize) -> usize {
    bracketed_attribute_end(tokens, start + 1)
}

fn bracketed_attribute_end(tokens: &[String], bracket: usize) -> usize {
    let mut end = bracket + 1;
    let mut brackets = 1usize;
    while end < tokens.len() && brackets > 0 {
        match tokens[end].as_str() {
            "[" => brackets += 1,
            "]" => brackets -= 1,
            _ => {}
        }
        end += 1;
    }
    end
}

fn enclosing_brace(tokens: &[String], index: usize) -> Option<usize> {
    let mut depth = 0usize;
    for index in (0..index).rev() {
        match tokens[index].as_str() {
            "}" => depth += 1,
            "{" if depth == 0 => return Some(index),
            "{" => depth -= 1,
            _ => {}
        }
    }
    None
}

fn closing_brace(tokens: &[String], open: usize) -> usize {
    let mut depth = 1usize;
    for index in open + 1..tokens.len() {
        match tokens[index].as_str() {
            "{" => depth += 1,
            "}" => {
                depth -= 1;
                if depth == 0 {
                    return index;
                }
            }
            _ => {}
        }
    }
    tokens.len()
}

fn attributed_item_end(tokens: &[String], mut cursor: usize) -> usize {
    while tokens.get(cursor).is_some_and(|token| token == "#")
        && tokens.get(cursor + 1).is_some_and(|token| token == "[")
    {
        cursor = attribute_end(tokens, cursor);
    }
    let mut parentheses = 0usize;
    let mut brackets = 0usize;
    let mut angles = 0usize;
    let mut nested_braces = 0usize;
    while cursor < tokens.len() {
        match tokens[cursor].as_str() {
            "(" => parentheses += 1,
            ")" => parentheses = parentheses.saturating_sub(1),
            "[" => brackets += 1,
            "]" => brackets = brackets.saturating_sub(1),
            "<" if parentheses == 0 && brackets == 0 && nested_braces == 0 => angles += 1,
            ">" if parentheses == 0
                && brackets == 0
                && nested_braces == 0
                && angles > 0
                && tokens
                    .get(cursor.wrapping_sub(1))
                    .is_none_or(|token| token != "-") =>
            {
                angles -= 1
            }
            ";" if parentheses == 0 && brackets == 0 && nested_braces == 0 => return cursor + 1,
            "," if parentheses == 0 && brackets == 0 && angles == 0 && nested_braces == 0 => {
                return cursor + 1
            }
            "{" if parentheses == 0 && brackets == 0 && angles == 0 => {
                let mut braces = 1usize;
                cursor += 1;
                while cursor < tokens.len() && braces > 0 {
                    match tokens[cursor].as_str() {
                        "{" => braces += 1,
                        "}" => braces -= 1,
                        _ => {}
                    }
                    cursor += 1;
                }
                if tokens
                    .get(cursor)
                    .is_some_and(|token| matches!(token.as_str(), ";" | ","))
                {
                    cursor += 1;
                }
                return cursor;
            }
            "{" => nested_braces += 1,
            "}" if nested_braces > 0 => nested_braces -= 1,
            _ => {}
        }
        cursor += 1;
    }
    cursor
}

fn macro_body_mask(tokens: &[String]) -> Vec<bool> {
    let mut masked = vec![false; tokens.len()];
    for bang in 1..tokens.len().saturating_sub(1) {
        if tokens[bang] != "!"
            || !tokens[bang - 1]
                .chars()
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        {
            continue;
        }
        let (open, close) = match tokens[bang + 1].as_str() {
            "(" => ("(", ")"),
            "[" => ("[", "]"),
            "{" => ("{", "}"),
            _ => continue,
        };
        let mut depth = 1usize;
        let mut cursor = bang + 2;
        while cursor < tokens.len() && depth > 0 {
            masked[cursor] = true;
            if tokens[cursor] == open {
                depth += 1;
            } else if tokens[cursor] == close {
                depth -= 1;
            }
            cursor += 1;
        }
    }
    masked
}

pub(super) fn production_tokens(source: &str) -> Vec<String> {
    let tokens = rust_lexemes(source);
    let macro_bodies = macro_body_mask(&tokens);
    let mut excluded = vec![false; tokens.len()];
    let mut index = 0;
    while index < tokens.len() {
        if macro_bodies[index] {
            index += 1;
            continue;
        }
        if tokens[index] == "#"
            && tokens.get(index + 1).is_some_and(|token| token == "!")
            && tokens.get(index + 2).is_some_and(|token| token == "[")
        {
            let mut end = index;
            while tokens.get(end).is_some_and(|token| token == "#")
                && tokens.get(end + 1).is_some_and(|token| token == "!")
                && tokens.get(end + 2).is_some_and(|token| token == "[")
            {
                end = bracketed_attribute_end(&tokens, end + 2);
            }
            if token_attributes_require_test(&tokens[index..end]) {
                if let Some(open) = enclosing_brace(&tokens, index) {
                    let close = closing_brace(&tokens, open);
                    excluded[index..close].fill(true);
                    index = close;
                    continue;
                }
                excluded[index..].fill(true);
                break;
            }
            excluded[index..end].fill(true);
            index = end;
            continue;
        }
        if tokens[index] == "#" && tokens.get(index + 1).is_some_and(|token| token == "[") {
            let mut attributes_end = index;
            while tokens.get(attributes_end).is_some_and(|token| token == "#")
                && tokens
                    .get(attributes_end + 1)
                    .is_some_and(|token| token == "[")
            {
                attributes_end = attribute_end(&tokens, attributes_end);
            }
            if token_attributes_require_test(&tokens[index..attributes_end]) {
                let item_end = attributed_item_end(&tokens, attributes_end);
                excluded[index..item_end].fill(true);
                index = item_end;
                continue;
            }
            let end = attribute_end(&tokens, index);
            if active_cfg_attr_requires_test(&tokens[index..end]) {
                let item_end = attributed_item_end(&tokens, end);
                excluded[index..item_end].fill(true);
                index = item_end;
                continue;
            }
            if inactive_production_cfg_attr(&tokens[index..end]) {
                excluded[index..end].fill(true);
                index = end;
                continue;
            }
            if test_only_cfg(&tokens[index..end]) {
                let item_end = attributed_item_end(&tokens, end);
                excluded[index..item_end].fill(true);
                index = item_end;
                continue;
            }
        }
        index += 1;
    }
    tokens
        .into_iter()
        .zip(excluded)
        .filter_map(|(token, excluded)| (!excluded).then_some(token))
        .collect()
}

pub(super) fn has_sequence(tokens: &[String], expected: &[&str]) -> bool {
    tokens.windows(expected.len()).any(|window| {
        window
            .iter()
            .map(String::as_str)
            .eq(expected.iter().copied())
    })
}

pub(super) fn count_sequence(tokens: &[String], expected: &[&str]) -> usize {
    tokens
        .windows(expected.len())
        .filter(|window| {
            window
                .iter()
                .map(String::as_str)
                .eq(expected.iter().copied())
        })
        .count()
}

fn strip_parenthesized_type(mut tokens: &[String]) -> &[String] {
    loop {
        if tokens.len() < 2 || tokens.first().is_none_or(|token| token != "(") {
            return tokens;
        }
        let mut depth = 0usize;
        let mut closes_at_end = false;
        for (index, token) in tokens.iter().enumerate() {
            match token.as_str() {
                "(" => depth += 1,
                ")" => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        closes_at_end = index + 1 == tokens.len();
                        break;
                    }
                }
                _ => {}
            }
        }
        if !closes_at_end {
            return tokens;
        }
        tokens = &tokens[1..tokens.len() - 1];
    }
}

pub(super) fn constructor_reference_count(tokens: &[String], owner: &str, method: &str) -> usize {
    let direct = count_sequence(tokens, &[owner, ":", ":", method]);
    let qualified = tokens.iter().enumerate().filter(|(close, token)| {
        if *token != ">"
            || tokens.get(*close + 1).is_none_or(|token| token != ":")
            || tokens.get(*close + 2).is_none_or(|token| token != ":")
            || tokens.get(*close + 3).is_none_or(|token| token != method)
        {
            return false;
        }
        let mut depth = 1usize;
        let mut open = None;
        for index in (0..*close).rev() {
            match tokens[index].as_str() {
                ">" => depth += 1,
                "<" => {
                    depth -= 1;
                    if depth == 0 {
                        open = Some(index);
                        break;
                    }
                }
                _ => {}
            }
        }
        let Some(open) = open else {
            return false;
        };
        if open >= 2 && tokens[open - 2] == ":" && tokens[open - 1] == ":" {
            return false;
        }
        let inner = &tokens[open + 1..*close];
        let mut angles = 0usize;
        let type_end = inner
            .iter()
            .position(|token| match token.as_str() {
                "<" => {
                    angles += 1;
                    false
                }
                ">" => {
                    angles = angles.saturating_sub(1);
                    false
                }
                "as" if angles == 0 => true,
                _ => false,
            })
            .unwrap_or(inner.len());
        strip_parenthesized_type(&inner[..type_end])
            .last()
            .is_some_and(|token| token == owner)
    });
    direct + qualified.count()
}

pub(super) fn declaration_mentions(tokens: &[String], keyword: &str, owner: &str) -> bool {
    tokens.iter().enumerate().any(|(index, token)| {
        if token != keyword
            || (keyword == "static" && tokens.get(index.wrapping_sub(1)).is_some_and(|t| t == "'"))
        {
            return false;
        }
        let end = tokens[index..]
            .iter()
            .position(|token| token == ";")
            .map_or(tokens.len(), |end| index + end);
        let declaration = &tokens[index..end];
        declaration.iter().any(|token| token == owner)
            && declaration
                .iter()
                .any(|token| token == if keyword == "type" { "=" } else { ":" })
    })
}

fn use_statements(tokens: &[String]) -> Vec<(usize, &[String])> {
    let macro_bodies = macro_body_mask(tokens);
    tokens
        .iter()
        .enumerate()
        .filter_map(|(index, token)| {
            (token == "use" && !macro_bodies[index]).then(|| {
                let end = tokens[index..]
                    .iter()
                    .position(|token| token == ";")
                    .map_or(tokens.len(), |end| index + end);
                (index, &tokens[index..end])
            })
        })
        .collect()
}

fn visibility_before_parenthesis(tokens: &[String], use_index: usize) -> bool {
    if use_index < 2 || tokens[use_index - 1] != ")" {
        return false;
    }
    let mut depth = 1usize;
    for index in (0..use_index - 1).rev() {
        match tokens[index].as_str() {
            ")" => depth += 1,
            "(" => {
                depth -= 1;
                if depth == 0 {
                    return index > 0 && tokens[index - 1] == "pub";
                }
            }
            _ => {}
        }
    }
    false
}

fn imported_subject_before<'a>(statement: &'a [String], index: usize) -> Option<&'a str> {
    statement[..index].iter().rev().find_map(|token| {
        let token = token.as_str();
        (token
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
            && !matches!(token, "use" | "crate" | "super" | "self"))
        .then_some(token)
    })
}

fn use_tree_mentions_resource(tree: &syn::UseTree, resources: &[&str]) -> bool {
    match tree {
        syn::UseTree::Path(path) => {
            resources.contains(&path.ident.unraw().to_string().as_str())
                || use_tree_mentions_resource(&path.tree, resources)
        }
        syn::UseTree::Name(name) => resources.contains(&name.ident.unraw().to_string().as_str()),
        syn::UseTree::Rename(rename) => {
            resources.contains(&rename.ident.unraw().to_string().as_str())
                || resources.contains(&rename.rename.unraw().to_string().as_str())
        }
        syn::UseTree::Group(group) => group
            .items
            .iter()
            .any(|tree| use_tree_mentions_resource(tree, resources)),
        syn::UseTree::Glob(_) => false,
    }
}

fn use_tree_has_compatibility(
    tree: &syn::UseTree,
    resources: &[&str],
    resource_prefix: bool,
) -> bool {
    match tree {
        syn::UseTree::Path(path) => use_tree_has_compatibility(
            &path.tree,
            resources,
            resource_prefix || resources.contains(&path.ident.unraw().to_string().as_str()),
        ),
        syn::UseTree::Rename(rename) => {
            resource_prefix
                || resources.contains(&rename.ident.unraw().to_string().as_str())
                || resources.contains(&rename.rename.unraw().to_string().as_str())
        }
        syn::UseTree::Glob(_) => resource_prefix,
        syn::UseTree::Group(group) => group
            .items
            .iter()
            .any(|tree| use_tree_has_compatibility(tree, resources, resource_prefix)),
        syn::UseTree::Name(_) => false,
    }
}

pub(super) fn use_is_compatibility(tokens: &[String], owners: &[&str], modules: &[&str]) -> bool {
    use_statements(tokens)
        .into_iter()
        .any(|(use_index, statement)| {
            let resources = owners.iter().chain(modules).copied().collect::<Vec<_>>();
            let public = tokens
                .get(use_index.wrapping_sub(1))
                .is_some_and(|token| token == "pub")
                || visibility_before_parenthesis(tokens, use_index);
            let source = format!("{};", statement.join(" ").replace(": :", "::"));
            let item = syn::parse_str::<syn::ItemUse>(&source)
                .unwrap_or_else(|error| panic!("parse use contract `{source}`: {error}"));
            (public && use_tree_mentions_resource(&item.tree, &resources))
                || use_tree_has_compatibility(&item.tree, &resources, false)
        })
}

pub(super) fn aliases_trait(tokens: &[String], traits: &[&str]) -> bool {
    use_statements(tokens).into_iter().any(|(_, statement)| {
        statement.iter().enumerate().any(|(index, token)| {
            token == "as"
                && imported_subject_before(statement, index)
                    .is_some_and(|subject| traits.contains(&subject))
        })
    })
}

pub(super) fn macro_body_mentions(tokens: &[String], name: &str, needles: &[&str]) -> bool {
    tokens.iter().enumerate().any(|(index, token)| {
        if token != name || tokens.get(index + 1).is_none_or(|token| token != "!") {
            return false;
        }
        let Some(open) = tokens.get(index + 2).map(String::as_str) else {
            return false;
        };
        let close = match open {
            "{" => "}",
            "(" => ")",
            "[" => "]",
            _ => return false,
        };
        let mut depth = 1usize;
        let mut end = index + 3;
        while end < tokens.len() && depth > 0 {
            if tokens[end] == open {
                depth += 1;
            } else if tokens[end] == close {
                depth -= 1;
            }
            end += 1;
        }
        tokens[index + 3..end.saturating_sub(1)]
            .iter()
            .any(|token| needles.contains(&token.as_str()))
    })
}
