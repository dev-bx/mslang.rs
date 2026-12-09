use crate::constants::error_code;
use crate::{
    MslangError, Result,
    lexer::{Kind, SyntaxToken},
    syntax::{Ast, Span},
};
use serde_json::Value as Json;

macro_rules! node {
    ($kind:expr, $loc:expr $(, $key:literal, $value:expr)* $(,)?) => {
        Ast::node($kind, $loc, &[$($key),*], [$($value.into()),*])
    };
}

fn reserved_word(name: &str) -> bool {
    let lower;
    let name = if name.bytes().any(|b| b.is_ascii_uppercase()) {
        lower = name.to_ascii_lowercase();
        &lower
    } else {
        name
    };
    matches!(
        name,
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
pub(crate) struct Parser<'a> {
    tokens: &'a [SyntaxToken],
    i: usize,
    array_key: bool,
    depth: usize,
    stack: crate::StackBudget,
}
impl<'a> Parser<'a> {
    pub fn new(tokens: &'a [SyntaxToken]) -> Self {
        Self {
            tokens,
            i: 0,
            array_key: false,
            depth: 0,
            stack: crate::StackBudget::new(),
        }
    }
    fn token(&self) -> &SyntaxToken {
        &self.tokens[self.i]
    }
    fn prev(&self) -> &SyntaxToken {
        &self.tokens[self.i.saturating_sub(1)]
    }
    fn peek(&self) -> &str {
        match self.token().kind {
            Kind::Name | Kind::Symbol => &self.token().text,
            Kind::End => "<eof>",
            _ => "<literal>",
        }
    }
    fn next(&mut self) -> Result<&'a SyntaxToken> {
        let t = &self.tokens[self.i];
        if t.kind == Kind::End {
            return Err(self.error("unexpected end of file"));
        }
        self.i += 1;
        Ok(t)
    }
    fn error(&self, msg: &str) -> MslangError {
        MslangError::at(error_code::ParseError, msg, &self.token().loc)
    }
    fn take(&mut self, s: &str) -> bool {
        if self.peek() == s {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, s: &str) -> Result<()> {
        if self.take(s) {
            Ok(())
        } else {
            Err(self.error(&format!("Expected {s}, got {}", self.peek())))
        }
    }
    fn name(&mut self) -> Result<&'a str> {
        if self.token().kind != Kind::Name {
            return Err(self.error("Expected identifier"));
        }
        Ok(&self.next()?.text)
    }
    pub fn expression(&mut self) -> Result<Ast> {
        let v = self.expr(0)?;
        if self.peek() != "<eof>" {
            return Err(self.error("Expected end of expression"));
        }
        Ok(v)
    }
    pub fn program(&mut self) -> Result<Ast> {
        let body = self.body("<eof>")?;
        Ok(Ast::List(body))
    }
    pub fn fragment(&mut self, ends: &crate::lexer::TokenSet) -> Result<Ast> {
        use crate::constants::lexer_type::*;
        let mut body = Vec::new();
        loop {
            let id = match self.peek() {
                "<eof>" => ltEof,
                "}" => ltEndCode,
                ")" => ltRPar,
                "]" => ltBracketClose,
                ";" => ltSemicolon,
                "," => ltComma,
                _ => ltNotSet,
            };
            if id != ltNotSet && ends.contains(id) {
                break;
            }
            if self.peek() == "<eof>" {
                return Err(self.error("Unexpected ltEof"));
            }
            if !self.take(";") {
                body.push(self.statement()?)
            }
        }
        Ok(Ast::List(body))
    }
    fn body(&mut self, end: &str) -> Result<Vec<Ast>> {
        let mut b = vec![];
        while self.peek() != end {
            if matches!(self.peek(), "let" | "var" | "const") {
                let kind = self.next()?.text.as_str();
                loop {
                    b.push(self.declaration_part(kind)?);
                    if !self.take(",") {
                        break;
                    }
                }
                if !self.take(";") && !matches!(self.peek(), "}" | "<eof>") {
                    return Err(self.error("Parse expression failed: expected ;"));
                }
            } else if !self.take(";") {
                b.push(self.statement()?)
            }
        }
        Ok(b)
    }
    fn block(&mut self, loc: Span) -> Result<Ast> {
        let b = if self.take("{") {
            let b = self.body("}")?;
            self.expect("}")?;
            b
        } else {
            vec![self.statement()?]
        };
        Ok(node!("Block", loc, "body", b))
    }
    fn params(&mut self) -> Result<Vec<Ast>> {
        self.expect("(")?;
        let mut params = vec![];
        while !self.take(")") {
            let rest = self.take("...");
            let loc = self.token().loc;
            let name = self.name()?;
            let default = if self.take("=") {
                self.expr(0)?
            } else {
                Ast::NULL
            };
            params.push(node!(
                "Param", loc, "name", name, "rest", rest, "default", default
            ));
            if !self.take(",") {
                self.expect(")")?;
                break;
            }
        }
        Ok(params)
    }
    fn function(
        &mut self,
        kind: &'static str,
        name: Ast,
        loc: Span,
        params: Vec<Ast>,
        arrow: bool,
    ) -> Result<Ast> {
        let body = if self.take("{") {
            let v = self.body("}")?;
            self.expect("}")?;
            v
        } else if arrow {
            let loc = self.token().loc;
            vec![node!("Return", loc, "argument", self.expr(0)?)]
        } else {
            return Err(self.error("Expected function body"));
        };
        Ok(node!(
            kind, loc, "name", name, "arrow", arrow, "params", params, "body", body
        ))
    }
    fn declaration(&mut self) -> Result<Ast> {
        let kind = self.next()?.text.as_str();
        self.declaration_part(kind)
    }
    fn declaration_part(&mut self, kind: &str) -> Result<Ast> {
        let loc = self.token().loc;
        let name = self.name()?;
        if reserved_word(name) {
            return Err(MslangError::at(
                error_code::ParseError,
                &format!("'{kind}' cannot declare reserved word \"{name}\""),
                &self.prev().loc,
            ));
        }
        let init = if self.take("=") {
            self.expr(0)?
        } else if kind == "const" && self.peek() != "of" {
            return Err(self.error(&format!(
                "'const' declaration of \"{name}\" requires an initializer"
            )));
        } else {
            Ast::NULL
        };
        Ok(node!(
            "VariableDeclaration",
            loc,
            "kind",
            kind,
            "name",
            name,
            "init",
            init
        ))
    }
    fn expr_stmt(&mut self) -> Result<Ast> {
        let v = self.expr(0)?;
        Ok(node!("ExpressionStatement", v.span(), "expression", v))
    }
    fn statement(&mut self) -> Result<Ast> {
        self.depth += 1;
        if self.depth > 128 || self.stack.exhausted() {
            return Err(self.error("Nesting limit exceeded"));
        }
        let result = self.statement_inner();
        self.depth -= 1;
        result
    }
    fn statement_inner(&mut self) -> Result<Ast> {
        let loc = self.token().loc;
        let v = match self.peek() {
            "let" | "var" | "const" => self.declaration()?,
            "function" => {
                self.next()?;
                let name = self.name()?;
                if reserved_word(name) {
                    return Err(MslangError::at(
                        error_code::ParseError,
                        &format!("Function name cannot be a reserved word \"{name}\""),
                        &self.prev().loc,
                    ));
                }
                let p = self.params()?;
                return self.function("FunctionDeclaration", name.into(), loc, p, false);
            }
            "class" => {
                self.next()?;
                let name = self.name()?;
                if reserved_word(name) {
                    return Err(MslangError::at(
                        error_code::ParseError,
                        &format!("Class name cannot be a reserved word \"{name}\""),
                        &self.prev().loc,
                    ));
                }
                let parent = if self.take("extends") {
                    Ast::from(self.name()?)
                } else {
                    Ast::NULL
                };
                self.expect("{")?;
                let mut methods = vec![];
                while !self.take("}") {
                    let l = self.token().loc;
                    let n = self.name()?;
                    let p = self.params()?;
                    methods.push(self.function("Method", n.into(), l, p, false)?)
                }
                return Ok(node!(
                    "ClassDeclaration",
                    loc,
                    "name",
                    name,
                    "superClass",
                    parent,
                    "methods",
                    methods
                ));
            }
            "return" | "throw" => {
                let k = self.next()?.text.as_str();
                let arg = if matches!(self.peek(), ";" | "}" | "<eof>") {
                    Ast::NULL
                } else {
                    self.expr(0)?
                };
                node!(
                    if k == "return" { "Return" } else { "Throw" },
                    loc,
                    "argument",
                    arg
                )
            }
            "break" | "continue" => {
                let k = self.next()?.text.as_str();
                node!(if k == "break" { "Break" } else { "Continue" }, loc)
            }
            "if" | "while" => {
                let k = self.next()?.text.as_str();
                self.expect("(")?;
                let test = self.expr(0)?;
                self.expect(")")?;
                let b = self.block(self.prev().loc)?;
                if k == "while" {
                    return Ok(node!("While", loc, "test", test, "body", b));
                }
                let alt = if self.take("else") {
                    self.block(self.prev().loc)?
                } else {
                    Ast::NULL
                };
                return Ok(node!(
                    "If",
                    loc,
                    "test",
                    test,
                    "consequent",
                    b,
                    "alternate",
                    alt
                ));
            }
            "for" => {
                self.next()?;
                self.expect("(")?;
                let mut init = vec![];
                if self.peek() != ";" {
                    if matches!(self.peek(), "var" | "let" | "const") {
                        init.push(self.declaration()?)
                    } else {
                        init.push(self.expr_stmt()?)
                    }
                    if self.take("of") {
                        let iterable = self.expr(0)?;
                        self.expect(")")?;
                        let b = self.block(self.token().loc)?;
                        let n = &init[0];
                        return Ok(node!(
                            "ForOf",
                            loc,
                            "kind",
                            n["kind"].scalar().clone(),
                            "name",
                            n.get("name")
                                .unwrap_or(&n["expression"]["name"])
                                .scalar()
                                .clone(),
                            "iterable",
                            iterable,
                            "body",
                            b
                        ));
                    }
                    while self.take(",") {
                        init.push(self.expr_stmt()?)
                    }
                }
                self.expect(";")?;
                let test = if self.peek() == ";" {
                    Ast::NULL
                } else {
                    self.expr(0)?
                };
                self.expect(";")?;
                let mut update = vec![];
                self.take(";");
                while self.peek() != ")" {
                    update.push(self.expr_stmt()?);
                    self.take(";");
                    if !self.take(",") {
                        break;
                    }
                }
                self.expect(")")?;
                let b = self.block(self.token().loc)?;
                return Ok(node!(
                    "For", loc, "init", init, "test", test, "update", update, "body", b
                ));
            }
            "switch" => {
                self.next()?;
                self.expect("(")?;
                let d = self.expr(0)?;
                self.expect(")")?;
                self.expect("{")?;
                let mut cases = vec![];
                while !self.take("}") {
                    let mut l = self.token().loc;
                    let test = if self.take("case") {
                        self.expr(0)?
                    } else {
                        self.expect("default")?;
                        l = self.token().loc;
                        Ast::NULL
                    };
                    self.expect(":")?;
                    let mut body = vec![];
                    while !matches!(self.peek(), "case" | "default" | "}") {
                        body.push(self.statement()?)
                    }
                    cases.push(node!("SwitchCase", l, "test", test, "body", body))
                }
                return Ok(node!("Switch", loc, "discriminant", d, "cases", cases));
            }
            "try" => {
                self.next()?;
                let b = self.block(self.token().loc)?;
                let (mut param, mut handler, mut fin) = (Ast::NULL, Ast::NULL, Ast::NULL);
                if self.take("catch") {
                    let l = self.prev().loc;
                    if self.take("(") {
                        param = self.name()?.into();
                        self.expect(")")?;
                    }
                    handler = self.block(l)?
                }
                if self.take("finally") {
                    fin = self.block(self.prev().loc)?
                }
                if fin.is_null() && handler.is_null() {
                    return Err(self.error("Expected catch or finally"));
                }
                return Ok(node!(
                    "Try",
                    loc,
                    "block",
                    b,
                    "param",
                    param,
                    "handler",
                    handler,
                    "finalizer",
                    fin
                ));
            }
            "{" => return self.block(loc),
            _ => self.expr_stmt()?,
        };
        if !self.take(";") && !matches!(self.peek(), "}" | "<eof>" | "else") {
            return Err(self.error("Parse expression failed: expected ;"));
        }
        Ok(v)
    }
    fn args(&mut self) -> Result<Vec<Ast>> {
        let key = self.array_key;
        self.array_key = false;
        let r = self.args_inner();
        self.array_key = key;
        r
    }
    fn args_inner(&mut self) -> Result<Vec<Ast>> {
        let mut args = vec![];
        self.expect("(")?;
        while !self.take(")") {
            args.push(self.expr(0)?);
            if !self.take(",") {
                self.expect(")")?;
                break;
            }
        }
        Ok(args)
    }
    fn primary(&mut self) -> Result<Ast> {
        if self.peek() == "<eof>" {
            return Err(MslangError::at(
                error_code::ParseError,
                "Parse expression failed",
                &self.prev().loc,
            ));
        }
        let t = self.next()?;
        let loc = t.loc;
        let s = t.text.as_str();
        if t.kind == Kind::String {
            return Ok(node!("Literal", loc, "value", s));
        }
        if t.kind == Kind::Number {
            let value = s
                .parse::<i64>()
                .map(Json::from)
                .unwrap_or_else(|_| Json::from(s.parse::<f64>().unwrap()));
            return Ok(node!("Literal", loc, "value", value));
        }
        let v = match s {
            "true" | "false" | "null" => {
                node!(
                    "Literal",
                    loc,
                    "value",
                    match s {
                        "true" => Json::Bool(true),
                        "false" => Json::Bool(false),
                        _ => Json::Null,
                    }
                )
            }
            "clone" | "die" | "empty" | "abstract" | "private" | "goto" | "protected"
            | "foreach" | "static" | "public" | "delete" | "unset" => {
                return Err(MslangError::at(
                    error_code::ParseError,
                    &format!("Using reserved word \"{s}\""),
                    &loc,
                ));
            }
            "this" => node!("This", loc),
            "new" => {
                let l = self.token().loc;
                let n = self.name()?;
                let args = self.args()?;
                node!("New", l, "callee", n, "arguments", args)
            }
            "super" => {
                let m = if self.take(".") {
                    Ast::from(self.name()?)
                } else {
                    Ast::NULL
                };
                let l = if m.is_null() {
                    self.token().loc
                } else {
                    self.prev().loc
                };
                let l = if !m.is_null() {
                    let mut l = l;
                    l.column -= 1;
                    l
                } else {
                    l
                };
                let a = self.args()?;
                node!("SuperCall", l, "method", m, "arguments", a)
            }
            "exists" => {
                self.expect("(")?;
                let a = self.expr(0)?;
                self.expect(")")?;
                node!("Exists", loc, "argument", a)
            }
            "function" => {
                let name = if self.peek() == "(" {
                    Ast::NULL
                } else {
                    self.name()?.into()
                };
                let p = self.params()?;
                self.function("Function", name, loc, p, false)?
            }
            "(" => {
                let save = self.i;
                self.i -= 1;
                let p = self.params();
                if let Ok(params) = p
                    && self.take("=>")
                {
                    return self.function("Function", Ast::NULL, loc, params, true);
                }
                self.i = save;
                let key = self.array_key;
                self.array_key = false;
                if self.peek() == ")" {
                    return Err(MslangError::at(
                        error_code::ParseError,
                        "Parse expression failed",
                        &loc,
                    ));
                }
                let v = self.expr(0)?;
                self.array_key = key;
                if self.peek() == ";" {
                    return Err(MslangError::at(
                        error_code::ParseError,
                        "Parse lexer expression failed, found token ltSemicolon expected ltRPar",
                        &loc,
                    ));
                }
                self.expect(")")?;
                v
            }
            "[" => {
                let mut elems = vec![];
                while !self.take("]") {
                    let old = self.array_key;
                    self.array_key = true;
                    let k = self.expr(0)?;
                    self.array_key = old;
                    elems.push(if self.take("=>") {
                        node!("KeyedElement", k.span(), "key", k, "value", self.expr(0)?)
                    } else {
                        k
                    });
                    if !self.take(",") {
                        self.expect("]")?;
                        break;
                    }
                }
                node!("Array", loc, "elements", elems)
            }
            "{" => {
                let mut props = vec![];
                while !self.take("}") {
                    let key = self.next()?;
                    self.expect(":")?;
                    let l = self.prev().loc;
                    let v = self.expr(0)?;
                    props.push(node!("Property", l, "key", key.text.as_str(), "value", v));
                    if !self.take(",") {
                        self.expect("}")?;
                        break;
                    }
                }
                node!("Object", loc, "properties", props)
            }
            "-" | "+" | "!" | "typeof" | "++" | "--" | "..." => {
                let a = self.expr(15)?;
                if matches!(s, "++" | "--") && optional_target(&a) {
                    return Err(self.error("Optional chain is read only"));
                }
                let l = loc.through(a.span());
                match s {
                    "..." => node!("Spread", loc, "argument", a),
                    "++" | "--" => node!("Update", l, "operator", s, "prefix", true, "argument", a),
                    _ => node!("Unary", l, "operator", s, "argument", a),
                }
            }
            _ if t.kind == Kind::Name && s != "class" => {
                if reserved_word(s) {
                    return Err(MslangError::at(
                        error_code::ParseError,
                        &format!("Using reserved word \"{s}\""),
                        &loc,
                    ));
                }
                if !self.array_key && self.take("=>") {
                    let p = node!("Param", loc, "name", s, "default", Ast::NULL, "rest", false);
                    self.function("Function", Ast::NULL, loc, vec![p], true)?
                } else {
                    node!("Identifier", loc, "name", s)
                }
            }
            _ => {
                return Err(MslangError::at(
                    error_code::ParseError,
                    "Parse expression failed",
                    &loc,
                ));
            }
        };
        Ok(v)
    }
    fn expr(&mut self, min: u8) -> Result<Ast> {
        self.depth += 1;
        if self.depth > 128 || self.stack.exhausted() {
            return Err(self.error("Nesting limit exceeded"));
        }
        let v = self.expression_inner(min);
        self.depth -= 1;
        v
    }
    fn expression_inner(&mut self, min: u8) -> Result<Ast> {
        let grouped = self.peek() == "(";
        let mut v = self.primary()?;
        if !grouped && min > 1 && v["arrow"].scalar() == true {
            return Err(self.error("Unexpected ltArraySeparator"));
        }
        loop {
            let start = v.span();
            match self.peek() {
                "." | "?." | "::" | "[" => {
                    let opt = self.take("?.");
                    let ns = self.take("::");
                    let (k, computed, end) = if self.take("[") {
                        let l = self.prev().loc;
                        let k = self.expr(0)?;
                        self.expect("]")?;
                        (k, true, l)
                    } else {
                        if !opt && !ns {
                            self.expect(".")?
                        }
                        let name = self.name()?;
                        (Ast::from(name), false, self.prev().loc)
                    };
                    let call = !computed && self.peek() == "(";
                    let l = if ns {
                        start
                    } else if call || (!computed && self.peek() == "=") {
                        start.through(self.token().loc)
                    } else {
                        start.through(end)
                    };
                    v = node!(
                        "Member",
                        l,
                        "object",
                        v,
                        "computed",
                        computed,
                        "optional",
                        opt && !call,
                        "property",
                        k
                    );
                    if call {
                        let a = self.args()?;
                        v = node!("Call", l, "callee", v, "optional", opt, "arguments", a)
                    }
                    continue;
                }
                "(" => {
                    let opening = self.token().loc;
                    let l = if v.kind() == "Identifier" {
                        v.relocate(opening);
                        opening
                    } else {
                        start.through(opening)
                    };
                    let a = self.args()?;
                    v = node!("Call", l, "callee", v, "arguments", a, "optional", false);
                    continue;
                }
                "++" | "--" => {
                    if optional_target(&v) {
                        return Err(self.error("Optional chain is read only"));
                    }
                    let t = self.next()?;
                    let l = start.through(t.loc);
                    v = node!(
                        "Update",
                        l,
                        "operator",
                        t.text.as_str(),
                        "prefix",
                        false,
                        "argument",
                        v
                    );
                    continue;
                }
                _ => {}
            }
            let prec = match self.peek() {
                "=" | "+=" | "-=" | "*=" | "/=" | "%=" => 1,
                "?" => 2,
                "??" => 3,
                "||" => 4,
                "&&" => 5,
                "|" => 6,
                "^" => 7,
                "&" => 8,
                "==" | "!=" => 9,
                "<" | ">" | "<=" | ">=" | "instanceof" => 10,
                "<<" | ">>" | ">>>" => 11,
                "+" | "-" => 12,
                "*" | "/" | "%" => 13,
                _ => break,
            };
            if prec < min {
                break;
            }
            let operator_token = self.next()?;
            let op = operator_token.text.as_str();
            if matches!(self.peek(), "<eof>" | ";" | "}" | ")" | "]") {
                return Err(MslangError::at(
                    error_code::ParseError,
                    "Parse expression failed",
                    &operator_token.loc,
                ));
            }
            if op == "?" {
                let yes = self.expr(0)?;
                self.expect(":")?;
                let no = self.expr(2)?;
                let l = self.token().loc;
                v = node!(
                    "Conditional",
                    l,
                    "test",
                    v,
                    "consequent",
                    yes,
                    "alternate",
                    no
                );
                continue;
            }
            let rhs = self.expr(if prec == 1 { prec } else { prec + 1 })?;
            if prec == 1 {
                if v.kind() == "Literal"
                    && (v["value"].scalar().is_null() || v["value"].scalar().is_boolean())
                {
                    v = node!("Identifier", start, "name", v["value"].scalar().to_string())
                }
                if optional_target(&v) || !matches!(v.kind(), "Identifier" | "Member") {
                    return Err(self.error("Invalid assignment target"));
                }
                v = node!(
                    "Assignment",
                    start,
                    "operator",
                    op,
                    "target",
                    v,
                    "value",
                    rhs
                )
            } else {
                let l = start.through(rhs.span());
                v = node!(
                    if matches!(op, "&&" | "||" | "??") {
                        "Logical"
                    } else {
                        "Binary"
                    },
                    l,
                    "operator",
                    op,
                    "left",
                    v,
                    "right",
                    rhs
                )
            }
        }
        Ok(v)
    }
}

fn optional_target(n: &Ast) -> bool {
    let mut node = n;
    while node.kind() == "Member" {
        if node["optional"].scalar() == true {
            return true;
        }
        node = &node["object"];
    }
    false
}
