use crate::constants::error_code;
use crate::lexer::{ScanToken, TokKind};
use crate::syntax::{
    AssignOp, BinOp, ClassData, FnData, FnKind, ForData, ForOfData, ListSpan, LogicalOp, NodeId,
    NodeKind, NumLit, OptNodeId, Root, Span, StrRef, SyntaxTree, TryData, UnaryOp, UpdateOp,
    VarKind,
};
use crate::{MslangError, Result};

/// Internal parse result: 8 bytes in a register instead of a 112-byte `MslangError` on the stack.
/// On `Err(())`, `Parser::err` holds the error created via the `#[cold]` helper.
type PResult<T> = std::result::Result<T, ()>;

#[inline]
fn is_reserved_upper(name: &str) -> bool {
    let len = name.len();
    if !(2..=10).contains(&len) {
        return false;
    }
    let mut buf = [0u8; 10];
    for (dst, &src) in buf.iter_mut().zip(name.as_bytes()) {
        *dst = src.to_ascii_lowercase();
    }
    let Ok(lower) = std::str::from_utf8(&buf[..len]) else {
        return false;
    };
    matches!(
        lower,
        "break"
            | "clone"
            | "die"
            | "empty"
            | "function"
            | "or"
            | "switch"
            | "abstract"
            | "const"
            | "do"
            | "finally"
            | "print"
            | "throw"
            | "var"
            | "let"
            | "continue"
            | "echo"
            | "goto"
            | "instanceof"
            | "private"
            | "for"
            | "return"
            | "if"
            | "while"
            | "catch"
            | "else"
            | "exit"
            | "protected"
            | "try"
            | "xor"
            | "as"
            | "elseif"
            | "foreach"
            | "new"
            | "public"
            | "static"
            | "unset"
            | "delete"
    )
}

#[inline]
fn var_kind_of(tok: TokKind) -> Option<VarKind> {
    match tok {
        TokKind::Let => Some(VarKind::Let),
        TokKind::Var => Some(VarKind::Var),
        TokKind::Const => Some(VarKind::Const),
        _ => None,
    }
}

/// Inline stack scratch buffer for building child `NodeId` lists without heap allocations
/// for common small lists (<= 32 items), spilling to a `Vec` only when needed.
struct Scratch {
    inline: [NodeId; 32],
    len: usize,
    spill: Vec<NodeId>,
}

impl Scratch {
    #[inline]
    fn new() -> Self {
        Self {
            inline: [NodeId(0); 32],
            len: 0,
            spill: Vec::new(),
        }
    }

    #[inline]
    fn len(&self) -> usize {
        if self.spill.is_empty() {
            self.len
        } else {
            self.spill.len()
        }
    }

    #[inline]
    fn push(&mut self, id: NodeId) {
        if self.spill.is_empty() {
            if self.len < self.inline.len() {
                self.inline[self.len] = id;
                self.len += 1;
                return;
            }
            self.spill.reserve(64);
            self.spill.extend_from_slice(&self.inline);
            self.len = 0;
        }
        self.spill.push(id);
    }

    #[inline]
    fn slice_from(&self, base: usize) -> &[NodeId] {
        debug_assert!(self.spill.is_empty() || self.len == 0);
        if self.spill.is_empty() {
            &self.inline[base..self.len]
        } else {
            &self.spill[base..]
        }
    }

    #[inline]
    fn truncate(&mut self, base: usize) {
        debug_assert!(self.spill.is_empty() || self.len == 0);
        if self.spill.is_empty() {
            self.len = base;
        } else {
            self.spill.truncate(base);
        }
    }

    fn clear(&mut self) {
        self.len = 0;
        self.spill.clear();
    }
}

pub(crate) struct Parser<'a> {
    source: &'a str,
    tokens: &'a [ScanToken],
    nums: &'a [NumLit],
    i: usize,
    array_key: bool,
    depth: usize,
    stack: crate::StackBudget,
    tree: SyntaxTree,
    initial_extra_len: usize,
    scratch: Scratch,
    err: Option<MslangError>,
}

impl<'a> Parser<'a> {
    pub fn new(
        source: &'a str,
        tokens: &'a [ScanToken],
        nums: &'a [NumLit],
        extra: String,
    ) -> Self {
        let initial_extra_len = extra.len();
        let node_cap = (tokens.len() * 3 / 4).max(16);
        let list_cap = (tokens.len() / 5).max(8);
        Self {
            source,
            tokens,
            nums,
            i: 0,
            array_key: false,
            depth: 0,
            stack: crate::StackBudget::new(),
            tree: SyntaxTree::with_capacity(extra, node_cap, list_cap),
            initial_extra_len,
            scratch: Scratch::new(),
            err: None,
        }
    }

    pub fn reset(&mut self) {
        self.i = 0;
        self.array_key = false;
        self.depth = 0;
        self.tree.clear_keeping_extra(self.initial_extra_len);
        self.scratch.clear();
        self.err = None;
    }

    pub fn into_tree(mut self, root: Root) -> SyntaxTree {
        self.tree.source = self.source.to_owned();
        self.tree.root = root;
        self.tree
    }

    #[cold]
    #[inline(never)]
    fn fail(&mut self, msg: &str) -> PResult<()> {
        self.err = Some(MslangError::at(
            error_code::ParseError,
            msg,
            &self.tokens[self.i].loc,
        ));
        Err(())
    }

    #[cold]
    #[inline(never)]
    fn fail_at(&mut self, msg: &str, loc: &Span) -> PResult<()> {
        self.err = Some(MslangError::at(error_code::ParseError, msg, loc));
        Err(())
    }

    #[cold]
    #[inline(never)]
    fn fail_expected(&mut self, label: &str) -> PResult<()> {
        let got = self.peek_display().to_owned();
        let msg = format!("Expected {label}, got {got}");
        self.fail(&msg)
    }

    fn take_err(&mut self) -> MslangError {
        self.err
            .take()
            .unwrap_or_else(|| MslangError::new(error_code::ParseError, "Parse error"))
    }

    #[inline]
    fn str(&self, r: StrRef) -> &str {
        r.resolve(self.source, &self.tree.extra)
    }

    #[inline]
    fn token(&self) -> ScanToken {
        self.tokens[self.i]
    }

    #[inline]
    fn prev(&self) -> ScanToken {
        self.tokens[self.i.saturating_sub(1)]
    }

    #[inline]
    fn peek(&self) -> TokKind {
        self.tokens[self.i].kind
    }

    fn peek_display(&self) -> &str {
        let t = self.tokens[self.i];
        match t.kind {
            TokKind::End => "<eof>",
            TokKind::Number | TokKind::String => "<literal>",
            _ => self.str(t.text),
        }
    }

    #[inline]
    fn next(&mut self) -> PResult<ScanToken> {
        let t = self.tokens[self.i];
        if t.kind == TokKind::End {
            self.fail("unexpected end of file")?;
            unreachable!();
        }
        self.i += 1;
        Ok(t)
    }

    #[inline]
    fn take(&mut self, kind: TokKind) -> bool {
        if self.tokens[self.i].kind == kind {
            self.i += 1;
            true
        } else {
            false
        }
    }

    #[inline]
    fn expect(&mut self, kind: TokKind, label: &str) -> PResult<()> {
        if self.tokens[self.i].kind == kind {
            self.i += 1;
            Ok(())
        } else {
            self.fail_expected(label)
        }
    }

    #[inline]
    fn name_token(&mut self) -> PResult<ScanToken> {
        let t = self.tokens[self.i];
        if !t.kind.is_name() {
            self.fail("Expected identifier")?;
            unreachable!();
        }
        self.i += 1;
        Ok(t)
    }

    #[inline]
    fn name(&mut self) -> PResult<StrRef> {
        Ok(self.name_token()?.text)
    }

    #[inline]
    fn is_token_reserved(&self, tok: ScanToken) -> bool {
        match tok.kind {
            TokKind::Ident => false,
            TokKind::IdentUpper => is_reserved_upper(self.str(tok.text)),
            k => k.is_reserved_keyword(),
        }
    }

    #[inline]
    fn finish_list(&mut self, base: usize) -> ListSpan {
        let span = self.tree.push_list(self.scratch.slice_from(base));
        self.scratch.truncate(base);
        span
    }

    pub fn expression(&mut self) -> Result<Root> {
        match self.expression_inner_root() {
            Ok(root) => Ok(root),
            Err(()) => Err(self.take_err()),
        }
    }

    fn expression_inner_root(&mut self) -> PResult<Root> {
        let v = self.expr(0)?;
        if self.peek() != TokKind::End {
            self.fail("Expected end of expression")?;
        }
        Ok(Root::Expression(v))
    }

    pub fn program(&mut self) -> Result<Root> {
        match self.body(TokKind::End) {
            Ok(body) => Ok(Root::Program(body)),
            Err(()) => Err(self.take_err()),
        }
    }

    pub fn fragment(&mut self, ends: &crate::lexer::TokenSet) -> Result<Root> {
        match self.fragment_inner(ends) {
            Ok(root) => Ok(root),
            Err(()) => Err(self.take_err()),
        }
    }

    fn fragment_inner(&mut self, ends: &crate::lexer::TokenSet) -> PResult<Root> {
        use crate::constants::lexer_type::*;
        let base = self.scratch.len();
        loop {
            let id = match self.peek() {
                TokKind::End => ltEof,
                TokKind::RBrace => ltEndCode,
                TokKind::RParen => ltRPar,
                TokKind::RBracket => ltBracketClose,
                TokKind::Semi => ltSemicolon,
                TokKind::Comma => ltComma,
                _ => ltNotSet,
            };
            if id != ltNotSet && ends.contains(id) {
                break;
            }
            if self.peek() == TokKind::End {
                self.fail("Unexpected ltEof")?;
            }
            if !self.take(TokKind::Semi) {
                let stmt = self.statement()?;
                self.scratch.push(stmt);
            }
        }
        Ok(Root::Program(self.finish_list(base)))
    }

    fn body(&mut self, end: TokKind) -> PResult<ListSpan> {
        let base = self.scratch.len();
        while self.peek() != end {
            if let Some(kind) = var_kind_of(self.peek()) {
                self.i += 1;
                loop {
                    let decl = self.declaration_part(kind)?;
                    self.scratch.push(decl);
                    if !self.take(TokKind::Comma) {
                        break;
                    }
                }
                if !self.take(TokKind::Semi)
                    && !matches!(self.peek(), TokKind::RBrace | TokKind::End)
                {
                    self.fail("Parse expression failed: expected ;")?;
                }
            } else if !self.take(TokKind::Semi) {
                let stmt = self.statement()?;
                self.scratch.push(stmt);
            }
        }
        Ok(self.finish_list(base))
    }

    fn block(&mut self, loc: Span) -> PResult<NodeId> {
        let b = if self.take(TokKind::LBrace) {
            let b = self.body(TokKind::RBrace)?;
            self.expect(TokKind::RBrace, "}")?;
            b
        } else {
            let stmt = self.statement()?;
            self.tree.push_list(&[stmt])
        };
        Ok(self.tree.push_node(loc, NodeKind::Block(b)))
    }

    fn params(&mut self) -> PResult<ListSpan> {
        self.expect(TokKind::LParen, "(")?;
        self.params_after_lparen()
    }

    fn params_after_lparen(&mut self) -> PResult<ListSpan> {
        let base = self.scratch.len();
        while !self.take(TokKind::RParen) {
            let rest = self.take(TokKind::DotDotDot);
            let loc = self.token().loc;
            let name = self.name()?;
            let default = if self.take(TokKind::Assign) {
                OptNodeId::some(self.expr(0)?)
            } else {
                OptNodeId::NONE
            };
            let p = self.tree.push_node(
                loc,
                NodeKind::Param {
                    name,
                    rest,
                    default,
                },
            );
            self.scratch.push(p);
            if !self.take(TokKind::Comma) {
                self.expect(TokKind::RParen, ")")?;
                break;
            }
        }
        Ok(self.finish_list(base))
    }

    fn function(
        &mut self,
        kind: FnKind,
        name: StrRef,
        loc: Span,
        params: ListSpan,
        arrow: bool,
    ) -> PResult<NodeId> {
        let body = if self.take(TokKind::LBrace) {
            let v = self.body(TokKind::RBrace)?;
            self.expect(TokKind::RBrace, "}")?;
            v
        } else if arrow {
            let ret_loc = self.token().loc;
            let arg = self.expr(0)?;
            let ret = self
                .tree
                .push_node(ret_loc, NodeKind::Return(OptNodeId::some(arg)));
            self.tree.push_list(&[ret])
        } else {
            self.fail("Expected function body")?;
            unreachable!();
        };
        Ok(self.tree.push_function(
            loc,
            FnData {
                kind,
                arrow,
                name,
                params,
                body,
            },
        ))
    }

    fn declaration(&mut self) -> PResult<NodeId> {
        let t = self.next()?;
        let kind = var_kind_of(t.kind).unwrap();
        self.declaration_part(kind)
    }

    fn declaration_part(&mut self, kind: VarKind) -> PResult<NodeId> {
        let loc = self.token().loc;
        let name_tok = self.name_token()?;
        if self.is_token_reserved(name_tok) {
            let msg = format!(
                "'{}' cannot declare reserved word \"{}\"",
                kind.as_str(),
                self.str(name_tok.text)
            );
            let prev_loc = self.prev().loc;
            self.fail_at(&msg, &prev_loc)?;
        }
        let init = if self.take(TokKind::Assign) {
            OptNodeId::some(self.expr(0)?)
        } else if kind == VarKind::Const && self.peek() != TokKind::Of {
            let msg = format!(
                "'const' declaration of \"{}\" requires an initializer",
                self.str(name_tok.text)
            );
            self.fail(&msg)?;
            unreachable!();
        } else {
            OptNodeId::NONE
        };
        Ok(self.tree.push_node(
            loc,
            NodeKind::VariableDeclaration {
                kind,
                name: name_tok.text,
                init,
            },
        ))
    }

    fn expr_stmt(&mut self) -> PResult<NodeId> {
        let v = self.expr(0)?;
        let span = self.tree.span(v);
        Ok(self.tree.push_node(span, NodeKind::ExpressionStatement(v)))
    }

    fn statement(&mut self) -> PResult<NodeId> {
        if self.depth >= 128 || (((self.depth + 1) & 7) == 0 && self.stack.exhausted()) {
            self.fail("Nesting limit exceeded")?;
        }
        self.depth += 1;
        let result = self.statement_inner();
        self.depth -= 1;
        result
    }

    fn statement_inner(&mut self) -> PResult<NodeId> {
        let loc = self.token().loc;
        let v = match self.peek() {
            TokKind::Let | TokKind::Var | TokKind::Const => self.declaration()?,
            TokKind::Function => {
                self.i += 1;
                let name_tok = self.name_token()?;
                if self.is_token_reserved(name_tok) {
                    let msg = format!(
                        "Function name cannot be a reserved word \"{}\"",
                        self.str(name_tok.text)
                    );
                    let prev_loc = self.prev().loc;
                    self.fail_at(&msg, &prev_loc)?;
                }
                let p = self.params()?;
                return self.function(FnKind::FunctionDeclaration, name_tok.text, loc, p, false);
            }
            TokKind::Class => {
                self.i += 1;
                let name_tok = self.name_token()?;
                if self.is_token_reserved(name_tok) {
                    let msg = format!(
                        "Class name cannot be a reserved word \"{}\"",
                        self.str(name_tok.text)
                    );
                    let prev_loc = self.prev().loc;
                    self.fail_at(&msg, &prev_loc)?;
                }
                let super_class = if self.take(TokKind::Extends) {
                    self.name()?
                } else {
                    StrRef::NONE
                };
                self.expect(TokKind::LBrace, "{")?;
                let base = self.scratch.len();
                while !self.take(TokKind::RBrace) {
                    let l = self.token().loc;
                    let n = self.name()?;
                    let p = self.params()?;
                    let m = self.function(FnKind::Method, n, l, p, false)?;
                    self.scratch.push(m);
                }
                let methods = self.finish_list(base);
                return Ok(self.tree.push_class(
                    loc,
                    ClassData {
                        name: name_tok.text,
                        super_class,
                        methods,
                    },
                ));
            }
            TokKind::Return | TokKind::Throw => {
                let is_return = self.peek() == TokKind::Return;
                self.i += 1;
                let arg = if matches!(self.peek(), TokKind::Semi | TokKind::RBrace | TokKind::End) {
                    OptNodeId::NONE
                } else {
                    OptNodeId::some(self.expr(0)?)
                };
                self.tree.push_node(
                    loc,
                    if is_return {
                        NodeKind::Return(arg)
                    } else {
                        NodeKind::Throw(arg)
                    },
                )
            }
            TokKind::Break => {
                self.i += 1;
                self.tree.push_node(loc, NodeKind::Break)
            }
            TokKind::Continue => {
                self.i += 1;
                self.tree.push_node(loc, NodeKind::Continue)
            }
            TokKind::If | TokKind::While => {
                let is_while = self.peek() == TokKind::While;
                self.i += 1;
                self.expect(TokKind::LParen, "(")?;
                let test = self.expr(0)?;
                self.expect(TokKind::RParen, ")")?;
                let b = self.block(self.prev().loc)?;
                if is_while {
                    return Ok(self.tree.push_node(loc, NodeKind::While { test, body: b }));
                }
                let alternate = if self.take(TokKind::Else) {
                    OptNodeId::some(self.block(self.prev().loc)?)
                } else {
                    OptNodeId::NONE
                };
                return Ok(self.tree.push_node(
                    loc,
                    NodeKind::If {
                        test,
                        consequent: b,
                        alternate,
                    },
                ));
            }
            TokKind::For => {
                self.i += 1;
                self.expect(TokKind::LParen, "(")?;
                let init_base = self.scratch.len();
                if self.peek() != TokKind::Semi {
                    let first = if var_kind_of(self.peek()).is_some() {
                        self.declaration()?
                    } else {
                        self.expr_stmt()?
                    };
                    if self.take(TokKind::Of) {
                        let iterable = self.expr(0)?;
                        self.expect(TokKind::RParen, ")")?;
                        let b = self.block(self.token().loc)?;
                        let (kind, name) = match *self.tree.kind(first) {
                            NodeKind::VariableDeclaration { kind, name, .. } => (Some(kind), name),
                            NodeKind::ExpressionStatement(expr) => match *self.tree.kind(expr) {
                                NodeKind::Identifier(name) => (None, name),
                                _ => (None, StrRef::NONE),
                            },
                            _ => (None, StrRef::NONE),
                        };
                        return Ok(self.tree.push_for_of(
                            loc,
                            ForOfData {
                                kind,
                                name,
                                iterable,
                                body: b,
                            },
                        ));
                    }
                    self.scratch.push(first);
                    while self.take(TokKind::Comma) {
                        let item = self.expr_stmt()?;
                        self.scratch.push(item);
                    }
                }
                let init = self.finish_list(init_base);
                self.expect(TokKind::Semi, ";")?;
                let test = if self.peek() == TokKind::Semi {
                    OptNodeId::NONE
                } else {
                    OptNodeId::some(self.expr(0)?)
                };
                self.expect(TokKind::Semi, ";")?;
                let update_base = self.scratch.len();
                self.take(TokKind::Semi);
                while self.peek() != TokKind::RParen {
                    let item = self.expr_stmt()?;
                    self.scratch.push(item);
                    self.take(TokKind::Semi);
                    if !self.take(TokKind::Comma) {
                        break;
                    }
                }
                let update = self.finish_list(update_base);
                self.expect(TokKind::RParen, ")")?;
                let body = self.block(self.token().loc)?;
                return Ok(self.tree.push_for(
                    loc,
                    ForData {
                        init,
                        test,
                        update,
                        body,
                    },
                ));
            }
            TokKind::Switch => {
                self.i += 1;
                self.expect(TokKind::LParen, "(")?;
                let discriminant = self.expr(0)?;
                self.expect(TokKind::RParen, ")")?;
                self.expect(TokKind::LBrace, "{")?;
                let cases_base = self.scratch.len();
                while !self.take(TokKind::RBrace) {
                    let mut l = self.token().loc;
                    let test = if self.take(TokKind::Case) {
                        OptNodeId::some(self.expr(0)?)
                    } else {
                        self.expect(TokKind::Default, "default")?;
                        l = self.token().loc;
                        OptNodeId::NONE
                    };
                    self.expect(TokKind::Colon, ":")?;
                    let body_base = self.scratch.len();
                    while !matches!(
                        self.peek(),
                        TokKind::Case | TokKind::Default | TokKind::RBrace
                    ) {
                        let stmt = self.statement()?;
                        self.scratch.push(stmt);
                    }
                    let body = self.finish_list(body_base);
                    let case_node = self.tree.push_node(l, NodeKind::SwitchCase { test, body });
                    self.scratch.push(case_node);
                }
                let cases = self.finish_list(cases_base);
                return Ok(self.tree.push_node(
                    loc,
                    NodeKind::Switch {
                        discriminant,
                        cases,
                    },
                ));
            }
            TokKind::Try => {
                self.i += 1;
                let block = self.block(self.token().loc)?;
                let (mut param, mut handler, mut finalizer) =
                    (StrRef::NONE, OptNodeId::NONE, OptNodeId::NONE);
                if self.take(TokKind::Catch) {
                    let l = self.prev().loc;
                    if self.take(TokKind::LParen) {
                        param = self.name()?;
                        self.expect(TokKind::RParen, ")")?;
                    }
                    handler = OptNodeId::some(self.block(l)?);
                }
                if self.take(TokKind::Finally) {
                    finalizer = OptNodeId::some(self.block(self.prev().loc)?);
                }
                if finalizer.is_none() && handler.is_none() {
                    self.fail("Expected catch or finally")?;
                }
                return Ok(self.tree.push_try(
                    loc,
                    TryData {
                        block,
                        param,
                        handler,
                        finalizer,
                    },
                ));
            }
            TokKind::LBrace => return self.block(loc),
            _ => self.expr_stmt()?,
        };
        if !self.take(TokKind::Semi)
            && !matches!(self.peek(), TokKind::RBrace | TokKind::End | TokKind::Else)
        {
            self.fail("Parse expression failed: expected ;")?;
        }
        Ok(v)
    }

    fn args(&mut self) -> PResult<ListSpan> {
        let key = self.array_key;
        self.array_key = false;
        let r = self.args_inner();
        self.array_key = key;
        r
    }

    fn args_inner(&mut self) -> PResult<ListSpan> {
        self.expect(TokKind::LParen, "(")?;
        let base = self.scratch.len();
        while !self.take(TokKind::RParen) {
            let arg = self.expr(0)?;
            self.scratch.push(arg);
            if !self.take(TokKind::Comma) {
                self.expect(TokKind::RParen, ")")?;
                break;
            }
        }
        Ok(self.finish_list(base))
    }

    /// Zero-allocation lookahead after `(` to detect `(...) =>` before invoking `params`.
    #[inline]
    fn is_arrow_params(&self) -> bool {
        let tokens = self.tokens;
        let mut j = self.i;
        let first = tokens[j].kind;
        if first == TokKind::RParen {
            return tokens.get(j + 1).is_some_and(|t| t.kind == TokKind::Arrow);
        }
        if first != TokKind::DotDotDot && !first.is_name() {
            return false;
        }
        loop {
            if tokens[j].kind == TokKind::DotDotDot {
                j += 1;
            }
            if !tokens[j].kind.is_name() {
                return false;
            }
            j += 1;
            if tokens[j].kind == TokKind::Assign {
                j += 1;
                let mut depth = 0u32;
                loop {
                    match tokens[j].kind {
                        TokKind::End => return false,
                        TokKind::LParen | TokKind::LBracket | TokKind::LBrace => depth += 1,
                        TokKind::RParen => {
                            if depth == 0 {
                                break;
                            }
                            depth -= 1;
                        }
                        TokKind::RBracket | TokKind::RBrace => {
                            if depth == 0 {
                                return false;
                            }
                            depth -= 1;
                        }
                        TokKind::Comma if depth == 0 => break,
                        _ => {}
                    }
                    j += 1;
                }
            }
            match tokens[j].kind {
                TokKind::Comma => {
                    j += 1;
                    if tokens[j].kind == TokKind::RParen {
                        return tokens.get(j + 1).is_some_and(|t| t.kind == TokKind::Arrow);
                    }
                }
                TokKind::RParen => {
                    return tokens.get(j + 1).is_some_and(|t| t.kind == TokKind::Arrow);
                }
                _ => return false,
            }
        }
    }

    fn primary(&mut self) -> PResult<NodeId> {
        if self.peek() == TokKind::End {
            let prev_loc = self.prev().loc;
            self.fail_at("Parse expression failed", &prev_loc)?;
            unreachable!();
        }
        let t = self.next()?;
        let loc = t.loc;
        let v = match t.kind {
            TokKind::Ident => {
                if !self.array_key && self.take(TokKind::Arrow) {
                    let p = self.tree.push_node(
                        loc,
                        NodeKind::Param {
                            name: t.text,
                            rest: false,
                            default: OptNodeId::NONE,
                        },
                    );
                    let params = self.tree.push_list(&[p]);
                    self.function(FnKind::Function, StrRef::NONE, loc, params, true)?
                } else {
                    self.tree.push_node(loc, NodeKind::Identifier(t.text))
                }
            }
            TokKind::Number => match self.nums[t.text.raw_start()] {
                NumLit::Int(n) => self.tree.push_node(loc, NodeKind::LitInt(n)),
                NumLit::Float(f) => self.tree.push_node(loc, NodeKind::LitFloat(f)),
            },
            TokKind::String => self.tree.push_node(loc, NodeKind::LitStr(t.text)),
            TokKind::True => self.tree.push_node(loc, NodeKind::LitBool(true)),
            TokKind::False => self.tree.push_node(loc, NodeKind::LitBool(false)),
            TokKind::Null => self.tree.push_node(loc, NodeKind::LitNull),
            TokKind::This => self.tree.push_node(loc, NodeKind::This),
            TokKind::New => {
                let l = self.token().loc;
                let callee = self.name()?;
                let arguments = self.args()?;
                self.tree.push_node(l, NodeKind::New { callee, arguments })
            }
            TokKind::Super => {
                let method = if self.take(TokKind::Dot) {
                    self.name()?
                } else {
                    StrRef::NONE
                };
                let mut l = if method.is_none() {
                    self.token().loc
                } else {
                    self.prev().loc
                };
                if !method.is_none() {
                    l.column -= 1;
                }
                let arguments = self.args()?;
                self.tree
                    .push_node(l, NodeKind::SuperCall { method, arguments })
            }
            TokKind::Exists => {
                self.expect(TokKind::LParen, "(")?;
                let a = self.expr(0)?;
                self.expect(TokKind::RParen, ")")?;
                self.tree.push_node(loc, NodeKind::Exists(a))
            }
            TokKind::Function => {
                let name = if self.peek() == TokKind::LParen {
                    StrRef::NONE
                } else {
                    self.name()?
                };
                let p = self.params()?;
                self.function(FnKind::Function, name, loc, p, false)?
            }
            TokKind::LParen => {
                if self.is_arrow_params() {
                    let save_i = self.i;
                    let save_depth = self.depth;
                    let save_array_key = self.array_key;
                    let save_nodes = self.tree.nodes.len();
                    let save_lists = self.tree.lists.len();
                    let save_extra = self.tree.extra.len();
                    let save_fns = self.tree.functions.len();
                    let save_classes = self.tree.classes.len();
                    let save_fors = self.tree.fors.len();
                    let save_for_ofs = self.tree.for_ofs.len();
                    let save_tries = self.tree.tries.len();
                    let save_scratch = self.scratch.len();
                    if let Ok(params) = self.params_after_lparen()
                        && self.take(TokKind::Arrow)
                    {
                        return self.function(FnKind::Function, StrRef::NONE, loc, params, true);
                    }
                    self.err = None;
                    self.i = save_i;
                    self.depth = save_depth;
                    self.array_key = save_array_key;
                    self.tree.nodes.truncate(save_nodes);
                    self.tree.lists.truncate(save_lists);
                    self.tree.extra.truncate(save_extra);
                    self.tree.functions.truncate(save_fns);
                    self.tree.classes.truncate(save_classes);
                    self.tree.fors.truncate(save_fors);
                    self.tree.for_ofs.truncate(save_for_ofs);
                    self.tree.tries.truncate(save_tries);
                    self.scratch.truncate(save_scratch);
                }
                let key = self.array_key;
                self.array_key = false;
                if self.peek() == TokKind::RParen {
                    self.array_key = key;
                    self.fail_at("Parse expression failed", &loc)?;
                }
                let v = self.expr(0);
                self.array_key = key;
                let v = v?;
                if self.peek() == TokKind::Semi {
                    self.fail_at(
                        "Parse lexer expression failed, found token ltSemicolon expected ltRPar",
                        &loc,
                    )?;
                }
                self.expect(TokKind::RParen, ")")?;
                v
            }
            TokKind::LBracket => {
                let base = self.scratch.len();
                while !self.take(TokKind::RBracket) {
                    let old = self.array_key;
                    self.array_key = true;
                    let k = self.expr(0);
                    self.array_key = old;
                    let k = k?;
                    let elem = if self.take(TokKind::Arrow) {
                        let span = self.tree.span(k);
                        let val = self.expr(0)?;
                        self.tree
                            .push_node(span, NodeKind::KeyedElement { key: k, value: val })
                    } else {
                        k
                    };
                    self.scratch.push(elem);
                    if !self.take(TokKind::Comma) {
                        self.expect(TokKind::RBracket, "]")?;
                        break;
                    }
                }
                let elems = self.finish_list(base);
                self.tree.push_node(loc, NodeKind::Array(elems))
            }
            TokKind::LBrace => {
                let base = self.scratch.len();
                while !self.take(TokKind::RBrace) {
                    let key_tok = self.next()?;
                    let key_ref = if key_tok.kind == TokKind::Number {
                        let s = match self.nums[key_tok.text.raw_start()] {
                            NumLit::Int(n) => n.to_string(),
                            NumLit::Float(f) => f.to_string(),
                        };
                        self.tree.push_extra_str(&s)
                    } else {
                        key_tok.text
                    };
                    self.expect(TokKind::Colon, ":")?;
                    let l = self.prev().loc;
                    let value = self.expr(0)?;
                    let prop = self.tree.push_node(
                        l,
                        NodeKind::Property {
                            key: key_ref,
                            value,
                        },
                    );
                    self.scratch.push(prop);
                    if !self.take(TokKind::Comma) {
                        self.expect(TokKind::RBrace, "}")?;
                        break;
                    }
                }
                let props = self.finish_list(base);
                self.tree.push_node(loc, NodeKind::Object(props))
            }
            TokKind::Minus
            | TokKind::Plus
            | TokKind::Bang
            | TokKind::Typeof
            | TokKind::PlusPlus
            | TokKind::MinusMinus
            | TokKind::DotDotDot => {
                let a = self.expr(15)?;
                if matches!(t.kind, TokKind::PlusPlus | TokKind::MinusMinus)
                    && optional_target(&self.tree, a)
                {
                    self.fail("Optional chain is read only")?;
                }
                let l = loc.through(self.tree.span(a));
                match t.kind {
                    TokKind::DotDotDot => self.tree.push_node(loc, NodeKind::Spread(a)),
                    TokKind::PlusPlus => self.tree.push_node(
                        l,
                        NodeKind::Update {
                            op: UpdateOp::Inc,
                            prefix: true,
                            arg: a,
                        },
                    ),
                    TokKind::MinusMinus => self.tree.push_node(
                        l,
                        NodeKind::Update {
                            op: UpdateOp::Dec,
                            prefix: true,
                            arg: a,
                        },
                    ),
                    TokKind::Minus => self.tree.push_node(
                        l,
                        NodeKind::Unary {
                            op: UnaryOp::Neg,
                            arg: a,
                        },
                    ),
                    TokKind::Plus => self.tree.push_node(
                        l,
                        NodeKind::Unary {
                            op: UnaryOp::Pos,
                            arg: a,
                        },
                    ),
                    TokKind::Bang => self.tree.push_node(
                        l,
                        NodeKind::Unary {
                            op: UnaryOp::Not,
                            arg: a,
                        },
                    ),
                    TokKind::Typeof => self.tree.push_node(
                        l,
                        NodeKind::Unary {
                            op: UnaryOp::Typeof,
                            arg: a,
                        },
                    ),
                    _ => unreachable!(),
                }
            }
            TokKind::Class => {
                self.fail_at("Parse expression failed", &loc)?;
                unreachable!();
            }
            k if k.is_name() => {
                if self.is_token_reserved(t) {
                    let msg = format!("Using reserved word \"{}\"", self.str(t.text));
                    self.fail_at(&msg, &loc)?;
                }
                if !self.array_key && self.take(TokKind::Arrow) {
                    let p = self.tree.push_node(
                        loc,
                        NodeKind::Param {
                            name: t.text,
                            rest: false,
                            default: OptNodeId::NONE,
                        },
                    );
                    let params = self.tree.push_list(&[p]);
                    self.function(FnKind::Function, StrRef::NONE, loc, params, true)?
                } else {
                    self.tree.push_node(loc, NodeKind::Identifier(t.text))
                }
            }
            _ => {
                self.fail_at("Parse expression failed", &loc)?;
                unreachable!();
            }
        };
        Ok(v)
    }

    fn expr(&mut self, min: u8) -> PResult<NodeId> {
        if self.depth >= 128 || (((self.depth + 1) & 7) == 0 && self.stack.exhausted()) {
            self.fail("Nesting limit exceeded")?;
        }
        self.depth += 1;
        let v = self.expression_inner(min);
        self.depth -= 1;
        v
    }

    fn expression_inner(&mut self, min: u8) -> PResult<NodeId> {
        let grouped = self.peek() == TokKind::LParen;
        let mut v = self.primary()?;
        if !grouped
            && min > 1
            && let NodeKind::Function(idx) = *self.tree.kind(v)
            && self.tree.fn_data(idx).arrow
        {
            self.fail("Unexpected ltArraySeparator")?;
        }
        loop {
            let start = self.tree.span(v);
            match self.peek() {
                TokKind::Dot | TokKind::QuestionDot | TokKind::ColonColon | TokKind::LBracket => {
                    let opt = self.take(TokKind::QuestionDot);
                    let ns = self.take(TokKind::ColonColon);
                    if self.take(TokKind::LBracket) {
                        let l_bracket = self.prev().loc;
                        let k = self.expr(0)?;
                        self.expect(TokKind::RBracket, "]")?;
                        let l = if ns { start } else { start.through(l_bracket) };
                        v = self.tree.push_node(
                            l,
                            NodeKind::MemberComputed {
                                object: v,
                                property: k,
                                optional: opt,
                            },
                        );
                    } else {
                        if !opt && !ns {
                            self.expect(TokKind::Dot, ".")?;
                        }
                        let name = self.name()?;
                        let end = self.prev().loc;
                        let call = self.peek() == TokKind::LParen;
                        let l = if ns {
                            start
                        } else if call || self.peek() == TokKind::Assign {
                            start.through(self.token().loc)
                        } else {
                            start.through(end)
                        };
                        v = self.tree.push_node(
                            l,
                            NodeKind::MemberIdent {
                                object: v,
                                property: name,
                                optional: opt && !call,
                            },
                        );
                        if call {
                            let arguments = self.args()?;
                            v = self.tree.push_node(
                                l,
                                NodeKind::Call {
                                    callee: v,
                                    optional: opt,
                                    arguments,
                                },
                            );
                        }
                    }
                    continue;
                }
                TokKind::LParen => {
                    let opening = self.token().loc;
                    let l = if matches!(self.tree.kind(v), NodeKind::Identifier(_)) {
                        self.tree.relocate(v, opening);
                        opening
                    } else {
                        start.through(opening)
                    };
                    let arguments = self.args()?;
                    v = self.tree.push_node(
                        l,
                        NodeKind::Call {
                            callee: v,
                            arguments,
                            optional: false,
                        },
                    );
                    continue;
                }
                TokKind::PlusPlus | TokKind::MinusMinus => {
                    if optional_target(&self.tree, v) {
                        self.fail("Optional chain is read only")?;
                    }
                    let t = self.next()?;
                    let l = start.through(t.loc);
                    let op = if t.kind == TokKind::PlusPlus {
                        UpdateOp::Inc
                    } else {
                        UpdateOp::Dec
                    };
                    v = self.tree.push_node(
                        l,
                        NodeKind::Update {
                            op,
                            prefix: false,
                            arg: v,
                        },
                    );
                    continue;
                }
                _ => {}
            }

            let op_tok = self.peek();
            let prec: u8 = match op_tok {
                TokKind::Assign
                | TokKind::PlusAssign
                | TokKind::MinusAssign
                | TokKind::StarAssign
                | TokKind::SlashAssign
                | TokKind::PercentAssign => 1,
                TokKind::Question => 2,
                TokKind::QuestionQuestion => 3,
                TokKind::OrOr => 4,
                TokKind::AndAnd => 5,
                TokKind::BitOr => 6,
                TokKind::BitXor => 7,
                TokKind::BitAnd => 8,
                TokKind::Eq | TokKind::Neq => 9,
                TokKind::Lt | TokKind::Gt | TokKind::Le | TokKind::Ge | TokKind::Instanceof => 10,
                TokKind::Shl | TokKind::Shr | TokKind::Ushr => 11,
                TokKind::Plus | TokKind::Minus => 12,
                TokKind::Star | TokKind::Slash | TokKind::Percent => 13,
                _ => break,
            };
            if prec < min {
                break;
            }
            let operator_token = self.next()?;
            if matches!(
                self.peek(),
                TokKind::End
                    | TokKind::Semi
                    | TokKind::RBrace
                    | TokKind::RParen
                    | TokKind::RBracket
            ) {
                self.fail_at("Parse expression failed", &operator_token.loc)?;
            }
            if op_tok == TokKind::Question {
                let yes = self.expr(0)?;
                self.expect(TokKind::Colon, ":")?;
                let no = self.expr(2)?;
                let l = self.token().loc;
                v = self.tree.push_node(
                    l,
                    NodeKind::Conditional {
                        test: v,
                        consequent: yes,
                        alternate: no,
                    },
                );
                continue;
            }
            let rhs = self.expr(if prec == 1 { prec } else { prec + 1 })?;
            if prec == 1 {
                let lit_name = match *self.tree.kind(v) {
                    NodeKind::LitNull => Some("null"),
                    NodeKind::LitBool(true) => Some("true"),
                    NodeKind::LitBool(false) => Some("false"),
                    _ => None,
                };
                if let Some(name) = lit_name {
                    let r = self.tree.push_extra_str(name);
                    v = self.tree.push_node(start, NodeKind::Identifier(r));
                }
                if optional_target(&self.tree, v)
                    || !matches!(
                        self.tree.kind(v),
                        NodeKind::Identifier(_)
                            | NodeKind::MemberIdent { .. }
                            | NodeKind::MemberComputed { .. }
                    )
                {
                    self.fail("Invalid assignment target")?;
                }
                let op = match op_tok {
                    TokKind::Assign => AssignOp::Assign,
                    TokKind::PlusAssign => AssignOp::AddAssign,
                    TokKind::MinusAssign => AssignOp::SubAssign,
                    TokKind::StarAssign => AssignOp::MulAssign,
                    TokKind::SlashAssign => AssignOp::DivAssign,
                    TokKind::PercentAssign => AssignOp::ModAssign,
                    _ => unreachable!(),
                };
                v = self.tree.push_node(
                    start,
                    NodeKind::Assignment {
                        op,
                        target: v,
                        value: rhs,
                    },
                );
            } else {
                let l = start.through(self.tree.span(rhs));
                let kind = match op_tok {
                    TokKind::AndAnd => NodeKind::Logical {
                        op: LogicalOp::And,
                        left: v,
                        right: rhs,
                    },
                    TokKind::OrOr => NodeKind::Logical {
                        op: LogicalOp::Or,
                        left: v,
                        right: rhs,
                    },
                    TokKind::QuestionQuestion => NodeKind::Logical {
                        op: LogicalOp::Nullish,
                        left: v,
                        right: rhs,
                    },
                    _ => {
                        let op = match op_tok {
                            TokKind::Plus => BinOp::Add,
                            TokKind::Minus => BinOp::Sub,
                            TokKind::Star => BinOp::Mul,
                            TokKind::Slash => BinOp::Div,
                            TokKind::Percent => BinOp::Mod,
                            TokKind::BitAnd => BinOp::BitAnd,
                            TokKind::BitOr => BinOp::BitOr,
                            TokKind::BitXor => BinOp::BitXor,
                            TokKind::Shl => BinOp::Shl,
                            TokKind::Shr => BinOp::Shr,
                            TokKind::Ushr => BinOp::Ushr,
                            TokKind::Eq => BinOp::Eq,
                            TokKind::Neq => BinOp::Neq,
                            TokKind::Lt => BinOp::Lt,
                            TokKind::Gt => BinOp::Gt,
                            TokKind::Le => BinOp::Le,
                            TokKind::Ge => BinOp::Ge,
                            TokKind::Instanceof => BinOp::Instanceof,
                            _ => unreachable!(),
                        };
                        NodeKind::Binary {
                            op,
                            left: v,
                            right: rhs,
                        }
                    }
                };
                v = self.tree.push_node(l, kind);
            }
        }
        Ok(v)
    }
}

fn optional_target(tree: &SyntaxTree, mut id: NodeId) -> bool {
    loop {
        match *tree.kind(id) {
            NodeKind::MemberIdent {
                object, optional, ..
            }
            | NodeKind::MemberComputed {
                object, optional, ..
            } => {
                if optional {
                    return true;
                }
                id = object;
            }
            _ => return false,
        }
    }
}
