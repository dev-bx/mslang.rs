//! Execution tree. Node schemas are static and child values are stored in field order.
use serde_json::{Map, Value as Json};
use std::ops::Index;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    pub line: u64,
    pub column: u64,
    pub end_line: u64,
    pub end_column: u64,
}

impl Span {
    pub fn through(self, end: Self) -> Self {
        Self {
            end_line: end.end_line,
            end_column: end.end_column,
            ..self
        }
    }

    pub fn to_json(self) -> Json {
        Json::Object(
            [
                ("line".into(), self.line.into()),
                ("column".into(), self.column.into()),
                ("endLine".into(), self.end_line.into()),
                ("endColumn".into(), self.end_column.into()),
            ]
            .into_iter()
            .collect(),
        )
    }
}

#[derive(Debug)]
pub(crate) enum Ast {
    Scalar(Json),
    List(Vec<Ast>),
    Node(Box<Node>),
}

#[derive(Debug)]
pub(crate) struct Node {
    pub kind: &'static str,
    pub span: Span,
    keys: &'static [&'static str],
    fields: Box<[Ast]>,
}

impl Ast {
    pub const NULL: Self = Self::Scalar(Json::Null);

    pub fn node<const N: usize>(
        kind: &'static str,
        span: Span,
        keys: &'static [&'static str; N],
        fields: [Ast; N],
    ) -> Self {
        Self::Node(Box::new(Node {
            kind,
            span,
            keys,
            fields: Box::new(fields),
        }))
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Node(n) => n.kind,
            _ => "",
        }
    }
    pub fn span(&self) -> Span {
        match self {
            Self::Node(n) => n.span,
            _ => unreachable!("expected syntax node"),
        }
    }
    pub fn relocate(&mut self, span: Span) {
        let Self::Node(n) = self else {
            unreachable!("expected syntax node")
        };
        n.span = span;
    }
    pub fn get(&self, key: &str) -> Option<&Self> {
        let Self::Node(n) = self else { return None };
        n.keys.iter().position(|&k| k == key).map(|i| &n.fields[i])
    }
    pub fn scalar(&self) -> &Json {
        match self {
            Self::Scalar(value) => value,
            _ => &Json::Null,
        }
    }
    pub fn list(&self) -> Option<&[Ast]> {
        match self {
            Self::List(items) => Some(items),
            _ => None,
        }
    }
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Scalar(Json::Null))
    }

    /// Left-associative expressions can be much deeper than the parser's call stack.
    pub fn to_json(&self) -> Json {
        enum Frame<'a> {
            Visit(&'a Ast),
            FinishList(usize),
            FinishNode(&'a Node),
        }
        let mut frames = vec![Frame::Visit(self)];
        let mut values = Vec::new();
        while let Some(frame) = frames.pop() {
            match frame {
                Frame::Visit(Self::Scalar(value)) => values.push(value.clone()),
                Frame::Visit(Self::List(items)) => {
                    frames.push(Frame::FinishList(items.len()));
                    frames.extend(items.iter().rev().map(Frame::Visit));
                }
                Frame::Visit(Self::Node(node)) => {
                    frames.push(Frame::FinishNode(node));
                    frames.extend(node.fields.iter().rev().map(Frame::Visit));
                }
                Frame::FinishList(len) => {
                    let items = values.split_off(values.len() - len);
                    values.push(Json::Array(items));
                }
                Frame::FinishNode(node) => {
                    let start = values.len() - node.keys.len();
                    let mut map = Map::with_capacity(node.keys.len() + 2);
                    map.insert("type".into(), node.kind.into());
                    map.insert("loc".into(), node.span.to_json());
                    for (&key, value) in node.keys.iter().zip(values.drain(start..)) {
                        map.insert(key.into(), value);
                    }
                    values.push(Json::Object(map));
                }
            }
        }
        values.pop().unwrap()
    }
}

impl Index<&str> for Ast {
    type Output = Self;
    fn index(&self, key: &str) -> &Self {
        self.get(key).unwrap_or(&Self::NULL)
    }
}

impl From<Json> for Ast {
    fn from(v: Json) -> Self {
        Self::Scalar(v)
    }
}
impl From<&str> for Ast {
    fn from(v: &str) -> Self {
        Self::Scalar(Json::from(v))
    }
}
impl From<String> for Ast {
    fn from(v: String) -> Self {
        Self::Scalar(Json::String(v))
    }
}
impl From<bool> for Ast {
    fn from(v: bool) -> Self {
        Self::Scalar(Json::Bool(v))
    }
}
impl From<Vec<Ast>> for Ast {
    fn from(v: Vec<Ast>) -> Self {
        Self::List(v)
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        // Also drain partial trees discarded by the parser on an error.
        let mut pending = std::mem::take(&mut self.fields).into_vec();
        while let Some(value) = pending.pop() {
            match value {
                Ast::Node(mut node) => pending.extend(std::mem::take(&mut node.fields).into_vec()),
                Ast::List(items) => pending.extend(items),
                Ast::Scalar(_) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Value, parse_expression, parse_program};

    #[test]
    fn long_expression_executes_and_exports_on_demand() {
        let terms = 8_000;
        let source = std::iter::repeat_n("1", terms)
            .collect::<Vec<_>>()
            .join("+");
        let script = parse_expression(&source).unwrap();
        assert_eq!(
            script.create_context().exec().unwrap(),
            Value::Number(terms as f64)
        );
        assert!(script.ast.exported.get().is_none());

        // Exporting and dropping this left-leaning tree must also be iterative.
        let clone = script.clone();
        let exported = script.to_ast();
        assert!(std::ptr::eq(clone.to_ast(), exported));
        let mut node = &exported["expression"];
        for _ in 1..terms {
            assert_eq!(node["type"], "Binary");
            assert_eq!(node["right"]["value"], 1);
            node = &node["left"];
        }
        assert_eq!(node["value"], 1);
        assert!(parse_expression(&(source + "+")).is_err());
    }

    #[test]
    fn absent_return_argument_inherits_parent_error_location() {
        let script = parse_program("\nreturn;").unwrap();
        let mut ctx = script.create_context();
        ctx.limit_steps = 1;
        let error = ctx.exec().unwrap_err();
        assert_eq!(error.code, "StepLimit");
        assert_eq!((error.line, error.column), (Some(2), Some(1)));
    }
}
