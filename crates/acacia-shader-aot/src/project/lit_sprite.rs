//! The lit entry points of a project's sprite shader.
//!
//! A sprite shader returns a color. The lit 2D pass also takes the normal and
//! the sort layer of each fragment, which the lights read, so the compiler
//! adds an entry point that gives them for each way the pass can blend.

use acacia_shader::LitSpriteCoverage;

/// The public struct that carries the sprite's sort layer, in the top byte of
/// its `flags`.
const VERTEX_OUTPUT: &str = "AcaciaSpriteVertexOutput";
const LIT_OUTPUT: &str = "
struct AcaciaLitSpriteOutput {
    @location(0) color: vec4<f32>,
    @location(1) normal: vec4<f32>,
};
";

/// The valid module `wgsl` with the [`LitSpriteCoverage`] entry points of each
/// fragment entry that takes the public vertex output and returns a color, or
/// `None` when it has no such entry. An entry point cannot be called, so the
/// body of the authored one moves into a function that all of them call.
pub(super) fn with_lit_entries(wgsl: &str) -> Option<String> {
    let module = naga::front::wgsl::parse_str(wgsl).ok()?;
    let mut lit = wgsl.to_owned();
    let mut added = String::new();
    for entry in &module.entry_points {
        if entry.stage != naga::ShaderStage::Fragment {
            continue;
        }
        let Some(outputs) = DrawnOutputs::of(&module, entry) else {
            continue;
        };
        let Some(input) = entry.function.arguments.iter().find_map(|argument| {
            let is_output = module.types[argument.ty].name.as_deref() == Some(VERTEX_OUTPUT);
            argument.name.as_deref().filter(|_| is_output)
        }) else {
            continue;
        };
        let code = without_comments(&lit);
        let header = Header::find(&code, &entry.name)?;
        added.push_str(&header.entries(&entry.name, input, &outputs));
        lit.replace_range(header.start..header.body, &header.drawing_function(&entry.name));
    }
    if added.is_empty() {
        return None;
    }
    lit.push_str(LIT_OUTPUT);
    lit.push_str(&added);
    Some(lit)
}

/// The color, and the normal if there is one, in what an entry returns, as
/// expressions over the returned value `acacia_drawn`.
struct DrawnOutputs {
    color: String,
    normal: String,
}

impl DrawnOutputs {
    /// `None` for an entry without a color, or with an output beside the
    /// color and the normal, such as a depth.
    fn of(module: &naga::Module, entry: &naga::EntryPoint) -> Option<Self> {
        let result = entry.function.result.as_ref()?;
        let components = |ty: naga::Handle<naga::Type>| match module.types[ty].inner {
            naga::TypeInner::Vector {
                size,
                scalar: naga::Scalar::F32,
            } => size as u8,
            _ => 0,
        };
        let flat = "vec3<f32>(0.0, 0.0, 1.0)".to_owned();
        if let Some(naga::Binding::Location { location: 0, .. }) = result.binding {
            return (components(result.ty) == 4).then(|| Self {
                color: "acacia_drawn".to_owned(),
                normal: flat,
            });
        }
        let naga::TypeInner::Struct { members, .. } = &module.types[result.ty].inner else {
            return None;
        };
        let (mut color, mut normal) = (None, flat);
        for member in members {
            let name = member.name.as_deref()?;
            match (&member.binding, components(member.ty)) {
                (Some(naga::Binding::Location { location: 0, .. }), 4) => color = Some(format!("acacia_drawn.{name}")),
                (Some(naga::Binding::Location { location: 1, .. }), 3 | 4) => {
                    normal = format!("acacia_drawn.{name}.xyz")
                }
                _ => return None,
            }
        }
        Some(Self { color: color?, normal })
    }
}

/// The text of an entry point before its body.
struct Header<'a> {
    attributes: &'a str,
    parameters: &'a str,
    result: &'a str,
    /// Where the attributes start and the body's brace opens.
    start: usize,
    body: usize,
}

impl<'a> Header<'a> {
    /// The header of the function `name` in `code`, which has no comments.
    fn find(code: &'a str, name: &str) -> Option<Self> {
        let (keyword, open) = code.match_indices("fn").find_map(|(at, _)| {
            let rest = &code[at + 2..];
            let after = rest.trim_start().strip_prefix(name)?.trim_start();
            let is_keyword = !code[..at].ends_with(is_identifier) && rest.starts_with(char::is_whitespace);
            (is_keyword && after.starts_with('(')).then_some((at, code.len() - after.len()))
        })?;
        let close = open + closing_parenthesis(&code[open..])?;
        let body = close + code[close..].find('{')?;
        let start = attributes_start(code, keyword);
        Some(Self {
            attributes: code[start..keyword].trim(),
            parameters: &code[open + 1..close],
            result: code[close + 1..body].trim().strip_prefix("->")?.trim(),
            start,
            body,
        })
    }

    /// The header of the function that takes over the entry's body. Of the
    /// attributes only a diagnostic filter is one a plain function can have,
    /// and it acts on the body.
    fn drawing_function(&self, name: &str) -> String {
        let filters: String = split_attributes(self.attributes)
            .0
            .into_iter()
            .filter(|attribute| attribute[1..].trim_start().starts_with("diagnostic"))
            .map(|attribute| format!("{attribute}\n"))
            .collect();
        let parameters = self.plain_parameters().join(", ");
        let result = split_attributes(self.result).1;
        format!("{filters}fn acacia_drawn_{name}({parameters}) -> {} ", result.trim())
    }

    /// The authored entry point and its lit ones.
    fn entries(&self, name: &str, input: &str, outputs: &DrawnOutputs) -> String {
        let (attributes, parameters, result) = (self.attributes, self.parameters, self.result);
        let arguments: Vec<String> = self
            .plain_parameters()
            .iter()
            .filter_map(|parameter| Some(parameter.split_once(':')?.0.trim().to_owned()))
            .collect();
        let drawn = format!("acacia_drawn_{name}({})", arguments.join(", "));
        let mut text = format!("\n{attributes}\nfn {name}({parameters}) -> {result} {{\n    return {drawn};\n}}\n");
        let DrawnOutputs { color, normal } = outputs;
        for coverage in LitSpriteCoverage::ALL {
            let entry = coverage.entry_point(name);
            let empty = match coverage {
                LitSpriteCoverage::Every => None,
                LitSpriteCoverage::Alpha => Some("acacia_color.a <= 0.0"),
                LitSpriteCoverage::Premultiplied => {
                    Some("acacia_color.a <= 0.0 && all(acacia_color.rgb <= vec3<f32>(0.0))")
                }
            };
            let skip_empty = empty
                .map(|empty| format!("    if ({empty}) {{\n        discard;\n    }}\n"))
                .unwrap_or_default();
            text.push_str(&format!(
                "
{attributes}
fn {entry}({parameters}) -> AcaciaLitSpriteOutput {{
    let acacia_sort_layer = f32({input}.flags >> 24u);
    let acacia_drawn = {drawn};
    let acacia_color = {color};
{skip_empty}    return AcaciaLitSpriteOutput(acacia_color, vec4<f32>({normal}, acacia_sort_layer));
}}
"
            ));
        }
        text
    }

    /// Each parameter as `name: type`.
    fn plain_parameters(&self) -> Vec<String> {
        let mut depth = 0;
        self.parameters
            .split(|c| {
                match c {
                    '(' | '<' | '[' => depth += 1,
                    ')' | '>' | ']' => depth -= 1,
                    _ => {}
                }
                c == ',' && depth == 0
            })
            .map(|parameter| split_attributes(parameter).1.trim().to_owned())
            .filter(|parameter| !parameter.is_empty())
            .collect()
    }
}

fn is_identifier(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The index of the parenthesis that closes the one `text` starts with.
fn closing_parenthesis(text: &str) -> Option<usize> {
    let mut depth = 0;
    text.char_indices().find_map(|(at, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(at)
    })
}

/// Where the attributes before the `fn` at `keyword` start.
fn attributes_start(code: &str, keyword: usize) -> usize {
    let mut start = keyword;
    loop {
        let mut head = code[..start].trim_end();
        if head.ends_with(')') {
            let mut depth = 0;
            let Some(open) = head.char_indices().rev().find_map(|(at, c)| {
                match c {
                    ')' => depth += 1,
                    '(' => depth -= 1,
                    _ => {}
                }
                (depth == 0).then_some(at)
            }) else {
                return start;
            };
            head = head[..open].trim_end();
        }
        let before = head.trim_end_matches(is_identifier);
        let at = before.trim_end();
        if before.len() == head.len() || !at.ends_with('@') {
            return start;
        }
        start = at.len() - 1;
    }
}

/// The attributes `text` leads with, and the text after them.
fn split_attributes(text: &str) -> (Vec<&str>, &str) {
    let mut attributes = Vec::new();
    let mut rest = text.trim_start();
    while let Some(name) = rest.strip_prefix('@') {
        let after_name = name.trim_start().trim_start_matches(is_identifier);
        let arguments = after_name.trim_start();
        let after = match closing_parenthesis(arguments) {
            Some(close) if arguments.starts_with('(') => &arguments[close + 1..],
            _ => after_name,
        };
        attributes.push(&rest[..rest.len() - after.len()]);
        rest = after.trim_start();
    }
    (attributes, rest)
}

/// `wgsl` with a space for each byte of its comments, so every other byte
/// keeps its place. Block comments nest.
fn without_comments(wgsl: &str) -> String {
    let mut code = String::with_capacity(wgsl.len());
    let mut rest = wgsl;
    while let Some(c) = rest.chars().next() {
        let length = if rest.starts_with("//") {
            rest.find('\n').unwrap_or(rest.len())
        } else if rest.starts_with("/*") {
            block_comment_length(rest)
        } else {
            code.push(c);
            rest = &rest[c.len_utf8()..];
            continue;
        };
        code.extend(std::iter::repeat_n(' ', length));
        rest = &rest[length..];
    }
    code
}

fn block_comment_length(text: &str) -> usize {
    let mut depth = 0;
    let mut at = 0;
    while at < text.len() {
        let rest = &text.as_bytes()[at..];
        if rest.starts_with(b"/*") {
            depth += 1;
            at += 2;
        } else if rest.starts_with(b"*/") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return at;
            }
        } else {
            at += 1;
        }
    }
    text.len()
}

#[cfg(test)]
#[path = "../tests/project/lit_sprite.rs"]
mod tests;
