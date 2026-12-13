use crate::constants::error_code;
use crate::syntax::{NumLit, Span, StrRef};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum TokKind {
    /// Lowercase (or non-ASCII) identifier guaranteed not to be a keyword or reserved word.
    Ident,
    /// Identifier containing at least one ASCII uppercase byte (may match a reserved word case-insensitively).
    IdentUpper,
    /// Lowercase reserved word that is not a language keyword (e.g. `clone`, `delete`, `foreach`).
    Reserved,
    Number,
    String,
    End,
    // Keywords (all satisfy `is_name()`)
    Let,
    Var,
    Const,
    Function,
    Class,
    Extends,
    Return,
    Throw,
    Break,
    Continue,
    If,
    Else,
    While,
    For,
    Of,
    Switch,
    Case,
    Default,
    Try,
    Catch,
    Finally,
    True,
    False,
    Null,
    This,
    New,
    Super,
    Exists,
    Typeof,
    Instanceof,
    // Punctuation and operators
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Semi,
    Comma,
    Dot,
    DotDotDot,
    Colon,
    ColonColon,
    Question,
    QuestionDot,
    QuestionQuestion,
    Arrow,
    Assign,
    PlusAssign,
    MinusAssign,
    StarAssign,
    SlashAssign,
    PercentAssign,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    PlusPlus,
    MinusMinus,
    Eq,
    Neq,
    Lt,
    Gt,
    Le,
    Ge,
    AndAnd,
    OrOr,
    Bang,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Ushr,
}

impl TokKind {
    #[inline]
    pub fn is_name(self) -> bool {
        let v = self as u8;
        v <= Self::Reserved as u8 || (v >= Self::Let as u8 && v <= Self::Instanceof as u8)
    }

    #[inline]
    pub fn is_reserved_keyword(self) -> bool {
        matches!(
            self,
            Self::Reserved
                | Self::Let
                | Self::Var
                | Self::Const
                | Self::Function
                | Self::Return
                | Self::Throw
                | Self::Break
                | Self::Continue
                | Self::If
                | Self::Else
                | Self::While
                | Self::For
                | Self::Switch
                | Self::Try
                | Self::Catch
                | Self::Finally
                | Self::New
                | Self::Instanceof
        )
    }

    #[inline]
    pub fn public_kind(self) -> Kind {
        match self {
            Self::End => Kind::End,
            Self::Number => Kind::Number,
            Self::String => Kind::String,
            k if k.is_name() => Kind::Name,
            _ => Kind::Symbol,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ScanToken {
    pub kind: TokKind,
    pub loc: Span,
    /// For Ident/Keyword/Symbol/String: slice ref into `source` or `extra`.
    /// For Number: index into `ScanOutput::nums` stored via `StrRef::from_source(idx, 0)`.
    pub text: StrRef,
}

pub(crate) struct ScanOutput {
    pub tokens: Vec<ScanToken>,
    pub nums: Vec<NumLit>,
    pub extra: String,
    pub warnings: Vec<Json>,
}

/// 256-byte ASCII lookup table: bit 0 = ident start, bit 1 = ident continue, bit 2 = uppercase.
const IDENT_START: u8 = 1;
const IDENT_CONT: u8 = 2;
const ASCII_UPPER: u8 = 4;

const BYTE_FLAGS: [u8; 256] = {
    let mut table = [0u8; 256];
    let mut i = 0usize;
    while i < 256 {
        let b = i as u8;
        let mut f = 0u8;
        if b.is_ascii_lowercase() || b == b'_' || b == b'$' {
            f |= IDENT_START | IDENT_CONT;
        } else if b.is_ascii_uppercase() {
            f |= IDENT_START | IDENT_CONT | ASCII_UPPER;
        } else if b.is_ascii_digit() {
            f |= IDENT_CONT;
        }
        table[i] = f;
        i += 1;
    }
    table
};

#[inline]
fn classify_lowercase_ident(s: &str) -> TokKind {
    match s.len() {
        2 => match s {
            "if" => TokKind::If,
            "of" => TokKind::Of,
            "or" | "do" | "as" => TokKind::Reserved,
            _ => TokKind::Ident,
        },
        3 => match s {
            "let" => TokKind::Let,
            "var" => TokKind::Var,
            "for" => TokKind::For,
            "try" => TokKind::Try,
            "new" => TokKind::New,
            "die" | "xor" => TokKind::Reserved,
            _ => TokKind::Ident,
        },
        4 => match s {
            "else" => TokKind::Else,
            "case" => TokKind::Case,
            "true" => TokKind::True,
            "null" => TokKind::Null,
            "this" => TokKind::This,
            "echo" | "goto" | "exit" => TokKind::Reserved,
            _ => TokKind::Ident,
        },
        5 => match s {
            "const" => TokKind::Const,
            "class" => TokKind::Class,
            "throw" => TokKind::Throw,
            "break" => TokKind::Break,
            "while" => TokKind::While,
            "catch" => TokKind::Catch,
            "false" => TokKind::False,
            "super" => TokKind::Super,
            "clone" | "empty" | "print" | "unset" => TokKind::Reserved,
            _ => TokKind::Ident,
        },
        6 => match s {
            "return" => TokKind::Return,
            "switch" => TokKind::Switch,
            "exists" => TokKind::Exists,
            "typeof" => TokKind::Typeof,
            "elseif" | "public" | "static" | "delete" => TokKind::Reserved,
            _ => TokKind::Ident,
        },
        7 => match s {
            "extends" => TokKind::Extends,
            "default" => TokKind::Default,
            "finally" => TokKind::Finally,
            "private" | "foreach" => TokKind::Reserved,
            _ => TokKind::Ident,
        },
        8 => match s {
            "function" => TokKind::Function,
            "continue" => TokKind::Continue,
            "abstract" => TokKind::Reserved,
            _ => TokKind::Ident,
        },
        9 if s == "protected" => TokKind::Reserved,
        10 if s == "instanceof" => TokKind::Instanceof,
        _ => TokKind::Ident,
    }
}

#[inline]
fn digit_val(b: u8, radix: u32) -> Option<u32> {
    let d = match b {
        b'0'..=b'9' => (b - b'0') as u32,
        b'a'..=b'f' => (b - b'a' + 10) as u32,
        b'A'..=b'F' => (b - b'A' + 10) as u32,
        _ => return None,
    };
    if d < radix { Some(d) } else { None }
}

#[inline]
fn parse_decimal_lit(clean: &str, is_int_form: bool) -> Option<NumLit> {
    if is_int_form && let Ok(n) = clean.parse::<i64>() {
        return Some(NumLit::Int(n));
    }
    let f = clean.parse::<f64>().ok()?;
    Some(NumLit::Float(f))
}

#[inline]
fn check_number_tail(source: &str, bytes: &[u8], pos: usize) -> bool {
    if pos >= bytes.len() {
        return false;
    }
    let b = bytes[pos];
    if b < 0x80 {
        b.is_ascii_alphanumeric() || b == b'_'
    } else {
        source[pos..]
            .chars()
            .next()
            .is_some_and(char::is_alphanumeric)
    }
}

pub fn tokenize(source: &str) -> Result<(Vec<Token>, Vec<Json>)> {
    let mut num_texts = Vec::new();
    let out = scan_impl(source, Some(&mut num_texts))?;
    let mut tokens = Vec::with_capacity(out.tokens.len());
    for t in out.tokens {
        let text = match t.kind {
            TokKind::End => String::new(),
            TokKind::Number => std::mem::take(&mut num_texts[t.text.raw_start()]),
            _ => t.text.resolve(source, &out.extra).to_owned(),
        };
        tokens.push(Token {
            kind: t.kind.public_kind(),
            text,
            loc: t.loc.to_json(),
        });
    }
    Ok((tokens, out.warnings))
}

pub(crate) fn scan(source: &str) -> Result<ScanOutput> {
    scan_impl(source, None)
}

fn scan_impl(source: &str, mut num_texts: Option<&mut Vec<String>>) -> Result<ScanOutput> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    if len >= (1 << 30) {
        return Err(MslangError::new(
            error_code::ParseError,
            "Source exceeds maximum supported length",
        ));
    }
    let mut tokens = Vec::with_capacity((len / 3).max(24));
    let mut nums = Vec::with_capacity((len / 12).max(8));
    let mut extra = String::new();
    let mut warnings = Vec::new();

    let mut pos = 0usize;
    let mut line = 1u32;
    let mut col = 1u32;

    while pos < len {
        // Fast inner loop for ASCII whitespace
        while pos < len {
            let wb = bytes[pos];
            if wb == b' ' || wb == b'\t' || wb == b'\r' {
                pos += 1;
                col += 1;
            } else if wb == b'\n' {
                pos += 1;
                line += 1;
                col = 1;
            } else if wb == 0x0b || wb == 0x0c {
                pos += 1;
                col += 1;
            } else {
                break;
            }
        }
        if pos >= len {
            break;
        }

        let b = bytes[pos];

        // Fast path: comments
        if b == b'/' && pos + 1 < len {
            let next = bytes[pos + 1];
            if next == b'/' {
                pos += 2;
                col += 2;
                while pos < len && bytes[pos] != b'\n' {
                    if (bytes[pos] & 0xC0) != 0x80 {
                        col += 1;
                    }
                    pos += 1;
                }
                continue;
            }
            if next == b'*' {
                let start_span = Span {
                    line,
                    column: col,
                    end_line: line,
                    end_column: col,
                };
                pos += 2;
                col += 2;
                while pos + 1 < len && !(bytes[pos] == b'*' && bytes[pos + 1] == b'/') {
                    let cb = bytes[pos];
                    if cb == b'\n' {
                        line += 1;
                        col = 1;
                    } else if (cb & 0xC0) != 0x80 {
                        col += 1;
                    }
                    pos += 1;
                }
                if pos + 1 >= len {
                    return Err(MslangError::at(
                        error_code::ParseError,
                        "Unterminated comment",
                        &start_span,
                    ));
                }
                pos += 2;
                col += 2;
                continue;
            }
        }

        // Non-ASCII whitespace check before starting a token
        if b >= 0x80 {
            let ch = source[pos..].chars().next().unwrap();
            if ch.is_whitespace() {
                pos += ch.len_utf8();
                col += 1;
                continue;
            }
        }

        let start = pos;
        let start_line = line;
        let start_col = col;
        let err_span = Span {
            line: start_line,
            column: start_col,
            end_line: start_line,
            end_column: start_col,
        };

        // Fast path: ASCII identifier / keyword via lookup table
        let first_flags = BYTE_FLAGS[b as usize];
        if (first_flags & IDENT_START) != 0 {
            let mut has_upper = (first_flags & ASCII_UPPER) != 0;
            pos += 1;
            col += 1;
            while pos < len {
                let nb = bytes[pos];
                let f = BYTE_FLAGS[nb as usize];
                if (f & IDENT_CONT) != 0 {
                    has_upper |= (f & ASCII_UPPER) != 0;
                    pos += 1;
                    col += 1;
                } else if nb >= 0x80 {
                    let ch = source[pos..].chars().next().unwrap();
                    if ch.is_alphanumeric() {
                        pos += ch.len_utf8();
                        col += 1;
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            let kind = if has_upper {
                TokKind::IdentUpper
            } else {
                classify_lowercase_ident(&source[start..pos])
            };
            tokens.push(ScanToken {
                kind,
                loc: Span {
                    line: start_line,
                    column: start_col,
                    end_line: line,
                    end_column: col - 1,
                },
                text: StrRef::from_source(start, pos - start),
            });
            continue;
        }

        // Fast path: Number literal
        if b.is_ascii_digit() || (b == b'.' && pos + 1 < len && bytes[pos + 1].is_ascii_digit()) {
            let lit: NumLit;
            let num_str_for_public: Option<String>;

            if b == b'0'
                && pos + 1 < len
                && matches!(bytes[pos + 1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O')
            {
                let radix = match bytes[pos + 1] {
                    b'x' | b'X' => 16,
                    b'o' | b'O' => 8,
                    _ => 2,
                };
                pos += 2;
                col += 2;
                let digits_start = pos;
                let mut value = 0.0_f64;
                while pos < len {
                    let cb = bytes[pos];
                    if cb == b'_'
                        && pos > digits_start
                        && pos + 1 < len
                        && digit_val(bytes[pos + 1], radix).is_some()
                    {
                        pos += 1;
                        col += 1;
                        continue;
                    }
                    let Some(d) = digit_val(cb, radix) else {
                        break;
                    };
                    value = value * radix as f64 + d as f64;
                    pos += 1;
                    col += 1;
                }
                if pos == digits_start {
                    return Err(MslangError::at(
                        error_code::ParseError,
                        "Parse numeric failed: empty literal",
                        &err_span,
                    ));
                }
                if check_number_tail(source, bytes, pos) {
                    return Err(MslangError::at(
                        error_code::ParseError,
                        "Parse numeric failed",
                        &err_span,
                    ));
                }
                let formatted = value.to_string();
                lit = formatted
                    .parse::<i64>()
                    .map(NumLit::Int)
                    .unwrap_or(NumLit::Float(value));
                num_str_for_public = if num_texts.is_some() {
                    Some(formatted)
                } else {
                    None
                };
            } else {
                let mut dot = b == b'.';
                let mut exponent = false;
                let mut has_underscore = false;
                let mut int_acc: i64 = if !dot { (b - b'0') as i64 } else { 0 };
                let mut digit_count: usize = usize::from(!dot);
                pos += 1;
                col += 1;

                while pos < len {
                    let cb = bytes[pos];
                    if cb.is_ascii_digit() {
                        if !dot && !exponent && digit_count < 18 {
                            int_acc = int_acc * 10 + (cb - b'0') as i64;
                        }
                        digit_count += 1;
                        pos += 1;
                        col += 1;
                    } else if cb == b'_'
                        && bytes[pos - 1].is_ascii_digit()
                        && pos + 1 < len
                        && bytes[pos + 1].is_ascii_digit()
                    {
                        has_underscore = true;
                        pos += 1;
                        col += 1;
                    } else if cb == b'.'
                        && !dot
                        && !exponent
                        && pos + 1 < len
                        && bytes[pos + 1].is_ascii_digit()
                    {
                        dot = true;
                        pos += 1;
                        col += 1;
                    } else if (cb == b'e' || cb == b'E') && !exponent {
                        exponent = true;
                        pos += 1;
                        col += 1;
                        if pos < len && (bytes[pos] == b'+' || bytes[pos] == b'-') {
                            pos += 1;
                            col += 1;
                        }
                    } else {
                        break;
                    }
                }

                if check_number_tail(source, bytes, pos) {
                    return Err(MslangError::at(
                        error_code::ParseError,
                        "Parse numeric failed",
                        &err_span,
                    ));
                }

                if !dot && !exponent && digit_count <= 18 {
                    lit = NumLit::Int(int_acc);
                    num_str_for_public = if num_texts.is_some() {
                        Some(if has_underscore {
                            source[start..pos].replace('_', "")
                        } else {
                            source[start..pos].to_owned()
                        })
                    } else {
                        None
                    };
                } else if !has_underscore {
                    let slice = &source[start..pos];
                    lit = parse_decimal_lit(slice, !dot && !exponent).ok_or_else(|| {
                        MslangError::at(error_code::ParseError, "Parse numeric failed", &err_span)
                    })?;
                    num_str_for_public = if num_texts.is_some() {
                        Some(slice.to_owned())
                    } else {
                        None
                    };
                } else {
                    let mut stack_buf = [0u8; 64];
                    let mut out_len = 0usize;
                    let heap_buf: String;
                    let clean: &str = if pos - start <= stack_buf.len() {
                        for &cb in &bytes[start..pos] {
                            if cb != b'_' {
                                stack_buf[out_len] = cb;
                                out_len += 1;
                            }
                        }
                        std::str::from_utf8(&stack_buf[..out_len]).unwrap()
                    } else {
                        heap_buf = source[start..pos].replace('_', "");
                        &heap_buf
                    };
                    lit = parse_decimal_lit(clean, !dot && !exponent).ok_or_else(|| {
                        MslangError::at(error_code::ParseError, "Parse numeric failed", &err_span)
                    })?;
                    num_str_for_public = if num_texts.is_some() {
                        Some(clean.to_owned())
                    } else {
                        None
                    };
                }
            }

            let num_idx = nums.len();
            nums.push(lit);
            if let Some(ref mut vec) = num_texts {
                vec.push(num_str_for_public.unwrap());
            }
            tokens.push(ScanToken {
                kind: TokKind::Number,
                loc: Span {
                    line: start_line,
                    column: start_col,
                    end_line: line,
                    end_column: col - 1,
                },
                text: StrRef::from_source(num_idx, 0),
            });
            continue;
        }

        // String literal
        if b == b'\'' || b == b'"' {
            let quote = b;
            let quote_char = b as char;
            pos += 1;
            col += 1;
            let content_start = pos;
            let mut buf_start: Option<usize> = None;

            let (end_line, end_col) = loop {
                if pos >= len {
                    return Err(MslangError::at(
                        error_code::ParseError,
                        "unexpected end of file",
                        &err_span,
                    ));
                }
                let cb = bytes[pos];
                if cb == quote {
                    let end = (line, col);
                    pos += 1;
                    col += 1;
                    break end;
                }
                if cb == b'\\' {
                    let bs_pos = pos;
                    let (bs_line, bs_col) = (line, col);
                    pos += 1;
                    col += 1;
                    if pos < len {
                        let nb = bytes[pos];
                        let v = if nb < 0x80 {
                            nb as char
                        } else {
                            source[pos..].chars().next().unwrap()
                        };
                        if v == quote_char || (quote == b'"' && matches!(v, 'n' | 't' | 'r' | '\\'))
                        {
                            if buf_start.is_none() {
                                let es = extra.len();
                                extra.push_str(&source[content_start..bs_pos]);
                                buf_start = Some(es);
                            }
                            extra.push(match v {
                                'n' => '\n',
                                't' => '\t',
                                'r' => '\r',
                                x => x,
                            });
                            pos += 1;
                            col += 1;
                            continue;
                        }
                        if quote == b'"' {
                            warnings.push(json!({
                                "code": "UnknownEscape",
                                "message": format!("Unknown escape sequence \\{v} is kept as two characters"),
                                "line": bs_line,
                                "column": bs_col,
                            }));
                        } else if matches!(v, 'n' | 't' | 'r') {
                            warnings.push(json!({
                                "code": "SuspiciousEscape",
                                "message": format!(
                                    "In single quotes \\{v} is two characters (backslash and {v}); use double quotes for an escape sequence"
                                ),
                                "line": bs_line,
                                "column": bs_col,
                            }));
                        }
                    }
                    if buf_start.is_some() {
                        extra.push('\\');
                    }
                    continue;
                }
                if cb < 0x80 {
                    if buf_start.is_some() {
                        extra.push(cb as char);
                    }
                    if cb == b'\n' {
                        line += 1;
                        col = 1;
                    } else {
                        col += 1;
                    }
                    pos += 1;
                } else if buf_start.is_some() {
                    let ch = source[pos..].chars().next().unwrap();
                    extra.push(ch);
                    pos += ch.len_utf8();
                    col += 1;
                } else {
                    if (cb & 0xC0) != 0x80 {
                        col += 1;
                    }
                    pos += 1;
                }
            };

            let text_ref = if let Some(es) = buf_start {
                StrRef::from_extra(es, extra.len() - es)
            } else {
                StrRef::from_source(content_start, (pos - 1) - content_start)
            };
            tokens.push(ScanToken {
                kind: TokKind::String,
                loc: Span {
                    line: start_line,
                    column: start_col,
                    end_line,
                    end_column: end_col,
                },
                text: text_ref,
            });
            continue;
        }

        // Non-ASCII identifier start
        if b >= 0x80 {
            let ch = source[pos..].chars().next().unwrap();
            if ch.is_alphabetic() {
                pos += ch.len_utf8();
                col += 1;
                while pos < len {
                    let nb = bytes[pos];
                    if nb < 0x80 {
                        if (BYTE_FLAGS[nb as usize] & IDENT_CONT) != 0 {
                            pos += 1;
                            col += 1;
                        } else {
                            break;
                        }
                    } else {
                        let nc = source[pos..].chars().next().unwrap();
                        if nc.is_alphanumeric() {
                            pos += nc.len_utf8();
                            col += 1;
                        } else {
                            break;
                        }
                    }
                }
                tokens.push(ScanToken {
                    kind: TokKind::Ident,
                    loc: Span {
                        line: start_line,
                        column: start_col,
                        end_line: line,
                        end_column: col - 1,
                    },
                    text: StrRef::from_source(start, pos - start),
                });
                continue;
            }
            return Err(MslangError::at(
                error_code::ParseError,
                "Unexpected character",
                &err_span,
            ));
        }

        // Symbols / operators (all ASCII)
        let b1 = bytes.get(pos + 1).copied().unwrap_or(0);
        let b2 = bytes.get(pos + 2).copied().unwrap_or(0);
        let (kind, tok_len): (TokKind, usize) = match b {
            b'(' => (TokKind::LParen, 1),
            b')' => (TokKind::RParen, 1),
            b'{' => (TokKind::LBrace, 1),
            b'}' => (TokKind::RBrace, 1),
            b'[' => (TokKind::LBracket, 1),
            b']' => (TokKind::RBracket, 1),
            b';' => (TokKind::Semi, 1),
            b',' => (TokKind::Comma, 1),
            b'^' => (TokKind::BitXor, 1),
            b'.' => {
                if b1 == b'.' && b2 == b'.' {
                    (TokKind::DotDotDot, 3)
                } else {
                    (TokKind::Dot, 1)
                }
            }
            b':' => {
                if b1 == b':' {
                    (TokKind::ColonColon, 2)
                } else {
                    (TokKind::Colon, 1)
                }
            }
            b'?' => {
                if b1 == b'?' {
                    (TokKind::QuestionQuestion, 2)
                } else if b1 == b'.' && !b2.is_ascii_digit() {
                    (TokKind::QuestionDot, 2)
                } else {
                    (TokKind::Question, 1)
                }
            }
            b'=' => match b1 {
                b'=' => (TokKind::Eq, 2),
                b'>' => (TokKind::Arrow, 2),
                _ => (TokKind::Assign, 1),
            },
            b'!' => {
                if b1 == b'=' {
                    (TokKind::Neq, 2)
                } else {
                    (TokKind::Bang, 1)
                }
            }
            b'+' => match b1 {
                b'+' => (TokKind::PlusPlus, 2),
                b'=' => (TokKind::PlusAssign, 2),
                _ => (TokKind::Plus, 1),
            },
            b'-' => match b1 {
                b'-' => (TokKind::MinusMinus, 2),
                b'=' => (TokKind::MinusAssign, 2),
                _ => (TokKind::Minus, 1),
            },
            b'*' => {
                if b1 == b'=' {
                    (TokKind::StarAssign, 2)
                } else {
                    (TokKind::Star, 1)
                }
            }
            b'/' => {
                if b1 == b'=' {
                    (TokKind::SlashAssign, 2)
                } else {
                    (TokKind::Slash, 1)
                }
            }
            b'%' => {
                if b1 == b'=' {
                    (TokKind::PercentAssign, 2)
                } else {
                    (TokKind::Percent, 1)
                }
            }
            b'<' => match b1 {
                b'=' => (TokKind::Le, 2),
                b'<' => (TokKind::Shl, 2),
                _ => (TokKind::Lt, 1),
            },
            b'>' => match b1 {
                b'=' => (TokKind::Ge, 2),
                b'>' if b2 == b'>' => (TokKind::Ushr, 3),
                b'>' => (TokKind::Shr, 2),
                _ => (TokKind::Gt, 1),
            },
            b'&' => {
                if b1 == b'&' {
                    (TokKind::AndAnd, 2)
                } else {
                    (TokKind::BitAnd, 1)
                }
            }
            b'|' => {
                if b1 == b'|' {
                    (TokKind::OrOr, 2)
                } else {
                    (TokKind::BitOr, 1)
                }
            }
            _ => {
                return Err(MslangError::at(
                    error_code::ParseError,
                    "Unexpected character",
                    &err_span,
                ));
            }
        };

        pos += tok_len;
        col += tok_len as u32;
        tokens.push(ScanToken {
            kind,
            loc: Span {
                line: start_line,
                column: start_col,
                end_line: line,
                end_column: col - 1,
            },
            text: StrRef::from_source(start, tok_len),
        });
    }

    tokens.push(ScanToken {
        kind: TokKind::End,
        loc: Span {
            line,
            column: col,
            end_line: line,
            end_column: col,
        },
        text: StrRef::NONE,
    });

    Ok(ScanOutput {
        tokens,
        nums,
        extra,
        warnings,
    })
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
