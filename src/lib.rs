#![doc = include_str!("../README.md")]
pub mod lexer;
mod methods;
pub use methods::BuiltinMethod;
mod function;
pub use function::{FunctionParameter, FunctionSignature};
mod builtins;
pub mod constants;
mod parser;
mod runtime;
mod syntax;
pub use runtime::{Context, HostObject, RuntimeReference, Value, parse_timezone};
use serde_json::Value as Json;
use std::sync::{Arc, OnceLock};
use syntax::{Ast, Span};

pub const LANGUAGE_VERSION: &str = "3.5.1";
pub const REVISION: &str = "2026-10-04";
pub fn full_version() -> String {
    format!("{LANGUAGE_VERSION} ({REVISION})")
}

/// Limits native stack use by recursive parser, user calls and host conversions.
pub(crate) struct StackBudget(usize);
impl StackBudget {
    fn new() -> Self {
        let mark = 0u8;
        Self(std::ptr::from_ref(std::hint::black_box(&mark)).addr())
    }
    fn exhausted(&self) -> bool {
        let mark = 0u8;
        std::ptr::from_ref(std::hint::black_box(&mark))
            .addr()
            .abs_diff(self.0)
            > 1024 * 1024
    }
}
pub type Result<T> = std::result::Result<T, MslangError>;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MslangError {
    pub code: String,
    pub message: String,
    pub line: Option<u64>,
    pub column: Option<u64>,
    pub end_line: Option<u64>,
    pub end_column: Option<u64>,
}
impl MslangError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            line: None,
            column: None,
            end_line: None,
            end_column: None,
        }
    }
    fn at(code: &str, message: &str, loc: &Span) -> Self {
        Self::new(code, message).located(loc)
    }
    fn at_node(self, node: &Ast) -> Self {
        match node {
            Ast::Node(node) => self.located(&node.span),
            _ => self,
        }
    }
    fn located(mut self, loc: &Span) -> Self {
        if self.line.is_none() {
            self.line = Some(loc.line);
            self.column = Some(loc.column);
            self.end_line = Some(loc.end_line);
            self.end_column = Some(loc.end_column)
        }
        self
    }
}
impl std::fmt::Display for MslangError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if let (Some(l), Some(c)) = (self.line, self.column) {
            write!(f, "[{l}:{c}] ")?
        }
        f.write_str(&self.message)
    }
}
impl std::error::Error for MslangError {}
#[derive(Debug)]
struct ExportedAst(Json);
impl Drop for ExportedAst {
    fn drop(&mut self) {
        let mut pending = vec![self.0.take()];
        while let Some(node) = pending.pop() {
            match node {
                Json::Object(map) => {
                    for (key, value) in map {
                        // Source spans contain only four numbers and can drop in place.
                        if (value.is_object() || value.is_array()) && key != "loc" {
                            pending.push(value);
                        }
                    }
                }
                Json::Array(items) => pending.extend(items),
                _ => {}
            }
        }
    }
}

#[derive(Debug)]
struct SyntaxTree {
    root: Ast,
    exported: OnceLock<ExportedAst>,
}
impl SyntaxTree {
    fn new(root: Ast) -> Arc<Self> {
        Arc::new(Self {
            root,
            exported: OnceLock::new(),
        })
    }
}

#[derive(Clone, Debug)]
pub struct ParsedScript {
    source: String,
    ast: Arc<SyntaxTree>,
    warnings: Vec<Json>,
}
impl ParsedScript {
    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn to_ast(&self) -> &Json {
        &self
            .ast
            .exported
            .get_or_init(|| {
                let (kind, key) = if self.is_expression() {
                    ("Expression", "expression")
                } else {
                    ("Program", "body")
                };
                ExportedAst(Json::Object(
                    [
                        ("type".into(), Json::from(kind)),
                        ("version".into(), Json::from(1)),
                        (key.into(), self.ast.root.to_json()),
                    ]
                    .into_iter()
                    .collect(),
                ))
            })
            .0
    }
    pub fn warnings(&self) -> &[Json] {
        &self.warnings
    }
    pub fn is_expression(&self) -> bool {
        matches!(self.ast.root, Ast::Node(_))
    }
    pub fn create_context(&self) -> Context<'_> {
        Context::new(self)
    }
}
#[derive(Copy, Clone)]
enum Mode {
    Program,
    Expression,
    Auto,
}
fn parse_mode(source: &str, mode: Mode) -> Result<ParsedScript> {
    let (tokens, warnings) = lexer::scan(source)?;
    let mut p = parser::Parser::new(&tokens);
    let ast = match mode {
        Mode::Expression => p.expression(),
        Mode::Program => p.program(),
        Mode::Auto => p.expression().or_else(|first| {
            parser::Parser::new(&tokens).program().map_err(|other| {
                if (first.line, first.column) > (other.line, other.column) {
                    first
                } else {
                    other
                }
            })
        }),
    }?;
    Ok(ParsedScript {
        source: source.into(),
        ast: SyntaxTree::new(ast),
        warnings,
    })
}
pub fn parse_expression(source: &str) -> Result<ParsedScript> {
    parse_mode(source, Mode::Expression)
}
pub fn parse_program(source: &str) -> Result<ParsedScript> {
    parse_mode(source, Mode::Program)
}
pub fn parse(source: &str) -> Result<ParsedScript> {
    parse_mode(source, Mode::Auto)
}

/// Разбирает инструкции до указанной границы. Для полной программы используй parse_program.
pub fn parse_fragment(source: &str, ends: &lexer::TokenSet) -> Result<ParsedScript> {
    let (tokens, warnings) = lexer::scan(source)?;
    let ast = parser::Parser::new(&tokens).fragment(ends)?;
    Ok(ParsedScript {
        source: source.into(),
        ast: SyntaxTree::new(ast),
        warnings,
    })
}
