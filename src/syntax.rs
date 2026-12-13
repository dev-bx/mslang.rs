//! Compact arena-backed execution tree.
//!
//! All syntax nodes and child lists live in contiguous flat vectors, and string
//! slices borrow directly from the owned source buffer (or a small side buffer
//! for unescaped string literals). Dropping a tree is O(1) without recursion.
use serde_json::{Map, Number, Value as Json};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub line: u32,
    pub column: u32,
    pub end_line: u32,
    pub end_column: u32,
}

impl Span {
    #[inline]
    pub fn through(self, end: Self) -> Self {
        Self {
            end_line: end.end_line,
            end_column: end.end_column,
            ..self
        }
    }

    pub fn to_json(self) -> Json {
        let mut map = Map::with_capacity(4);
        map.insert("line".into(), Json::from(self.line));
        map.insert("column".into(), Json::from(self.column));
        map.insert("endLine".into(), Json::from(self.end_line));
        map.insert("endColumn".into(), Json::from(self.end_column));
        Json::Object(map)
    }
}

/// Index into `SyntaxTree::nodes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NodeId(pub u32);

/// Optional node index packed into 4 bytes (`u32::MAX` = absent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OptNodeId(u32);

impl OptNodeId {
    pub const NONE: Self = Self(u32::MAX);

    #[inline]
    pub fn some(id: NodeId) -> Self {
        debug_assert!(id.0 != u32::MAX);
        Self(id.0)
    }

    #[inline]
    pub fn get(self) -> Option<NodeId> {
        if self.0 == u32::MAX {
            None
        } else {
            Some(NodeId(self.0))
        }
    }

    #[inline]
    pub fn is_none(self) -> bool {
        self.0 == u32::MAX
    }
}

/// Contiguous slice of child `NodeId`s stored in `SyntaxTree::lists`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ListSpan {
    pub start: u32,
    pub len: u32,
}

impl ListSpan {
    pub const EMPTY: Self = Self { start: 0, len: 0 };
}

/// Compact string reference into either `SyntaxTree::source` or `SyntaxTree::extra`.
///
/// The high bit of `len_and_flag` selects the backing buffer (`0` = `source`,
/// `1` = `extra`). `u32::MAX` for both fields represents `NONE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StrRef {
    start: u32,
    len_and_flag: u32,
}

impl StrRef {
    const EXTRA_BIT: u32 = 1 << 31;
    pub const NONE: Self = Self {
        start: u32::MAX,
        len_and_flag: u32::MAX,
    };

    #[inline]
    pub fn from_source(start: usize, len: usize) -> Self {
        debug_assert!(start <= u32::MAX as usize && len < Self::EXTRA_BIT as usize);
        Self {
            start: start as u32,
            len_and_flag: len as u32,
        }
    }

    #[inline]
    pub fn from_extra(start: usize, len: usize) -> Self {
        debug_assert!(start <= u32::MAX as usize && len < Self::EXTRA_BIT as usize);
        Self {
            start: start as u32,
            len_and_flag: (len as u32) | Self::EXTRA_BIT,
        }
    }

    #[inline]
    pub fn raw_start(self) -> usize {
        self.start as usize
    }

    #[inline]
    pub fn is_none(self) -> bool {
        self.start == u32::MAX && self.len_and_flag == u32::MAX
    }

    #[inline]
    pub fn resolve<'a>(self, source: &'a str, extra: &'a str) -> &'a str {
        debug_assert!(!self.is_none());
        let start = self.start as usize;
        let len = (self.len_and_flag & !Self::EXTRA_BIT) as usize;
        if (self.len_and_flag & Self::EXTRA_BIT) != 0 {
            &extra[start..start + len]
        } else {
            &source[start..start + len]
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum NumLit {
    Int(i64),
    Float(f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum VarKind {
    Let,
    Var,
    Const,
}

impl VarKind {
    #[inline]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Let => "let",
            Self::Var => "var",
            Self::Const => "const",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum FnKind {
    Function,
    FunctionDeclaration,
    Method,
}

impl FnKind {
    #[inline]
    pub fn ast_type(self) -> &'static str {
        match self {
            Self::Function => "Function",
            Self::FunctionDeclaration => "FunctionDeclaration",
            Self::Method => "Method",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum UnaryOp {
    Neg,
    Pos,
    Not,
    Typeof,
}

impl UnaryOp {
    #[inline]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Neg => "-",
            Self::Pos => "+",
            Self::Not => "!",
            Self::Typeof => "typeof",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum UpdateOp {
    Inc,
    Dec,
}

impl UpdateOp {
    #[inline]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inc => "++",
            Self::Dec => "--",
        }
    }

    #[inline]
    pub fn bin_op(self) -> BinOp {
        match self {
            Self::Inc => BinOp::Add,
            Self::Dec => BinOp::Sub,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum LogicalOp {
    And,
    Or,
    Nullish,
}

impl LogicalOp {
    #[inline]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::And => "&&",
            Self::Or => "||",
            Self::Nullish => "??",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum AssignOp {
    Assign,
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
    ModAssign,
}

impl AssignOp {
    #[inline]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Assign => "=",
            Self::AddAssign => "+=",
            Self::SubAssign => "-=",
            Self::MulAssign => "*=",
            Self::DivAssign => "/=",
            Self::ModAssign => "%=",
        }
    }

    #[inline]
    pub fn bin_op(self) -> Option<BinOp> {
        match self {
            Self::Assign => None,
            Self::AddAssign => Some(BinOp::Add),
            Self::SubAssign => Some(BinOp::Sub),
            Self::MulAssign => Some(BinOp::Mul),
            Self::DivAssign => Some(BinOp::Div),
            Self::ModAssign => Some(BinOp::Mod),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Ushr,
    Eq,
    Neq,
    Lt,
    Gt,
    Le,
    Ge,
    Instanceof,
}

impl BinOp {
    #[inline]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Mod => "%",
            Self::BitAnd => "&",
            Self::BitOr => "|",
            Self::BitXor => "^",
            Self::Shl => "<<",
            Self::Shr => ">>",
            Self::Ushr => ">>>",
            Self::Eq => "==",
            Self::Neq => "!=",
            Self::Lt => "<",
            Self::Gt => ">",
            Self::Le => "<=",
            Self::Ge => ">=",
            Self::Instanceof => "instanceof",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FnData {
    pub kind: FnKind,
    pub arrow: bool,
    pub name: StrRef,
    pub params: ListSpan,
    pub body: ListSpan,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ClassData {
    pub name: StrRef,
    pub super_class: StrRef,
    pub methods: ListSpan,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ForData {
    pub init: ListSpan,
    pub test: OptNodeId,
    pub update: ListSpan,
    pub body: NodeId,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ForOfData {
    pub kind: Option<VarKind>,
    pub name: StrRef,
    pub iterable: NodeId,
    pub body: NodeId,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TryData {
    pub block: NodeId,
    pub param: StrRef,
    pub handler: OptNodeId,
    pub finalizer: OptNodeId,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum NodeKind {
    LitNull,
    LitBool(bool),
    LitInt(i64),
    LitFloat(f64),
    LitStr(StrRef),
    Identifier(StrRef),
    This,
    ExpressionStatement(NodeId),
    Block(ListSpan),
    Return(OptNodeId),
    Throw(OptNodeId),
    Break,
    Continue,
    Exists(NodeId),
    Spread(NodeId),
    Unary {
        op: UnaryOp,
        arg: NodeId,
    },
    Update {
        op: UpdateOp,
        prefix: bool,
        arg: NodeId,
    },
    Binary {
        op: BinOp,
        left: NodeId,
        right: NodeId,
    },
    Logical {
        op: LogicalOp,
        left: NodeId,
        right: NodeId,
    },
    Assignment {
        op: AssignOp,
        target: NodeId,
        value: NodeId,
    },
    Conditional {
        test: NodeId,
        consequent: NodeId,
        alternate: NodeId,
    },
    If {
        test: NodeId,
        consequent: NodeId,
        alternate: OptNodeId,
    },
    While {
        test: NodeId,
        body: NodeId,
    },
    For(u32),
    ForOf(u32),
    VariableDeclaration {
        kind: VarKind,
        name: StrRef,
        init: OptNodeId,
    },
    MemberIdent {
        object: NodeId,
        property: StrRef,
        optional: bool,
    },
    MemberComputed {
        object: NodeId,
        property: NodeId,
        optional: bool,
    },
    Call {
        callee: NodeId,
        arguments: ListSpan,
        optional: bool,
    },
    New {
        callee: StrRef,
        arguments: ListSpan,
    },
    SuperCall {
        method: StrRef,
        arguments: ListSpan,
    },
    Array(ListSpan),
    KeyedElement {
        key: NodeId,
        value: NodeId,
    },
    Object(ListSpan),
    Property {
        key: StrRef,
        value: NodeId,
    },
    Param {
        name: StrRef,
        rest: bool,
        default: OptNodeId,
    },
    Function(u32),
    ClassDeclaration(u32),
    Switch {
        discriminant: NodeId,
        cases: ListSpan,
    },
    SwitchCase {
        test: OptNodeId,
        body: ListSpan,
    },
    Try(u32),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AstNode {
    pub span: Span,
    pub kind: NodeKind,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Root {
    Expression(NodeId),
    Program(ListSpan),
}

#[derive(Debug)]
pub(crate) struct ExportedAst(pub Json);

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
pub(crate) struct SyntaxTree {
    pub source: String,
    pub extra: String,
    pub nodes: Vec<AstNode>,
    pub lists: Vec<NodeId>,
    pub functions: Vec<FnData>,
    pub classes: Vec<ClassData>,
    pub fors: Vec<ForData>,
    pub for_ofs: Vec<ForOfData>,
    pub tries: Vec<TryData>,
    pub root: Root,
    pub exported: OnceLock<ExportedAst>,
}

impl SyntaxTree {
    pub fn with_capacity(extra: String, node_cap: usize, list_cap: usize) -> Self {
        Self {
            source: String::new(),
            extra,
            nodes: Vec::with_capacity(node_cap),
            lists: Vec::with_capacity(list_cap),
            functions: Vec::new(),
            classes: Vec::new(),
            fors: Vec::new(),
            for_ofs: Vec::new(),
            tries: Vec::new(),
            root: Root::Program(ListSpan::EMPTY),
            exported: OnceLock::new(),
        }
    }

    pub fn clear_keeping_extra(&mut self, initial_extra_len: usize) {
        self.nodes.clear();
        self.lists.clear();
        self.extra.truncate(initial_extra_len);
        self.functions.clear();
        self.classes.clear();
        self.fors.clear();
        self.for_ofs.clear();
        self.tries.clear();
    }

    #[inline]
    pub fn push_node(&mut self, span: Span, kind: NodeKind) -> NodeId {
        debug_assert!(self.nodes.len() < u32::MAX as usize);
        let id = NodeId(self.nodes.len() as u32);
        self.nodes.push(AstNode { span, kind });
        id
    }

    #[inline]
    pub fn push_list(&mut self, items: &[NodeId]) -> ListSpan {
        if items.is_empty() {
            return ListSpan::EMPTY;
        }
        debug_assert!(self.lists.len() + items.len() <= u32::MAX as usize);
        let start = self.lists.len() as u32;
        self.lists.extend_from_slice(items);
        ListSpan {
            start,
            len: items.len() as u32,
        }
    }

    #[inline]
    pub fn push_function(&mut self, span: Span, data: FnData) -> NodeId {
        let idx = self.functions.len() as u32;
        self.functions.push(data);
        self.push_node(span, NodeKind::Function(idx))
    }

    #[inline]
    pub fn push_class(&mut self, span: Span, data: ClassData) -> NodeId {
        let idx = self.classes.len() as u32;
        self.classes.push(data);
        self.push_node(span, NodeKind::ClassDeclaration(idx))
    }

    #[inline]
    pub fn push_for(&mut self, span: Span, data: ForData) -> NodeId {
        let idx = self.fors.len() as u32;
        self.fors.push(data);
        self.push_node(span, NodeKind::For(idx))
    }

    #[inline]
    pub fn push_for_of(&mut self, span: Span, data: ForOfData) -> NodeId {
        let idx = self.for_ofs.len() as u32;
        self.for_ofs.push(data);
        self.push_node(span, NodeKind::ForOf(idx))
    }

    #[inline]
    pub fn push_try(&mut self, span: Span, data: TryData) -> NodeId {
        let idx = self.tries.len() as u32;
        self.tries.push(data);
        self.push_node(span, NodeKind::Try(idx))
    }

    #[inline]
    pub fn push_extra_str(&mut self, text: &str) -> StrRef {
        let start = self.extra.len();
        self.extra.push_str(text);
        StrRef::from_extra(start, text.len())
    }

    #[inline]
    pub fn kind(&self, id: NodeId) -> &NodeKind {
        &self.nodes[id.0 as usize].kind
    }

    #[inline]
    pub fn span(&self, id: NodeId) -> Span {
        self.nodes[id.0 as usize].span
    }

    #[inline]
    pub fn relocate(&mut self, id: NodeId, span: Span) {
        self.nodes[id.0 as usize].span = span;
    }

    #[inline]
    pub fn list(&self, range: ListSpan) -> &[NodeId] {
        let start = range.start as usize;
        &self.lists[start..start + range.len as usize]
    }

    #[inline]
    pub fn fn_data(&self, idx: u32) -> &FnData {
        &self.functions[idx as usize]
    }

    #[inline]
    pub fn class_data(&self, idx: u32) -> &ClassData {
        &self.classes[idx as usize]
    }

    #[inline]
    pub fn for_data(&self, idx: u32) -> &ForData {
        &self.fors[idx as usize]
    }

    #[inline]
    pub fn for_of_data(&self, idx: u32) -> &ForOfData {
        &self.for_ofs[idx as usize]
    }

    #[inline]
    pub fn try_data(&self, idx: u32) -> &TryData {
        &self.tries[idx as usize]
    }

    #[inline]
    pub fn str(&self, r: StrRef) -> &str {
        r.resolve(&self.source, &self.extra)
    }

    #[inline]
    pub fn opt_str(&self, r: StrRef) -> Option<&str> {
        if r.is_none() {
            None
        } else {
            Some(r.resolve(&self.source, &self.extra))
        }
    }

    #[inline]
    pub fn is_expression(&self) -> bool {
        matches!(self.root, Root::Expression(_))
    }

    /// Iterative export to public JSON AST (handles arbitrarily deep chains).
    pub fn to_root_json(&self) -> Json {
        enum Frame {
            VisitNode(NodeId),
            VisitOpt(OptNodeId),
            VisitList(ListSpan),
            FinishList(usize),
            FinishNode(NodeId),
        }

        let mut frames = Vec::with_capacity(64);
        match self.root {
            Root::Expression(id) => frames.push(Frame::VisitNode(id)),
            Root::Program(list) => frames.push(Frame::VisitList(list)),
        }
        let mut values: Vec<Json> = Vec::with_capacity(64);

        let opt_str_json = |r: StrRef| -> Json {
            match self.opt_str(r) {
                Some(s) => Json::String(s.to_owned()),
                None => Json::Null,
            }
        };

        while let Some(frame) = frames.pop() {
            match frame {
                Frame::VisitOpt(opt) => match opt.get() {
                    Some(id) => frames.push(Frame::VisitNode(id)),
                    None => values.push(Json::Null),
                },
                Frame::VisitList(range) => {
                    let items = self.list(range);
                    frames.push(Frame::FinishList(items.len()));
                    for &id in items.iter().rev() {
                        frames.push(Frame::VisitNode(id));
                    }
                }
                Frame::FinishList(len) => {
                    let items = values.split_off(values.len() - len);
                    values.push(Json::Array(items));
                }
                Frame::VisitNode(id) => {
                    frames.push(Frame::FinishNode(id));
                    match self.nodes[id.0 as usize].kind {
                        NodeKind::LitNull
                        | NodeKind::LitBool(_)
                        | NodeKind::LitInt(_)
                        | NodeKind::LitFloat(_)
                        | NodeKind::LitStr(_)
                        | NodeKind::Identifier(_)
                        | NodeKind::This
                        | NodeKind::Break
                        | NodeKind::Continue => {}
                        NodeKind::ExpressionStatement(child)
                        | NodeKind::Exists(child)
                        | NodeKind::Spread(child)
                        | NodeKind::Unary { arg: child, .. }
                        | NodeKind::Update { arg: child, .. }
                        | NodeKind::Property { value: child, .. }
                        | NodeKind::MemberIdent { object: child, .. } => {
                            frames.push(Frame::VisitNode(child));
                        }
                        NodeKind::Return(opt)
                        | NodeKind::Throw(opt)
                        | NodeKind::VariableDeclaration { init: opt, .. }
                        | NodeKind::Param { default: opt, .. } => {
                            frames.push(Frame::VisitOpt(opt));
                        }
                        NodeKind::Block(list)
                        | NodeKind::Array(list)
                        | NodeKind::Object(list)
                        | NodeKind::New {
                            arguments: list, ..
                        }
                        | NodeKind::SuperCall {
                            arguments: list, ..
                        } => {
                            frames.push(Frame::VisitList(list));
                        }
                        NodeKind::ClassDeclaration(idx) => {
                            frames.push(Frame::VisitList(self.classes[idx as usize].methods));
                        }
                        NodeKind::Binary { left, right, .. }
                        | NodeKind::Logical { left, right, .. }
                        | NodeKind::Assignment {
                            target: left,
                            value: right,
                            ..
                        }
                        | NodeKind::While {
                            test: left,
                            body: right,
                        }
                        | NodeKind::KeyedElement {
                            key: left,
                            value: right,
                        }
                        | NodeKind::MemberComputed {
                            object: left,
                            property: right,
                            ..
                        } => {
                            frames.push(Frame::VisitNode(right));
                            frames.push(Frame::VisitNode(left));
                        }
                        NodeKind::Conditional {
                            test,
                            consequent,
                            alternate,
                        } => {
                            frames.push(Frame::VisitNode(alternate));
                            frames.push(Frame::VisitNode(consequent));
                            frames.push(Frame::VisitNode(test));
                        }
                        NodeKind::If {
                            test,
                            consequent,
                            alternate,
                        } => {
                            frames.push(Frame::VisitOpt(alternate));
                            frames.push(Frame::VisitNode(consequent));
                            frames.push(Frame::VisitNode(test));
                        }
                        NodeKind::For(idx) => {
                            let f = self.fors[idx as usize];
                            frames.push(Frame::VisitNode(f.body));
                            frames.push(Frame::VisitList(f.update));
                            frames.push(Frame::VisitOpt(f.test));
                            frames.push(Frame::VisitList(f.init));
                        }
                        NodeKind::ForOf(idx) => {
                            let f = self.for_ofs[idx as usize];
                            frames.push(Frame::VisitNode(f.body));
                            frames.push(Frame::VisitNode(f.iterable));
                        }
                        NodeKind::Call {
                            callee, arguments, ..
                        } => {
                            frames.push(Frame::VisitList(arguments));
                            frames.push(Frame::VisitNode(callee));
                        }
                        NodeKind::Function(idx) => {
                            let f = self.functions[idx as usize];
                            frames.push(Frame::VisitList(f.body));
                            frames.push(Frame::VisitList(f.params));
                        }
                        NodeKind::Switch {
                            discriminant,
                            cases,
                        } => {
                            frames.push(Frame::VisitList(cases));
                            frames.push(Frame::VisitNode(discriminant));
                        }
                        NodeKind::SwitchCase { test, body } => {
                            frames.push(Frame::VisitList(body));
                            frames.push(Frame::VisitOpt(test));
                        }
                        NodeKind::Try(idx) => {
                            let t = self.tries[idx as usize];
                            frames.push(Frame::VisitOpt(t.finalizer));
                            frames.push(Frame::VisitOpt(t.handler));
                            frames.push(Frame::VisitNode(t.block));
                        }
                    }
                }
                Frame::FinishNode(id) => {
                    let node = self.nodes[id.0 as usize];
                    let loc = node.span.to_json();
                    let mut map = Map::with_capacity(6);
                    match node.kind {
                        NodeKind::LitNull => {
                            map.insert("type".into(), "Literal".into());
                            map.insert("loc".into(), loc);
                            map.insert("value".into(), Json::Null);
                        }
                        NodeKind::LitBool(b) => {
                            map.insert("type".into(), "Literal".into());
                            map.insert("loc".into(), loc);
                            map.insert("value".into(), Json::Bool(b));
                        }
                        NodeKind::LitInt(n) => {
                            map.insert("type".into(), "Literal".into());
                            map.insert("loc".into(), loc);
                            map.insert("value".into(), Json::Number(Number::from(n)));
                        }
                        NodeKind::LitFloat(f) => {
                            map.insert("type".into(), "Literal".into());
                            map.insert("loc".into(), loc);
                            map.insert(
                                "value".into(),
                                Number::from_f64(f).map_or(Json::Null, Json::Number),
                            );
                        }
                        NodeKind::LitStr(s) => {
                            map.insert("type".into(), "Literal".into());
                            map.insert("loc".into(), loc);
                            map.insert("value".into(), self.str(s).into());
                        }
                        NodeKind::Identifier(name) => {
                            map.insert("type".into(), "Identifier".into());
                            map.insert("loc".into(), loc);
                            map.insert("name".into(), self.str(name).into());
                        }
                        NodeKind::This => {
                            map.insert("type".into(), "This".into());
                            map.insert("loc".into(), loc);
                        }
                        NodeKind::Break => {
                            map.insert("type".into(), "Break".into());
                            map.insert("loc".into(), loc);
                        }
                        NodeKind::Continue => {
                            map.insert("type".into(), "Continue".into());
                            map.insert("loc".into(), loc);
                        }
                        NodeKind::ExpressionStatement(_) => {
                            let expr = values.pop().unwrap();
                            map.insert("type".into(), "ExpressionStatement".into());
                            map.insert("loc".into(), loc);
                            map.insert("expression".into(), expr);
                        }
                        NodeKind::Block(_) => {
                            let body = values.pop().unwrap();
                            map.insert("type".into(), "Block".into());
                            map.insert("loc".into(), loc);
                            map.insert("body".into(), body);
                        }
                        NodeKind::Return(_) => {
                            let arg = values.pop().unwrap();
                            map.insert("type".into(), "Return".into());
                            map.insert("loc".into(), loc);
                            map.insert("argument".into(), arg);
                        }
                        NodeKind::Throw(_) => {
                            let arg = values.pop().unwrap();
                            map.insert("type".into(), "Throw".into());
                            map.insert("loc".into(), loc);
                            map.insert("argument".into(), arg);
                        }
                        NodeKind::Exists(_) => {
                            let arg = values.pop().unwrap();
                            map.insert("type".into(), "Exists".into());
                            map.insert("loc".into(), loc);
                            map.insert("argument".into(), arg);
                        }
                        NodeKind::Spread(_) => {
                            let arg = values.pop().unwrap();
                            map.insert("type".into(), "Spread".into());
                            map.insert("loc".into(), loc);
                            map.insert("argument".into(), arg);
                        }
                        NodeKind::Unary { op, .. } => {
                            let arg = values.pop().unwrap();
                            map.insert("type".into(), "Unary".into());
                            map.insert("loc".into(), loc);
                            map.insert("operator".into(), op.as_str().into());
                            map.insert("argument".into(), arg);
                        }
                        NodeKind::Update { op, prefix, .. } => {
                            let arg = values.pop().unwrap();
                            map.insert("type".into(), "Update".into());
                            map.insert("loc".into(), loc);
                            map.insert("operator".into(), op.as_str().into());
                            map.insert("prefix".into(), prefix.into());
                            map.insert("argument".into(), arg);
                        }
                        NodeKind::Binary { op, .. } => {
                            let right = values.pop().unwrap();
                            let left = values.pop().unwrap();
                            map.insert("type".into(), "Binary".into());
                            map.insert("loc".into(), loc);
                            map.insert("operator".into(), op.as_str().into());
                            map.insert("left".into(), left);
                            map.insert("right".into(), right);
                        }
                        NodeKind::Logical { op, .. } => {
                            let right = values.pop().unwrap();
                            let left = values.pop().unwrap();
                            map.insert("type".into(), "Logical".into());
                            map.insert("loc".into(), loc);
                            map.insert("operator".into(), op.as_str().into());
                            map.insert("left".into(), left);
                            map.insert("right".into(), right);
                        }
                        NodeKind::Assignment { op, .. } => {
                            let value = values.pop().unwrap();
                            let target = values.pop().unwrap();
                            map.insert("type".into(), "Assignment".into());
                            map.insert("loc".into(), loc);
                            map.insert("operator".into(), op.as_str().into());
                            map.insert("target".into(), target);
                            map.insert("value".into(), value);
                        }
                        NodeKind::Conditional { .. } => {
                            let alternate = values.pop().unwrap();
                            let consequent = values.pop().unwrap();
                            let test = values.pop().unwrap();
                            map.insert("type".into(), "Conditional".into());
                            map.insert("loc".into(), loc);
                            map.insert("test".into(), test);
                            map.insert("consequent".into(), consequent);
                            map.insert("alternate".into(), alternate);
                        }
                        NodeKind::If { .. } => {
                            let alternate = values.pop().unwrap();
                            let consequent = values.pop().unwrap();
                            let test = values.pop().unwrap();
                            map.insert("type".into(), "If".into());
                            map.insert("loc".into(), loc);
                            map.insert("test".into(), test);
                            map.insert("consequent".into(), consequent);
                            map.insert("alternate".into(), alternate);
                        }
                        NodeKind::While { .. } => {
                            let body = values.pop().unwrap();
                            let test = values.pop().unwrap();
                            map.insert("type".into(), "While".into());
                            map.insert("loc".into(), loc);
                            map.insert("test".into(), test);
                            map.insert("body".into(), body);
                        }
                        NodeKind::For(_) => {
                            let body = values.pop().unwrap();
                            let update = values.pop().unwrap();
                            let test = values.pop().unwrap();
                            let init = values.pop().unwrap();
                            map.insert("type".into(), "For".into());
                            map.insert("loc".into(), loc);
                            map.insert("init".into(), init);
                            map.insert("test".into(), test);
                            map.insert("update".into(), update);
                            map.insert("body".into(), body);
                        }
                        NodeKind::ForOf(idx) => {
                            let f = self.for_ofs[idx as usize];
                            let body = values.pop().unwrap();
                            let iterable = values.pop().unwrap();
                            map.insert("type".into(), "ForOf".into());
                            map.insert("loc".into(), loc);
                            map.insert(
                                "kind".into(),
                                f.kind.map_or(Json::Null, |k| k.as_str().into()),
                            );
                            map.insert("name".into(), opt_str_json(f.name));
                            map.insert("iterable".into(), iterable);
                            map.insert("body".into(), body);
                        }
                        NodeKind::VariableDeclaration { kind, name, .. } => {
                            let init = values.pop().unwrap();
                            map.insert("type".into(), "VariableDeclaration".into());
                            map.insert("loc".into(), loc);
                            map.insert("kind".into(), kind.as_str().into());
                            map.insert("name".into(), self.str(name).into());
                            map.insert("init".into(), init);
                        }
                        NodeKind::MemberIdent {
                            property, optional, ..
                        } => {
                            let object = values.pop().unwrap();
                            map.insert("type".into(), "Member".into());
                            map.insert("loc".into(), loc);
                            map.insert("object".into(), object);
                            map.insert("computed".into(), false.into());
                            map.insert("optional".into(), optional.into());
                            map.insert("property".into(), self.str(property).into());
                        }
                        NodeKind::MemberComputed { optional, .. } => {
                            let prop_json = values.pop().unwrap();
                            let object = values.pop().unwrap();
                            map.insert("type".into(), "Member".into());
                            map.insert("loc".into(), loc);
                            map.insert("object".into(), object);
                            map.insert("computed".into(), true.into());
                            map.insert("optional".into(), optional.into());
                            map.insert("property".into(), prop_json);
                        }
                        NodeKind::Call { optional, .. } => {
                            let arguments = values.pop().unwrap();
                            let callee = values.pop().unwrap();
                            map.insert("type".into(), "Call".into());
                            map.insert("loc".into(), loc);
                            map.insert("callee".into(), callee);
                            map.insert("optional".into(), optional.into());
                            map.insert("arguments".into(), arguments);
                        }
                        NodeKind::New { callee, .. } => {
                            let arguments = values.pop().unwrap();
                            map.insert("type".into(), "New".into());
                            map.insert("loc".into(), loc);
                            map.insert("callee".into(), self.str(callee).into());
                            map.insert("arguments".into(), arguments);
                        }
                        NodeKind::SuperCall { method, .. } => {
                            let arguments = values.pop().unwrap();
                            map.insert("type".into(), "SuperCall".into());
                            map.insert("loc".into(), loc);
                            map.insert("method".into(), opt_str_json(method));
                            map.insert("arguments".into(), arguments);
                        }
                        NodeKind::Array(_) => {
                            let elements = values.pop().unwrap();
                            map.insert("type".into(), "Array".into());
                            map.insert("loc".into(), loc);
                            map.insert("elements".into(), elements);
                        }
                        NodeKind::KeyedElement { .. } => {
                            let value = values.pop().unwrap();
                            let key = values.pop().unwrap();
                            map.insert("type".into(), "KeyedElement".into());
                            map.insert("loc".into(), loc);
                            map.insert("key".into(), key);
                            map.insert("value".into(), value);
                        }
                        NodeKind::Object(_) => {
                            let properties = values.pop().unwrap();
                            map.insert("type".into(), "Object".into());
                            map.insert("loc".into(), loc);
                            map.insert("properties".into(), properties);
                        }
                        NodeKind::Property { key, .. } => {
                            let value = values.pop().unwrap();
                            map.insert("type".into(), "Property".into());
                            map.insert("loc".into(), loc);
                            map.insert("key".into(), self.str(key).into());
                            map.insert("value".into(), value);
                        }
                        NodeKind::Param { name, rest, .. } => {
                            let default = values.pop().unwrap();
                            map.insert("type".into(), "Param".into());
                            map.insert("loc".into(), loc);
                            map.insert("name".into(), self.str(name).into());
                            map.insert("rest".into(), rest.into());
                            map.insert("default".into(), default);
                        }
                        NodeKind::Function(idx) => {
                            let f = self.functions[idx as usize];
                            let body = values.pop().unwrap();
                            let params = values.pop().unwrap();
                            map.insert("type".into(), f.kind.ast_type().into());
                            map.insert("loc".into(), loc);
                            map.insert("name".into(), opt_str_json(f.name));
                            map.insert("arrow".into(), f.arrow.into());
                            map.insert("params".into(), params);
                            map.insert("body".into(), body);
                        }
                        NodeKind::ClassDeclaration(idx) => {
                            let c = self.classes[idx as usize];
                            let methods = values.pop().unwrap();
                            map.insert("type".into(), "ClassDeclaration".into());
                            map.insert("loc".into(), loc);
                            map.insert("name".into(), self.str(c.name).into());
                            map.insert("superClass".into(), opt_str_json(c.super_class));
                            map.insert("methods".into(), methods);
                        }
                        NodeKind::Switch { .. } => {
                            let cases = values.pop().unwrap();
                            let discriminant = values.pop().unwrap();
                            map.insert("type".into(), "Switch".into());
                            map.insert("loc".into(), loc);
                            map.insert("discriminant".into(), discriminant);
                            map.insert("cases".into(), cases);
                        }
                        NodeKind::SwitchCase { .. } => {
                            let body = values.pop().unwrap();
                            let test = values.pop().unwrap();
                            map.insert("type".into(), "SwitchCase".into());
                            map.insert("loc".into(), loc);
                            map.insert("test".into(), test);
                            map.insert("body".into(), body);
                        }
                        NodeKind::Try(idx) => {
                            let t = self.tries[idx as usize];
                            let finalizer = values.pop().unwrap();
                            let handler = values.pop().unwrap();
                            let block = values.pop().unwrap();
                            map.insert("type".into(), "Try".into());
                            map.insert("loc".into(), loc);
                            map.insert("block".into(), block);
                            map.insert("param".into(), opt_str_json(t.param));
                            map.insert("handler".into(), handler);
                            map.insert("finalizer".into(), finalizer);
                        }
                    }
                    values.push(Json::Object(map));
                }
            }
        }
        values.pop().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::{AstNode, NodeKind};
    use crate::{Value, parse_expression, parse_program};

    #[test]
    fn ast_node_is_compact() {
        assert!(std::mem::size_of::<NodeKind>() <= 24);
        assert!(std::mem::size_of::<AstNode>() <= 40);
    }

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

    #[test]
    fn scratch_spill_does_not_corrupt_ast_lists() {
        // Массив из 33 вызовов в первом операторе программы (base == 0, перелив inline[32] -> spill).
        let calls = (0..33).map(|_| "inc()").collect::<Vec<_>>().join(", ");
        let src_arr = format!("let a = [{calls}]; return a.length;");
        let script_arr = parse_program(&src_arr).unwrap();
        assert_eq!(script_arr.to_ast()["body"].as_array().unwrap().len(), 2);
        let count = std::cell::Cell::new(0usize);
        let mut ctx = script_arr.create_context();
        ctx.register_function("inc", |_| {
            let next = count.get() + 1;
            count.set(next);
            Ok(Value::Number(next as f64))
        })
        .unwrap();
        assert_eq!(ctx.exec().unwrap(), Value::Number(33.0));
        assert_eq!(count.get(), 33);

        // Объект из 33 свойств в первом операторе программы.
        let props = (0..33)
            .map(|i| format!("k{i}: {i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let src_obj = format!("return {{{props}}};");
        let script_obj = parse_program(&src_obj).unwrap();
        assert_eq!(script_obj.to_ast()["body"].as_array().unwrap().len(), 1);
        let obj = script_obj.create_context().exec().unwrap();
        match obj {
            Value::Object(map) => {
                assert_eq!(map.len(), 33);
                assert_eq!(map.get("k32"), Some(&Value::Number(32.0)));
            }
            other => panic!("expected Object, got {other:?}"),
        }

        // Функция с 33 параметрами и вызовом из 33 аргументов в первом операторе программы.
        let params = (0..33)
            .map(|i| format!("p{i}"))
            .collect::<Vec<_>>()
            .join(", ");
        let args = (1..=33)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let src_fn = format!("function f({params}) {{ return p0 + p32; }} return f({args});");
        let script_fn = parse_program(&src_fn).unwrap();
        assert_eq!(script_fn.to_ast()["body"].as_array().unwrap().len(), 2);
        assert_eq!(
            script_fn.create_context().exec().unwrap(),
            Value::Number(34.0)
        );

        // Вложенный список >= 33 элементов после непустого префикса + спекулятивный откат arrow-параметров.
        let inner = (1..=33)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let src_nested = format!("let x = [0, [{inner}], 34]; return x[0] + x[1][32] + x[2];");
        let script_nested = parse_program(&src_nested).unwrap();
        assert_eq!(script_nested.to_ast()["body"].as_array().unwrap().len(), 2);
        assert_eq!(
            script_nested.create_context().exec().unwrap(),
            Value::Number(67.0)
        );

        // Спекулятивный откат arrow-параметров (33 элемента в скобках без `=>`) в массиве с ключом.
        let seq = (0..33)
            .map(|i| format!("(a{i} = 1)"))
            .collect::<Vec<_>>()
            .join(" + ");
        let src_rollback = format!("let r = ['k' => (1 + 2), 's' => ({seq})]; return r['k'];");
        let script_rollback = parse_program(&src_rollback).unwrap();
        assert_eq!(
            script_rollback.create_context().exec().unwrap(),
            Value::Number(3.0)
        );
    }
}
