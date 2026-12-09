use crate::constants::error_code;
use crate::syntax::Span;
use crate::{MslangError, Result};
use serde_json::{Value as Json, json};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Name,
    Number,
    String,
    Symbol,
    End,
}
#[derive(Clone, Debug)]
pub struct Token {
    pub kind: Kind,
    pub text: String,
    pub loc: Json,
}
#[derive(Clone, Debug)]
pub(crate) struct SyntaxToken {
    pub kind: Kind,
    pub text: String,
    pub loc: Span,
}

pub fn tokenize(source: &str) -> Result<(Vec<Token>, Vec<Json>)> {
    let (tokens, warnings) = scan(source)?;
    let tokens = tokens
        .into_iter()
        .map(|t| Token {
            kind: t.kind,
            text: t.text,
            loc: t.loc.to_json(),
        })
        .collect();
    Ok((tokens, warnings))
}

pub(crate) fn scan(source: &str) -> Result<(Vec<SyntaxToken>, Vec<Json>)> {
    let chars: Vec<char> = source.chars().collect();
    let mut positions = Vec::with_capacity(chars.len() + 1);
    let (mut line, mut col) = (1, 1);
    for &ch in &chars {
        positions.push((line, col));
        if ch == '\n' {
            line += 1;
            col = 1
        } else {
            col += 1
        }
    }
    positions.push((line, col));
    let location = |start: usize, end: usize| {
        let (line, column) = positions[start];
        let (el, ec) = positions[end];
        Span {
            line,
            column,
            end_line: el,
            end_column: ec,
        }
    };
    let mut tokens = Vec::new();
    let mut warnings = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        let ch = chars[i];
        i += 1;
        let err = |msg: &str| MslangError::at(error_code::ParseError, msg, &location(start, start));
        let next = chars.get(i).copied();
        if ch.is_whitespace() {
            continue;
        }
        if ch == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1
            }
            continue;
        }
        if ch == '/' && next == Some('*') {
            i += 1;
            while i + 1 < chars.len() && chars[i..i + 2] != ['*', '/'] {
                i += 1
            }
            if i + 1 >= chars.len() {
                return Err(err("Unterminated comment"));
            }
            i += 2;
            continue;
        }
        let mut text = String::new();
        let kind = if ch == '\'' || ch == '"' {
            loop {
                let Some(&c) = chars.get(i) else {
                    return Err(err("unexpected end of file"));
                };
                i += 1;
                if c == ch {
                    break;
                }
                if c == '\\'
                    && let Some(&v) = chars.get(i)
                {
                    if v == ch || (ch == '"' && "ntr\\".contains(v)) {
                        text.push(match v {
                            'n' => '\n',
                            't' => '\t',
                            'r' => '\r',
                            x => x,
                        });
                        i += 1;
                        continue;
                    }
                    let warning = if ch == '"' {
                        Some((
                            "UnknownEscape",
                            format!("Unknown escape sequence \\{v} is kept as two characters"),
                        ))
                    } else if "ntr".contains(v) {
                        Some((
                            "SuspiciousEscape",
                            format!(
                                "In single quotes \\{v} is two characters (backslash and {v}); use double quotes for an escape sequence"
                            ),
                        ))
                    } else {
                        None
                    };
                    if let Some((code, message)) = warning {
                        let (line, column) = positions[i - 1];
                        warnings.push(
                            json!({ "code":code,"message":message,"line":line,"column":column}),
                        );
                    }
                }
                text.push(c)
            }
            Kind::String
        } else if ch.is_ascii_digit() || ch == '.' && next.is_some_and(|c| c.is_ascii_digit()) {
            if ch == '0' && next.is_some_and(|c| "xXbBoO".contains(c)) {
                let radix = match chars[i].to_ascii_lowercase() {
                    'x' => 16,
                    'o' => 8,
                    _ => 2,
                };
                i += 1;
                let digits = i;
                let mut value = 0.0;
                while let Some(&c) = chars.get(i) {
                    if c == '_' && i > digits && chars.get(i + 1).is_some_and(|n| n.is_digit(radix))
                    {
                        i += 1;
                        continue;
                    }
                    let Some(d) = c.to_digit(radix) else { break };
                    value = value * radix as f64 + d as f64;
                    i += 1
                }
                if i == digits {
                    return Err(err("Parse numeric failed: empty literal"));
                }
                text = value.to_string()
            } else {
                let mut dot = ch == '.';
                let mut exponent = false;
                while let Some(&c) = chars.get(i) {
                    if c.is_ascii_digit()
                        || (c == '_'
                            && chars[i - 1].is_ascii_digit()
                            && chars.get(i + 1).is_some_and(char::is_ascii_digit))
                    {
                        i += 1
                    } else if c == '.'
                        && !dot
                        && !exponent
                        && chars.get(i + 1).is_some_and(char::is_ascii_digit)
                    {
                        dot = true;
                        i += 1
                    } else if (c == 'e' || c == 'E') && !exponent {
                        exponent = true;
                        i += 1;
                        if chars.get(i).is_some_and(|v| "+-".contains(*v)) {
                            i += 1
                        }
                    } else {
                        break;
                    }
                }
                text = chars[start..i].iter().filter(|&&c| c != '_').collect();
                if text.parse::<f64>().is_err() {
                    return Err(err("Parse numeric failed"));
                }
            }
            if chars
                .get(i)
                .is_some_and(|c| c.is_alphanumeric() || *c == '_')
            {
                return Err(err("Parse numeric failed"));
            }
            Kind::Number
        } else if ch.is_alphabetic() || ch == '_' || ch == '$' {
            while chars
                .get(i)
                .is_some_and(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
            {
                i += 1
            }
            text = chars[start..i].iter().collect();
            Kind::Name
        } else {
            // Match the longest operator. In `x?.5:y` the dot starts a number.
            match (ch, next) {
                ('>', Some('>')) if chars.get(i + 1) == Some(&'>') => i += 2,
                ('.', Some('.')) if chars.get(i + 1) == Some(&'.') => i += 2,
                ('?', Some('.')) if !chars.get(i + 1).is_some_and(char::is_ascii_digit) => i += 1,
                ('?', Some('?'))
                | ('=', Some('>'))
                | ('=' | '!' | '<' | '>' | '+' | '-' | '*' | '/' | '%', Some('='))
                | ('+', Some('+'))
                | ('-', Some('-'))
                | ('&', Some('&'))
                | ('|', Some('|'))
                | ('<', Some('<'))
                | ('>', Some('>'))
                | (':', Some(':')) => i += 1,
                _ => {}
            }
            if !"{}()[];.,:+-*/%=!<>?&|^".contains(ch) {
                return Err(err("Unexpected character"));
            }
            text = chars[start..i].iter().collect();
            Kind::Symbol
        };
        tokens.push(SyntaxToken {
            kind,
            text,
            loc: location(start, i - 1),
        });
    }
    tokens.push(SyntaxToken {
        kind: Kind::End,
        text: String::new(),
        loc: location(i, i),
    });
    Ok((tokens, warnings))
}

/// Набор допустимых завершающих токенов для разбора фрагмента программы.
#[derive(Clone, Debug, Default)]
pub struct TokenSet(pub Vec<i32>);
impl TokenSet {
    pub fn one(kind: i32) -> Self {
        Self(vec![kind])
    }
    pub fn contains(&self, kind: i32) -> bool {
        self.0.contains(&kind)
    }
    pub fn with(&self, extra: &[i32]) -> Self {
        let mut items = self.0.clone();
        items.extend(extra);
        Self(items)
    }
    pub fn names(&self) -> Result<Vec<&'static str>> {
        self.0
            .iter()
            .map(|id| {
                crate::constants::lexer_type::VALUES
                    .iter()
                    .find(|(_, n)| n == id)
                    .map(|p| p.0)
                    .ok_or_else(|| {
                        MslangError::new(error_code::ParseError, format!("Unknown LexerType {id}"))
                    })
            })
            .collect()
    }
}
