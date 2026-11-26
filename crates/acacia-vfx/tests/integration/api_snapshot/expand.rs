//! A small `macro_rules!` expander, enough for the crate's own item macros:
//! one or more arms whose matchers use `ident`, `literal`, `tt` and
//! comma-terminated `ty`/`expr`/`path`/`meta` fragments, and one level of
//! `$(...)*` repetition. The emitter components are generated this way, so
//! without it their methods would be missing from the snapshot.

use std::collections::HashMap;

use proc_macro2::{Delimiter, Group, Ident, TokenStream, TokenTree};

/// One element of an arm's matcher.
enum Frag {
    /// A token the input must repeat exactly.
    Token(String),
    /// A delimited group whose contents match `frags`.
    Group(Delimiter, Vec<Frag>),
    /// `$name:kind`.
    Var(String, String),
    /// `$( frags ) sep? op`.
    Repeat(Vec<Frag>, Option<String>),
}

/// What a matcher bound: single fragments and, per repeated variable, one
/// fragment per repetition.
#[derive(Default)]
struct Bindings {
    single: HashMap<String, TokenStream>,
    repeated: HashMap<String, Vec<TokenStream>>,
}

pub struct MacroRules {
    arms: Vec<(Vec<Frag>, TokenStream)>,
}

impl MacroRules {
    /// The arms of a `macro_rules!` body.
    pub fn parse(body: TokenStream) -> Self {
        let tokens: Vec<TokenTree> = body.into_iter().collect();
        let mut arms = Vec::new();
        let mut i = 0;
        while i < tokens.len() {
            let TokenTree::Group(matcher) = &tokens[i] else {
                panic!(
                    "macro arm should start with a matcher group, found {}",
                    tokens[i]
                );
            };
            let TokenTree::Group(transcriber) = &tokens[i + 3] else {
                panic!("macro arm should have a transcriber group after `=>`");
            };
            arms.push((parse_matcher(matcher.stream()), transcriber.stream()));
            i += 4;
            if matches!(tokens.get(i), Some(TokenTree::Punct(p)) if p.as_char() == ';') {
                i += 1;
            }
        }
        Self { arms }
    }

    /// The tokens one invocation expands to.
    pub fn expand(&self, name: &str, input: TokenStream, defining_crate: &str) -> TokenStream {
        let input: Vec<TokenTree> = input.into_iter().collect();
        for (matcher, transcriber) in &self.arms {
            let mut bindings = Bindings::default();
            if match_all(matcher, &input, &mut bindings) {
                return transcribe(
                    transcriber.clone(),
                    &bindings.single,
                    &bindings.repeated,
                    defining_crate,
                );
            }
        }
        panic!(
            "no arm of `{name}!` matches `{}`",
            TokenStream::from_iter(input)
        );
    }
}

fn parse_matcher(stream: TokenStream) -> Vec<Frag> {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    let mut frags = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            TokenTree::Punct(p) if p.as_char() == '$' => match &tokens[i + 1] {
                TokenTree::Ident(name) => {
                    let TokenTree::Ident(kind) = &tokens[i + 3] else {
                        panic!("`${name}` in a matcher needs a fragment kind");
                    };
                    frags.push(Frag::Var(name.to_string(), kind.to_string()));
                    i += 4;
                }
                TokenTree::Group(group) => {
                    let inner = parse_matcher(group.stream());
                    let (sep, consumed) = repeat_operator(&tokens[i + 2..]);
                    frags.push(Frag::Repeat(inner, sep));
                    i += 2 + consumed;
                }
                other => panic!("unexpected `${other}` in a matcher"),
            },
            TokenTree::Group(group) => {
                frags.push(Frag::Group(
                    group.delimiter(),
                    parse_matcher(group.stream()),
                ));
                i += 1;
            }
            other => {
                frags.push(Frag::Token(other.to_string()));
                i += 1;
            }
        }
    }
    frags
}

/// The separator of a repetition and how many tokens it and the operator take.
fn repeat_operator(rest: &[TokenTree]) -> (Option<String>, usize) {
    let is_op =
        |t: &TokenTree| matches!(t, TokenTree::Punct(p) if matches!(p.as_char(), '*' | '+' | '?'));
    if is_op(&rest[0]) {
        (None, 1)
    } else {
        (Some(rest[0].to_string()), 2)
    }
}

fn match_all(frags: &[Frag], input: &[TokenTree], bindings: &mut Bindings) -> bool {
    match match_frags(frags, input, bindings) {
        Some(used) => used == input.len(),
        None => false,
    }
}

/// Match `frags` against a prefix of `input`; the length of the prefix.
fn match_frags(frags: &[Frag], input: &[TokenTree], bindings: &mut Bindings) -> Option<usize> {
    let mut at = 0;
    for (index, frag) in frags.iter().enumerate() {
        match frag {
            Frag::Token(text) => {
                if input.get(at)?.to_string() != *text {
                    return None;
                }
                at += 1;
            }
            Frag::Group(delimiter, inner) => {
                let TokenTree::Group(group) = input.get(at)? else {
                    return None;
                };
                let tokens: Vec<TokenTree> = group.stream().into_iter().collect();
                if group.delimiter() != *delimiter || !match_all(inner, &tokens, bindings) {
                    return None;
                }
                at += 1;
            }
            Frag::Var(name, kind) => {
                let len = fragment_len(kind, &input[at..], frags.get(index + 1))?;
                let tokens = TokenStream::from_iter(input[at..at + len].iter().cloned());
                bindings.single.insert(name.clone(), tokens);
                at += len;
            }
            Frag::Repeat(inner, sep) => loop {
                let mut one = Bindings::default();
                let Some(len) = match_frags(inner, &input[at..], &mut one) else {
                    break;
                };
                if len == 0 {
                    break;
                }
                at += len;
                for (name, tokens) in one.single {
                    bindings.repeated.entry(name).or_default().push(tokens);
                }
                match sep {
                    Some(sep) if input.get(at).is_some_and(|t| t.to_string() == *sep) => at += 1,
                    Some(_) => break,
                    None => {}
                }
            },
        }
    }
    Some(at)
}

/// How many tokens a `kind` fragment takes from `input`, given the matcher
/// element that follows it.
fn fragment_len(kind: &str, input: &[TokenTree], next: Option<&Frag>) -> Option<usize> {
    match kind {
        "ident" => matches!(input.first()?, TokenTree::Ident(_)).then_some(1),
        "literal" => matches!(input.first()?, TokenTree::Literal(_)).then_some(1),
        "tt" => input.first().map(|_| 1),
        _ => {
            // Up to the next literal token of the matcher, outside `<...>`.
            let stop = match next {
                Some(Frag::Token(text)) => Some(text.as_str()),
                _ => None,
            };
            let mut depth = 0i32;
            let mut len = 0;
            for token in input {
                if let TokenTree::Punct(p) = token {
                    match p.as_char() {
                        '<' => depth += 1,
                        '>' if depth > 0 => depth -= 1,
                        _ => {}
                    }
                }
                if depth == 0 && stop.is_some_and(|stop| token.to_string() == stop) {
                    break;
                }
                len += 1;
            }
            (len > 0).then_some(len)
        }
    }
}

fn transcribe(
    stream: TokenStream,
    single: &HashMap<String, TokenStream>,
    repeated: &HashMap<String, Vec<TokenStream>>,
    defining_crate: &str,
) -> TokenStream {
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            TokenTree::Punct(p) if p.as_char() == '$' => {
                match &tokens[i + 1] {
                    TokenTree::Ident(name) if name == "crate" => {
                        out.push(TokenTree::Ident(Ident::new(defining_crate, name.span())));
                        i += 2;
                    }
                    TokenTree::Ident(name) => {
                        let bound = single
                            .get(&name.to_string())
                            .unwrap_or_else(|| panic!("`${name}` is not bound"));
                        // A single token splices as itself, so a nested
                        // invocation can match it as an `ident`.
                        let mut tokens = bound.clone().into_iter();
                        match (tokens.next(), tokens.next()) {
                            (Some(only), None) => out.push(only),
                            _ => out
                                .push(TokenTree::Group(Group::new(Delimiter::None, bound.clone()))),
                        }
                        i += 2;
                    }
                    TokenTree::Group(group) => {
                        let (sep, consumed) = repeat_operator(&tokens[i + 2..]);
                        let count = repetitions(group.stream(), repeated);
                        for n in 0..count {
                            if n > 0
                                && let Some(sep) = &sep
                            {
                                out.extend(sep.parse::<TokenStream>().unwrap());
                            }
                            let mut one = single.clone();
                            for (name, values) in repeated {
                                one.insert(name.clone(), values[n].clone());
                            }
                            out.extend(transcribe(group.stream(), &one, repeated, defining_crate));
                        }
                        i += 2 + consumed;
                    }
                    other => panic!("unexpected `${other}` in a transcriber"),
                }
            }
            TokenTree::Group(group) => {
                let inner = transcribe(group.stream(), single, repeated, defining_crate);
                let mut copy = Group::new(group.delimiter(), inner);
                copy.set_span(group.span());
                out.push(TokenTree::Group(copy));
                i += 1;
            }
            other => {
                out.push(other.clone());
                i += 1;
            }
        }
    }
    TokenStream::from_iter(out)
}

/// How many times a transcriber repetition runs: the length of the repeated
/// variables it names.
fn repetitions(stream: TokenStream, repeated: &HashMap<String, Vec<TokenStream>>) -> usize {
    let mut count = 0;
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    for pair in tokens.windows(2) {
        if let (TokenTree::Punct(p), TokenTree::Ident(name)) = (&pair[0], &pair[1])
            && p.as_char() == '$'
            && let Some(values) = repeated.get(&name.to_string())
        {
            count = count.max(values.len());
        }
    }
    for token in tokens {
        if let TokenTree::Group(group) = token {
            count = count.max(repetitions(group.stream(), repeated));
        }
    }
    count
}
