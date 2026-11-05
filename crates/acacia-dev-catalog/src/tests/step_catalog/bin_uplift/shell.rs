//! The commands a shell script or recipe body runs, as far as a binary's
//! place can depend on them: each simple command's words, with the
//! positional arguments and the variables it exports expanded, the `case`
//! arm the arguments select, every branch of anything else, and the
//! commands of each command substitution and of each call to a function the
//! script defines. A variable the script does not set expands to `<$name>`,
//! a substitution to `<$(command)>`. An `exec` that runs whenever the script
//! does ends it.

use std::collections::BTreeMap;

/// A command and the environment it runs with: `Some` for a variable set,
/// `None` for one removed.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Command {
    pub(super) env: BTreeMap<String, Option<String>>,
    pub(super) words: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Token {
    Word(String),
    /// `;`, `&` or a line end: one command ends.
    End,
    /// `&&` or `||`: one command ends, and the next may not run.
    AndOr,
    /// `;;`, which ends a `case` arm.
    ArmEnd,
    Close,
}

/// An expanded word that came from `"$@"`: each argument, not one word.
const ALL_ARGUMENTS: &str = "\u{0}@";

/// What `$PWD` expands to: the workspace root, where every step starts.
const ROOT: &str = "\u{0}.";

/// The commands `text` runs when started with `args`, under `env`.
pub(super) fn commands(
    text: &str,
    args: &[String],
    env: &BTreeMap<String, Option<String>>,
) -> Result<Vec<Command>, String> {
    let tokens = tokens(text)?;
    let mut shell = Shell {
        args: args.to_vec(),
        env: env.clone(),
        found: Vec::new(),
        ended: false,
        functions: BTreeMap::new(),
        calling: Vec::new(),
    };
    shell.run(&tokens, true)?;
    Ok(shell.found)
}

struct Shell {
    args: Vec<String>,
    env: BTreeMap<String, Option<String>>,
    found: Vec<Command>,
    /// Whether an `exec` that always runs has replaced the shell.
    ended: bool,
    /// The body of each function the script defines, by name.
    functions: BTreeMap<String, Vec<Token>>,
    /// The functions running, which a call from within runs not again.
    calling: Vec<String>,
}

/// The length of the parenthesized text `text` starts with.
fn parenthesized(text: &str) -> usize {
    let mut depth = 0;
    for (at, character) in text.char_indices() {
        match character {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return at + 1;
                }
            }
            _ => {}
        }
    }
    text.len()
}

/// The commands of each command substitution in `word`, `$(( ))` arithmetic
/// aside.
fn substitutions(word: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = word;
    while let Some(at) = rest.find("$(") {
        let after = &rest[at + 1..];
        let length = parenthesized(after);
        if !after.starts_with("((") {
            let inner = &after[1..length];
            found.push(inner.strip_suffix(')').unwrap_or(inner));
        }
        rest = &after[length..];
    }
    found
}

impl Shell {
    fn expand(&self, word: &str) -> String {
        let mut out = String::new();
        let mut rest = word;
        while let Some(at) = rest.find('$') {
            out.push_str(&rest[..at]);
            let after = &rest[at + 1..];
            if after.starts_with('(') {
                let length = parenthesized(after);
                out.push_str("<$");
                out.push_str(&after[..length]);
                out.push('>');
                rest = &after[length..];
                continue;
            }
            let (name, used) = if let Some(braced) = after.strip_prefix('{') {
                let end = braced.find('}').unwrap_or(braced.len());
                let inner = &braced[..end];
                let name = inner
                    .split(|character: char| "-:=+?".contains(character))
                    .next()
                    .unwrap_or_default();
                (name, end + 2)
            } else {
                let end = after
                    .find(|character: char| !(character.is_alphanumeric() || character == '_'))
                    .unwrap_or(after.len());
                match after.chars().next() {
                    Some('@') => ("@", 1),
                    Some(digit) if digit.is_ascii_digit() => (&after[..1], 1),
                    _ => (&after[..end], end),
                }
            };
            rest = after.get(used..).unwrap_or_default();
            if name.is_empty() {
                out.push('$');
                continue;
            }
            match name {
                "@" => out.push_str(ALL_ARGUMENTS),
                "PWD" => out.push_str(ROOT),
                _ => match name.parse::<usize>() {
                    Ok(index) if index > 0 => {
                        out.push_str(self.args.get(index - 1).map_or("", String::as_str));
                    }
                    _ => match self.env.get(name) {
                        Some(Some(value)) => out.push_str(value),
                        _ => {
                            out.push_str("<$");
                            out.push_str(name);
                            out.push('>');
                        }
                    },
                },
            }
        }
        out.push_str(rest);
        // A path under the root is a path relative to it.
        out.replace(&format!("{ROOT}/"), "").replace(ROOT, ".")
    }

    fn words(&self, words: &[String]) -> Vec<String> {
        let mut out = Vec::new();
        for word in words {
            let expanded = self.expand(word);
            if expanded == ALL_ARGUMENTS {
                out.extend(self.args.iter().cloned());
            } else {
                out.push(expanded.replace(ALL_ARGUMENTS, &self.args.join(" ")));
            }
        }
        out
    }

    /// Runs `tokens`, which run whenever the script does when `certain`.
    fn run(&mut self, tokens: &[Token], certain: bool) -> Result<(), String> {
        let mut at = 0;
        // How many `if`s, loops and groups the command at `at` sits in.
        let mut nesting = 0;
        while at < tokens.len() && !self.ended {
            let Token::Word(first) = &tokens[at] else {
                at += 1;
                continue;
            };
            let certain = certain && nesting == 0 && (at == 0 || tokens[at - 1] != Token::AndOr);
            if let Some(after) = self.define(tokens, at) {
                at = after;
                continue;
            }
            if first == "case" {
                at = self.case(tokens, at, certain)?;
                continue;
            }
            let end = tokens[at..]
                .iter()
                .position(|token| match token {
                    Token::Word(word) => word == "|",
                    _ => true,
                })
                .map_or(tokens.len(), |end| at + end);
            let words = tokens[at..end]
                .iter()
                .filter_map(|token| match token {
                    Token::Word(word) => Some(word.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            for word in &words {
                self.substitute(word)?;
            }
            if self.command(&words, &mut nesting, certain)? && certain {
                self.ended = true;
            }
            // A pipe ends the command before it and is no command itself.
            at = end.max(at + 1);
        }
        Ok(())
    }

    /// Runs the commands of `word`'s command substitutions, each in a
    /// subshell.
    fn substitute(&mut self, word: &str) -> Result<(), String> {
        for text in substitutions(word) {
            let mut inner = Shell {
                args: self.args.clone(),
                env: self.env.clone(),
                found: Vec::new(),
                ended: false,
                functions: self.functions.clone(),
                calling: self.calling.clone(),
            };
            inner.run(&tokens(text)?, false)?;
            self.found.extend(inner.found);
        }
        Ok(())
    }

    /// Records the function `name() { body }` defined at `at`, if one is.
    /// Returns the index after its body.
    fn define(&mut self, tokens: &[Token], at: usize) -> Option<usize> {
        let (Some(Token::Word(name)), Some(Token::Close)) = (tokens.get(at), tokens.get(at + 1))
        else {
            return None;
        };
        let open = at
            + 2
            + tokens[at + 2..]
                .iter()
                .position(|token| *token != Token::End)?;
        if tokens[open] != Token::Word("{".to_owned()) {
            return None;
        }
        let mut depth = 0;
        for (close, token) in tokens.iter().enumerate().skip(open) {
            match token {
                Token::Word(word) if word == "{" => depth += 1,
                Token::Word(word) if word == "}" => {
                    depth -= 1;
                    if depth == 0 {
                        self.functions
                            .insert(name.clone(), tokens[open + 1..close].to_vec());
                        return Some(close + 1);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Runs the `case` at `at`: the arm its word selects, or every arm
    /// when the word is not known, each of which may then not run. Returns
    /// the index after `esac`.
    fn case(&mut self, tokens: &[Token], at: usize, certain: bool) -> Result<usize, String> {
        let (Some(Token::Word(subject)), Some(Token::Word(keyword))) =
            (tokens.get(at + 1), tokens.get(at + 2))
        else {
            return Err("a `case` without a word and `in`".to_owned());
        };
        if keyword != "in" {
            return Err(format!("a `case` reads `in`, not `{keyword}`"));
        }
        self.substitute(subject)?;
        let subject = self.expand(subject);
        let known = !subject.contains("<$");
        let mut at = at + 3;
        let mut arms = Vec::new();
        loop {
            while matches!(tokens.get(at), Some(Token::End)) {
                at += 1;
            }
            match tokens.get(at) {
                None => return Err("a `case` without `esac`".to_owned()),
                Some(Token::Word(word)) if word == "esac" => break,
                _ => {}
            }
            let mut patterns = Vec::new();
            while let Some(Token::Word(pattern)) = tokens.get(at) {
                if pattern != "|" {
                    patterns.push(self.expand(pattern));
                }
                at += 1;
            }
            if tokens.get(at) != Some(&Token::Close) {
                return Err("a `case` arm without `)`".to_owned());
            }
            at += 1;
            let start = at;
            while !matches!(tokens.get(at), None | Some(Token::ArmEnd))
                && tokens.get(at) != Some(&Token::Word("esac".to_owned()))
            {
                at += 1;
            }
            arms.push((patterns, start..at));
            if tokens.get(at) == Some(&Token::ArmEnd) {
                at += 1;
            }
        }
        let chosen = if known {
            arms.iter()
                .find(|(patterns, _)| patterns.iter().any(|pattern| glob(pattern, &subject)))
                .into_iter()
                .collect::<Vec<_>>()
        } else {
            arms.iter().collect()
        };
        let certain = certain && known;
        for (_, body) in chosen {
            self.run(&tokens[body.clone()], certain)?;
        }
        Ok(at + 1)
    }

    /// Runs one command, after the keywords that open or close the `if`s,
    /// loops and groups `nesting` counts, which runs whenever the script
    /// does when `certain`. Returns whether it `exec`s a program.
    fn command(
        &mut self,
        words: &[String],
        nesting: &mut usize,
        certain: bool,
    ) -> Result<bool, String> {
        let mut words = words;
        let mut exec = false;
        // Keywords and prefixes that start the command after them.
        while let Some(first) = words.first() {
            match first.as_str() {
                "if" | "while" | "until" | "{" => *nesting += 1,
                "fi" | "done" | "}" => *nesting = nesting.saturating_sub(1),
                "exec" => exec = true,
                "then" | "else" | "elif" | "do" | "!" => {}
                _ => break,
            }
            words = &words[1..];
        }
        let Some(first) = words.first() else {
            return Ok(false);
        };
        if let Some(body) = self.functions.get(first).cloned() {
            if !self.calling.contains(first) {
                let call = self.words(&words[1..]);
                let args = std::mem::replace(&mut self.args, call);
                self.calling.push(first.clone());
                self.run(&body, certain)?;
                self.calling.pop();
                self.args = args;
            }
            return Ok(false);
        }
        match first.as_str() {
            "for" => {
                *nesting += 1;
                return Ok(false);
            }
            "shift" => {
                if !self.args.is_empty() {
                    self.args.remove(0);
                }
                return Ok(false);
            }
            "set" if words.get(1).map(String::as_str) == Some("--") => {
                self.args = self.words(&words[2..]);
                return Ok(false);
            }
            // A function's variables are the script's to this reading.
            "export" | "local" | "declare" | "readonly" => {
                for assignment in &words[1..] {
                    if let Some((name, value)) = assignment.split_once('=') {
                        let value = self.expand(value);
                        self.env.insert(name.to_owned(), Some(value));
                    }
                }
                return Ok(false);
            }
            "unset" => {
                for name in &words[1..] {
                    self.env.insert(name.clone(), None);
                }
                return Ok(false);
            }
            _ => {}
        }
        let mut env = self.env.clone();
        let mut rest = words;
        while let Some((name, value)) = rest.first().and_then(|word| assignment(word)) {
            env.insert(name.to_owned(), Some(self.expand(value)));
            rest = &rest[1..];
        }
        if rest.is_empty() {
            // A bare assignment sets a shell variable.
            self.env = env;
            return Ok(false);
        }
        let words = self.words(rest);
        self.found.push(Command { env, words });
        Ok(exec)
    }
}

/// `NAME=value`, a variable assignment before a command.
fn assignment(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let valid = !name.is_empty()
        && !name.starts_with(|character: char| character.is_ascii_digit())
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_');
    valid.then_some((name, value))
}

/// Whether a `case` pattern matches `text`: `*` matches any run of
/// characters, everything else itself.
fn glob(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((head, tail)) => {
            let Some(rest) = text.strip_prefix(head) else {
                return false;
            };
            (0..=rest.len()).any(|skip| rest.is_char_boundary(skip) && glob(tail, &rest[skip..]))
        }
    }
}

/// Splits a script into words and separators. Quotes group a word and are
/// removed; `$` stays for expansion. Comments, here the `#!` line among
/// them, and redirections with their targets are dropped.
fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    let mut word = String::new();
    let mut in_word = false;
    let mut redirect = false;
    let flush =
        |tokens: &mut Vec<Token>, word: &mut String, in_word: &mut bool, redirect: &mut bool| {
            if *in_word {
                if !*redirect {
                    tokens.push(Token::Word(std::mem::take(word)));
                }
                word.clear();
                *in_word = false;
                *redirect = false;
            }
        };
    while let Some(character) = chars.next() {
        match character {
            '\\' => match chars.next() {
                Some('\n') | None => {}
                Some(escaped) => {
                    word.push(escaped);
                    in_word = true;
                }
            },
            '\'' => {
                in_word = true;
                for quoted in chars.by_ref() {
                    if quoted == '\'' {
                        break;
                    }
                    word.push(quoted);
                }
            }
            '"' => {
                in_word = true;
                while let Some(quoted) = chars.next() {
                    match quoted {
                        '"' => break,
                        '\\' => {
                            if let Some(escaped) = chars.next() {
                                word.push(escaped);
                            }
                        }
                        _ => word.push(quoted),
                    }
                }
            }
            '#' if !in_word => {
                for skipped in chars.by_ref() {
                    if skipped == '\n' {
                        break;
                    }
                }
                flush(&mut tokens, &mut word, &mut in_word, &mut redirect);
                tokens.push(Token::End);
            }
            ' ' | '\t' => flush(&mut tokens, &mut word, &mut in_word, &mut redirect),
            '$' if chars.peek() == Some(&'(') => {
                // A command substitution is one word, parentheses and all.
                word.push(character);
                let mut depth = 0;
                for inner in chars.by_ref() {
                    word.push(inner);
                    match inner {
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        _ => {}
                    }
                    if depth == 0 {
                        break;
                    }
                }
                in_word = true;
            }
            '\n' | '&' => {
                flush(&mut tokens, &mut word, &mut in_word, &mut redirect);
                if character == '&' && chars.peek() == Some(&'&') {
                    chars.next();
                    tokens.push(Token::AndOr);
                } else {
                    tokens.push(Token::End);
                }
            }
            ';' => {
                flush(&mut tokens, &mut word, &mut in_word, &mut redirect);
                if chars.peek() == Some(&';') {
                    chars.next();
                    tokens.push(Token::ArmEnd);
                } else {
                    tokens.push(Token::End);
                }
            }
            '|' => {
                flush(&mut tokens, &mut word, &mut in_word, &mut redirect);
                if chars.peek() == Some(&'|') {
                    chars.next();
                    tokens.push(Token::AndOr);
                } else {
                    // A pipe, or the bar between `case` patterns.
                    tokens.push(Token::Word("|".to_owned()));
                }
            }
            ')' => {
                flush(&mut tokens, &mut word, &mut in_word, &mut redirect);
                tokens.push(Token::Close);
            }
            '(' => flush(&mut tokens, &mut word, &mut in_word, &mut redirect),
            '>' | '<' => {
                // A descriptor number before the operator is part of it.
                if in_word && word.chars().all(|digit| digit.is_ascii_digit()) {
                    word.clear();
                    in_word = false;
                }
                flush(&mut tokens, &mut word, &mut in_word, &mut redirect);
                while matches!(chars.peek(), Some('>' | '<' | '&')) {
                    chars.next();
                }
                while matches!(chars.peek(), Some(' ')) {
                    chars.next();
                }
                // The target is the next word, dropped with the operator.
                redirect = true;
            }
            _ => {
                word.push(character);
                in_word = true;
            }
        }
    }
    flush(&mut tokens, &mut word, &mut in_word, &mut redirect);
    tokens.push(Token::End);
    Ok(tokens)
}
