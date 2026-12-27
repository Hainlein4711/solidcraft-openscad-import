use crate::lexer::{Token, TokenKind};
use std::rc::Rc;

/// Nesting limit: the parser recurses, and a plugin's stack is small.
const MAX_NESTING: usize = 48;

#[derive(Debug, Clone)]
pub enum Expr {
    Number(f64),
    Bool(bool),
    Str(String),
    Undef,
    Var(String),
    VecLit(Vec<ListItem>),
    Range {
        start: Box<Expr>,
        step: Option<Box<Expr>>,
        end: Box<Expr>,
    },
    Unary {
        op: UnOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Ternary {
        cond: Box<Expr>,
        then_e: Box<Expr>,
        else_e: Box<Expr>,
    },
    Index {
        target: Box<Expr>,
        idx: Box<Expr>,
    },
    Member {
        target: Box<Expr>,
        name: String,
    },
    Call {
        name: String,
        args: Vec<Arg>,
    },
    /// `let(a = 1) expr`
    Let {
        args: Vec<Arg>,
        body: Box<Expr>,
    },
    /// `assert(cond, "message") expr`
    Assert {
        args: Vec<Arg>,
        body: Box<Expr>,
    },
}

/// One entry of a `[...]` list, which can be a list comprehension.
#[derive(Debug, Clone)]
pub enum ListItem {
    Expr(Expr),
    Each(Box<ListItem>),
    For {
        vars: Vec<Arg>,
        body: Box<ListItem>,
    },
    /// `for (init; cond; next)`
    ForC {
        init: Vec<Arg>,
        cond: Expr,
        next: Vec<Arg>,
        body: Box<ListItem>,
    },
    If {
        cond: Expr,
        then_item: Box<ListItem>,
        else_item: Option<Box<ListItem>>,
    },
    Let {
        args: Vec<Arg>,
        body: Box<ListItem>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone)]
pub struct Arg {
    pub name: Option<String>,
    pub value: Expr,
}

#[derive(Debug, Clone)]
pub struct ParamDecl {
    pub name: String,
    pub default: Option<Expr>,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Assign {
        name: String,
        value: Expr,
    },
    ModuleDef {
        name: String,
        params: Rc<Vec<ParamDecl>>,
        body: Rc<Vec<Stmt>>,
    },
    FuncDef {
        name: String,
        params: Rc<Vec<ParamDecl>>,
        expr: Rc<Expr>,
    },
    Block(Vec<Stmt>),
    If {
        cond: Expr,
        then_branch: Vec<Stmt>,
        else_branch: Vec<Stmt>,
    },
    /// Every module call, `for`, `let` and `intersection_for` included.
    Call {
        name: String,
        args: Vec<Arg>,
        children: Rc<Vec<Stmt>>,
    },
    /// `*` and `%` leave their object out of the model.
    Disabled,
    /// `!`: only this object is built.
    Root(Box<Stmt>),
    UseInclude(String),
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    nesting: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&TokenKind> {
        self.tokens.get(self.pos).map(|t| &t.kind)
    }

    fn peek_at(&self, offset: usize) -> Option<&TokenKind> {
        self.tokens.get(self.pos + offset).map(|t| &t.kind)
    }

    fn line(&self) -> usize {
        self.tokens
            .get(self.pos)
            .or_else(|| self.tokens.last())
            .map_or(1, |t| t.line)
    }

    fn bump(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn expect(&mut self, expected: &TokenKind) -> Result<(), String> {
        match self.peek() {
            Some(k) if k == expected => {
                self.pos += 1;
                Ok(())
            }
            Some(k) => Err(format!("line {}: expected {expected:?}, got {k:?}", self.line())),
            None => Err(format!("line {}: unexpected end of file, expected {expected:?}", self.line())),
        }
    }

    fn parse_program(&mut self) -> Result<Vec<Stmt>, String> {
        let mut out = Vec::new();
        while self.peek().is_some() {
            out.push(self.parse_stmt()?);
        }
        Ok(out)
    }

    fn nested<T>(
        &mut self,
        parse: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.nesting >= MAX_NESTING {
            return Err(format!(
                "line {}: nested more than {MAX_NESTING} levels deep",
                self.line()
            ));
        }
        self.nesting += 1;
        let out = parse(self);
        self.nesting -= 1;
        out
    }

    fn parse_stmt(&mut self) -> Result<Stmt, String> {
        self.nested(Self::parse_stmt_inner)
    }

    fn parse_stmt_inner(&mut self) -> Result<Stmt, String> {
        let Some(first) = self.peek().cloned() else {
            return Err(format!("line {}: unexpected end of input", self.line()));
        };
        match first {
            TokenKind::Semi => {
                self.pos += 1;
                Ok(Stmt::Block(Vec::new()))
            }
            TokenKind::UseInclude(text) => {
                self.pos += 1;
                Ok(Stmt::UseInclude(text))
            }
            TokenKind::LBrace => Ok(Stmt::Block(self.parse_block()?)),
            TokenKind::Star | TokenKind::Percent => {
                self.pos += 1;
                self.parse_stmt()?;
                Ok(Stmt::Disabled)
            }
            TokenKind::Hash => {
                self.pos += 1;
                self.parse_stmt()
            }
            TokenKind::Bang => {
                self.pos += 1;
                Ok(Stmt::Root(Box::new(self.parse_stmt()?)))
            }
            TokenKind::Ident(name) => match (name.as_str(), self.peek_at(1)) {
                ("module", Some(TokenKind::Ident(_))) => self.parse_module_def(),
                ("function", Some(TokenKind::Ident(_))) => self.parse_func_def(),
                ("if", _) => self.parse_if(),
                (_, Some(TokenKind::Eq)) => {
                    self.pos += 2;
                    let value = self.parse_expr()?;
                    self.expect(&TokenKind::Semi)?;
                    Ok(Stmt::Assign { name, value })
                }
                (_, Some(TokenKind::LParen)) => {
                    self.pos += 1;
                    let args = self.parse_arg_list()?;
                    let children = Rc::new(self.parse_body()?);
                    Ok(Stmt::Call {
                        name,
                        args,
                        children,
                    })
                }
                _ => Err(self.unexpected_statement()),
            },
            _ => Err(self.unexpected_statement()),
        }
    }

    fn unexpected_statement(&self) -> String {
        format!(
            "line {}: unexpected token {:?} in statement",
            self.line(),
            self.peek()
        )
    }

    /// What a module call, `if` or module definition applies to: `;`, `{ ... }` or one statement.
    fn parse_body(&mut self) -> Result<Vec<Stmt>, String> {
        match self.peek() {
            None => Ok(Vec::new()),
            Some(TokenKind::Semi) => {
                self.pos += 1;
                Ok(Vec::new())
            }
            Some(TokenKind::LBrace) => self.parse_block(),
            Some(_) => Ok(vec![self.parse_stmt()?]),
        }
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, String> {
        self.expect(&TokenKind::LBrace)?;
        let mut stmts = Vec::new();
        while let Some(k) = self.peek() {
            if *k == TokenKind::RBrace {
                self.pos += 1;
                return Ok(stmts);
            }
            if *k == TokenKind::Semi {
                self.pos += 1;
                continue;
            }
            stmts.push(self.parse_stmt()?);
        }
        Err(format!("line {}: unterminated '{{' block", self.line()))
    }

    fn parse_param_list(&mut self) -> Result<Vec<ParamDecl>, String> {
        self.expect(&TokenKind::LParen)?;
        let mut params = Vec::new();
        while let Some(k) = self.peek() {
            if *k == TokenKind::RParen {
                self.pos += 1;
                return Ok(params);
            }
            let Some(Token {
                kind: TokenKind::Ident(name),
                ..
            }) = self.bump()
            else {
                return Err(format!("line {}: expected parameter name", self.line()));
            };
            let default = if self.peek() == Some(&TokenKind::Eq) {
                self.pos += 1;
                Some(self.parse_expr()?)
            } else {
                None
            };
            params.push(ParamDecl { name, default });
            if self.peek() == Some(&TokenKind::Comma) {
                self.pos += 1;
            } else {
                self.expect(&TokenKind::RParen)?;
                return Ok(params);
            }
        }
        Err(format!("line {}: unterminated parameter list", self.line()))
    }

    fn parse_definition_head(&mut self, what: &str) -> Result<(String, Vec<ParamDecl>), String> {
        self.pos += 1; // `module` or `function`
        let Some(Token {
            kind: TokenKind::Ident(name),
            ..
        }) = self.bump()
        else {
            return Err(format!("line {}: expected {what} name", self.line()));
        };
        Ok((name, self.parse_param_list()?))
    }

    fn parse_module_def(&mut self) -> Result<Stmt, String> {
        let (name, params) = self.parse_definition_head("module")?;
        Ok(Stmt::ModuleDef {
            name,
            params: Rc::new(params),
            body: Rc::new(self.parse_body()?),
        })
    }

    fn parse_func_def(&mut self) -> Result<Stmt, String> {
        let (name, params) = self.parse_definition_head("function")?;
        self.expect(&TokenKind::Eq)?;
        let expr = self.parse_expr()?;
        self.expect(&TokenKind::Semi)?;
        Ok(Stmt::FuncDef {
            name,
            params: Rc::new(params),
            expr: Rc::new(expr),
        })
    }

    fn parse_if(&mut self) -> Result<Stmt, String> {
        self.pos += 1; // if
        self.expect(&TokenKind::LParen)?;
        let cond = self.parse_expr()?;
        self.expect(&TokenKind::RParen)?;
        let then_branch = self.parse_body()?;
        let else_branch = if self.at_ident("else") {
            self.pos += 1;
            self.parse_body()?
        } else {
            Vec::new()
        };
        Ok(Stmt::If {
            cond,
            then_branch,
            else_branch,
        })
    }

    fn at_ident(&self, word: &str) -> bool {
        matches!(self.peek(), Some(TokenKind::Ident(s)) if s == word)
    }

    fn parse_arg_list(&mut self) -> Result<Vec<Arg>, String> {
        self.expect(&TokenKind::LParen)?;
        let mut args = Vec::new();
        while let Some(k) = self.peek() {
            if *k == TokenKind::RParen {
                self.pos += 1;
                return Ok(args);
            }
            let arg = self.parse_arg()?;
            args.push(arg);
            if self.peek() == Some(&TokenKind::Comma) {
                self.pos += 1;
            } else {
                self.expect(&TokenKind::RParen)?;
                return Ok(args);
            }
        }
        Err(format!("line {}: unterminated argument list", self.line()))
    }

    fn parse_arg(&mut self) -> Result<Arg, String> {
        let name = match (self.peek(), self.peek_at(1)) {
            (Some(TokenKind::Ident(name)), Some(TokenKind::Eq)) => Some(name.clone()),
            _ => None,
        };
        if name.is_some() {
            self.pos += 2;
        }
        Ok(Arg {
            name,
            value: self.parse_expr()?,
        })
    }

    fn parse_expr(&mut self) -> Result<Expr, String> {
        self.nested(Self::parse_ternary)
    }

    fn starts_comprehension(&self) -> bool {
        match (self.peek(), self.peek_at(1)) {
            (Some(TokenKind::Ident(word)), Some(TokenKind::LParen)) => {
                matches!(word.as_str(), "for" | "if" | "let" | "each")
            }
            (Some(TokenKind::Ident(word)), _) => word == "each",
            _ => false,
        }
    }

    /// One list entry: an expression, or `for`, `if`, `let` or `each` with what it applies to.
    fn parse_list_item(&mut self) -> Result<ListItem, String> {
        self.nested(Self::parse_list_item_inner)
    }

    fn parse_list_item_inner(&mut self) -> Result<ListItem, String> {
        if !self.starts_comprehension() {
            // `(for (...) ...)`: brackets around a comprehension
            if self.peek() == Some(&TokenKind::LParen) {
                let start = self.pos;
                self.pos += 1;
                if self.starts_comprehension() && !self.at_ident("let") {
                    let item = self.parse_list_item()?;
                    self.expect(&TokenKind::RParen)?;
                    return Ok(item);
                }
                self.pos = start;
            }
            return Ok(ListItem::Expr(self.parse_expr()?));
        }
        let Some(TokenKind::Ident(word)) = self.bump().map(|t| t.kind) else {
            return Err(self.unexpected_statement());
        };
        match word.as_str() {
            "each" => Ok(ListItem::Each(Box::new(self.parse_list_item()?))),
            "let" => Ok(ListItem::Let {
                args: self.parse_arg_list()?,
                body: Box::new(self.parse_list_item()?),
            }),
            "if" => {
                self.expect(&TokenKind::LParen)?;
                let cond = self.parse_expr()?;
                self.expect(&TokenKind::RParen)?;
                let then_item = Box::new(self.parse_list_item()?);
                let else_item = if self.at_ident("else") {
                    self.pos += 1;
                    Some(Box::new(self.parse_list_item()?))
                } else {
                    None
                };
                Ok(ListItem::If {
                    cond,
                    then_item,
                    else_item,
                })
            }
            _ => {
                self.expect(&TokenKind::LParen)?;
                let mut vars = self.parse_args_until_semi_or_paren()?;
                if self.peek() != Some(&TokenKind::Semi) {
                    self.expect(&TokenKind::RParen)?;
                    return Ok(ListItem::For {
                        vars,
                        body: Box::new(self.parse_list_item()?),
                    });
                }
                self.pos += 1;
                let cond = self.parse_expr()?;
                self.expect(&TokenKind::Semi)?;
                let next = self.parse_args_until_semi_or_paren()?;
                self.expect(&TokenKind::RParen)?;
                Ok(ListItem::ForC {
                    init: std::mem::take(&mut vars),
                    cond,
                    next,
                    body: Box::new(self.parse_list_item()?),
                })
            }
        }
    }

    fn parse_args_until_semi_or_paren(&mut self) -> Result<Vec<Arg>, String> {
        let mut args = Vec::new();
        while !matches!(self.peek(), Some(TokenKind::Semi | TokenKind::RParen) | None) {
            args.push(self.parse_arg()?);
            if self.peek() == Some(&TokenKind::Comma) {
                self.pos += 1;
            } else {
                break;
            }
        }
        Ok(args)
    }

    fn parse_ternary(&mut self) -> Result<Expr, String> {
        let cond = self.parse_or()?;
        if self.peek() == Some(&TokenKind::Question) {
            self.pos += 1;
            let then_e = self.parse_expr()?;
            self.expect(&TokenKind::Colon)?;
            let else_e = self.parse_ternary()?;
            Ok(Expr::Ternary {
                cond: Box::new(cond),
                then_e: Box::new(then_e),
                else_e: Box::new(else_e),
            })
        } else {
            Ok(cond)
        }
    }

    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_and()?;
        while self.peek() == Some(&TokenKind::OrOr) {
            self.pos += 1;
            let rhs = self.parse_and()?;
            lhs = Expr::Binary {
                op: BinOp::Or,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_eq()?;
        while self.peek() == Some(&TokenKind::AndAnd) {
            self.pos += 1;
            let rhs = self.parse_eq()?;
            lhs = Expr::Binary {
                op: BinOp::And,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_eq(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_cmp()?;
        loop {
            let op = match self.peek() {
                Some(TokenKind::EqEq) => BinOp::Eq,
                Some(TokenKind::NotEq) => BinOp::Ne,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_cmp()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Some(TokenKind::Lt) => BinOp::Lt,
                Some(TokenKind::Le) => BinOp::Le,
                Some(TokenKind::Gt) => BinOp::Gt,
                Some(TokenKind::Ge) => BinOp::Ge,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_add()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Some(TokenKind::Plus) => BinOp::Add,
                Some(TokenKind::Minus) => BinOp::Sub,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_mul()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Some(TokenKind::Star) => BinOp::Mul,
                Some(TokenKind::Slash) => BinOp::Div,
                Some(TokenKind::Percent) => BinOp::Mod,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_unary()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Some(TokenKind::Minus) => {
                self.pos += 1;
                Ok(Expr::Unary {
                    op: UnOp::Neg,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            Some(TokenKind::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(TokenKind::Bang) => {
                self.pos += 1;
                Ok(Expr::Unary {
                    op: UnOp::Not,
                    expr: Box::new(self.parse_unary()?),
                })
            }
            _ => self.parse_pow(),
        }
    }

    fn parse_pow(&mut self) -> Result<Expr, String> {
        let lhs = self.parse_postfix()?;
        if self.peek() == Some(&TokenKind::Caret) {
            self.pos += 1;
            let rhs = self.parse_unary()?;
            Ok(Expr::Binary {
                op: BinOp::Pow,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            })
        } else {
            Ok(lhs)
        }
    }

    fn parse_postfix(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_primary()?;
        loop {
            match self.peek() {
                Some(TokenKind::LBracket) => {
                    self.pos += 1;
                    let idx = self.parse_expr()?;
                    self.expect(&TokenKind::RBracket)?;
                    expr = Expr::Index {
                        target: Box::new(expr),
                        idx: Box::new(idx),
                    };
                }
                Some(TokenKind::Dot) => {
                    self.pos += 1;
                    let Some(TokenKind::Ident(name)) = self.bump().map(|t| t.kind) else {
                        return Err(format!("line {}: expected a name after '.'", self.line()));
                    };
                    expr = Expr::Member {
                        target: Box::new(expr),
                        name,
                    };
                }
                _ => return Ok(expr),
            }
        }
    }

    /// `assert(...)` and `echo(...)` in an expression may stand alone.
    fn parse_optional_expr(&mut self) -> Result<Expr, String> {
        match self.peek() {
            None
            | Some(
                TokenKind::Semi
                | TokenKind::Comma
                | TokenKind::RParen
                | TokenKind::RBracket
                | TokenKind::Colon,
            ) => Ok(Expr::Undef),
            _ => self.parse_expr(),
        }
    }

    fn parse_list_rest(&mut self, first: ListItem) -> Result<Expr, String> {
        let mut items = vec![first];
        while self.peek() == Some(&TokenKind::Comma) {
            self.pos += 1;
            if self.peek() == Some(&TokenKind::RBracket) {
                break;
            }
            items.push(self.parse_list_item()?);
        }
        self.expect(&TokenKind::RBracket)?;
        Ok(Expr::VecLit(items))
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        let Some(tok) = self.bump() else {
            return Err(format!("line {}: unexpected end of expression", self.line()));
        };
        match tok.kind {
            TokenKind::Number(n) => Ok(Expr::Number(n)),
            TokenKind::Str(s) => Ok(Expr::Str(s)),
            TokenKind::Ident(id) => {
                if self.peek() == Some(&TokenKind::LParen) {
                    let args = self.parse_arg_list()?;
                    match id.as_str() {
                        "let" => Ok(Expr::Let {
                            args,
                            body: Box::new(self.parse_expr()?),
                        }),
                        "assert" => Ok(Expr::Assert {
                            args,
                            body: Box::new(self.parse_optional_expr()?),
                        }),
                        "echo" => self.parse_optional_expr(),
                        "function" => Err(format!(
                            "line {}: function literals are not supported",
                            tok.line
                        )),
                        _ => Ok(Expr::Call { name: id, args }),
                    }
                } else {
                    match id.as_str() {
                        "true" => Ok(Expr::Bool(true)),
                        "false" => Ok(Expr::Bool(false)),
                        "undef" => Ok(Expr::Undef),
                        _ => Ok(Expr::Var(id)),
                    }
                }
            }
            TokenKind::LParen => {
                let e = self.parse_expr()?;
                self.expect(&TokenKind::RParen)?;
                Ok(e)
            }
            TokenKind::LBracket => {
                if self.peek() == Some(&TokenKind::RBracket) {
                    self.pos += 1;
                    return Ok(Expr::VecLit(Vec::new()));
                }
                let first = match self.parse_list_item()? {
                    ListItem::Expr(e) => e,
                    item => return self.parse_list_rest(item),
                };
                if self.peek() == Some(&TokenKind::Colon) {
                    self.pos += 1;
                    let second = self.parse_expr()?;
                    if self.peek() == Some(&TokenKind::Colon) {
                        self.pos += 1;
                        let third = self.parse_expr()?;
                        self.expect(&TokenKind::RBracket)?;
                        return Ok(Expr::Range {
                            start: Box::new(first),
                            step: Some(Box::new(second)),
                            end: Box::new(third),
                        });
                    }
                    self.expect(&TokenKind::RBracket)?;
                    return Ok(Expr::Range {
                        start: Box::new(first),
                        step: None,
                        end: Box::new(second),
                    });
                }
                self.parse_list_rest(ListItem::Expr(first))
            }
            other => Err(format!(
                "line {}: unexpected token {other:?} in expression",
                tok.line
            )),
        }
    }
}

pub fn parse(tokens: &[Token]) -> Result<Vec<Stmt>, String> {
    let mut p = Parser {
        tokens,
        pos: 0,
        nesting: 0,
    };
    p.parse_program()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::tokenize;

    #[test]
    fn parses_difference_and_for_loop() {
        let src = r#"
        w = 40;
        module hole(r) { cylinder(h=10, r=r, center=true); }
        difference() {
            cube([w, 20, 6]);
            for (x = [10 : 10 : 30]) {
                translate([x, 10, 3]) hole(2.2);
            }
        }
        "#;
        let stmts = parse(&tokenize(src).unwrap()).unwrap();
        assert_eq!(stmts.len(), 3);
    }

    #[test]
    fn parses_what_real_files_use() {
        for src in [
            "for (x = [0:2], y = [1, 2]) translate([x, y, 0]) cube(1);",
            "pts = [for (i = [0:3]) if (i != 1) [i, i ^ 2] else each [5, 6]];",
            "c = [for (i = 0; i < 4; i = i + 1) i];",
            "a = v.x + let(b = 2) b * 3;",
            "module m() cube(1); if (true) cube(1); else if (false) { sphere(1); } else m();",
            "*cube(1); %cube(2); #cube(3); !cube(4);",
            "function f(x) = assert(x > 0) x;",
            "for (i = [0:1]) { };",
        ] {
            parse(&tokenize(src).unwrap()).unwrap_or_else(|e| panic!("{src}: {e}"));
        }
    }

    #[test]
    fn refuses_endless_nesting() {
        let src = format!("a = {}1{};", "(".repeat(5000), ")".repeat(5000));
        assert!(parse(&tokenize(&src).unwrap()).unwrap_err().contains("nested"));
    }

    #[test]
    fn rejects_broken_syntax() {
        assert!(parse(&tokenize("difference() { cube(10; }").unwrap()).is_err());
    }
}
