use crate::lexer::{Token, TokenKind};

#[derive(Debug, Clone)]
pub enum Expr {
    Number(f64),
    Bool(bool),
    Str(String),
    Undef,
    Var(String),
    VecLit(Vec<Expr>),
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
    Call {
        name: String,
        args: Vec<Arg>,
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
        params: Vec<ParamDecl>,
        body: Vec<Stmt>,
    },
    FuncDef {
        name: String,
        params: Vec<ParamDecl>,
        expr: Expr,
    },
    Block(Vec<Stmt>),
    If {
        cond: Expr,
        then_branch: Box<Stmt>,
        else_branch: Option<Box<Stmt>>,
    },
    For {
        var: String,
        iter: Expr,
        body: Box<Stmt>,
    },
    Call {
        name: String,
        args: Vec<Arg>,
        children: Vec<Stmt>,
        modifier: Option<char>,
    },
    UseInclude(String),
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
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

    fn parse_stmt(&mut self) -> Result<Stmt, String> {
        while matches!(self.peek(), Some(TokenKind::Semi)) {
            self.pos += 1;
        }
        let Some(first) = self.peek().cloned() else {
            return Err(format!("line {}: unexpected end of input", self.line()));
        };

        if let TokenKind::UseInclude(text) = first {
            self.pos += 1;
            return Ok(Stmt::UseInclude(text));
        }

        if first == TokenKind::LBrace {
            return Ok(Stmt::Block(self.parse_block()?));
        }

        let modifier = match first {
            TokenKind::Star => {
                self.pos += 1;
                Some('*')
            }
            TokenKind::Bang => {
                self.pos += 1;
                Some('!')
            }
            TokenKind::Hash => {
                self.pos += 1;
                Some('#')
            }
            TokenKind::Percent => {
                self.pos += 1;
                Some('%')
            }
            _ => None,
        };

        if let Some(TokenKind::Ident(name)) = self.peek().cloned() {
            if modifier.is_none() && name == "module" {
                return self.parse_module_def();
            }
            if modifier.is_none() && name == "function" {
                return self.parse_func_def();
            }
            if modifier.is_none() && name == "if" {
                return self.parse_if();
            }
            if modifier.is_none() && name == "for" {
                return self.parse_for();
            }
            if modifier.is_none() && self.peek_at(1) == Some(&TokenKind::Eq) {
                self.pos += 2;
                let value = self.parse_expr()?;
                self.expect(&TokenKind::Semi)?;
                return Ok(Stmt::Assign { name, value });
            }
            if self.peek_at(1) == Some(&TokenKind::LParen) {
                self.pos += 1;
                let args = self.parse_arg_list()?;
                let children = match self.peek() {
                    Some(TokenKind::Semi) => {
                        self.pos += 1;
                        Vec::new()
                    }
                    Some(TokenKind::LBrace) => self.parse_block()?,
                    Some(_) => vec![self.parse_stmt()?],
                    None => Vec::new(),
                };
                return Ok(Stmt::Call {
                    name,
                    args,
                    children,
                    modifier,
                });
            }
        }

        Err(format!(
            "line {}: unexpected token {:?} in statement",
            self.line(),
            self.peek()
        ))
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

    fn parse_module_def(&mut self) -> Result<Stmt, String> {
        self.pos += 1; // module
        let Some(Token {
            kind: TokenKind::Ident(name),
            ..
        }) = self.bump()
        else {
            return Err(format!("line {}: expected module name", self.line()));
        };
        let params = self.parse_param_list()?;
        let body = if self.peek() == Some(&TokenKind::LBrace) {
            self.parse_block()?
        } else {
            vec![self.parse_stmt()?]
        };
        Ok(Stmt::ModuleDef { name, params, body })
    }

    fn parse_func_def(&mut self) -> Result<Stmt, String> {
        self.pos += 1; // function
        let Some(Token {
            kind: TokenKind::Ident(name),
            ..
        }) = self.bump()
        else {
            return Err(format!("line {}: expected function name", self.line()));
        };
        let params = self.parse_param_list()?;
        self.expect(&TokenKind::Eq)?;
        let expr = self.parse_expr()?;
        self.expect(&TokenKind::Semi)?;
        Ok(Stmt::FuncDef { name, params, expr })
    }

    fn parse_if(&mut self) -> Result<Stmt, String> {
        self.pos += 1; // if
        self.expect(&TokenKind::LParen)?;
        let cond = self.parse_expr()?;
        self.expect(&TokenKind::RParen)?;
        let then_branch = Box::new(self.parse_stmt()?);
        let else_branch = if matches!(self.peek(), Some(TokenKind::Ident(s)) if s == "else") {
            self.pos += 1;
            Some(Box::new(self.parse_stmt()?))
        } else {
            None
        };
        Ok(Stmt::If {
            cond,
            then_branch,
            else_branch,
        })
    }

    fn parse_for(&mut self) -> Result<Stmt, String> {
        self.pos += 1; // for
        self.expect(&TokenKind::LParen)?;
        let Some(Token {
            kind: TokenKind::Ident(var),
            ..
        }) = self.bump()
        else {
            return Err(format!("line {}: expected loop variable in for()", self.line()));
        };
        self.expect(&TokenKind::Eq)?;
        let iter = self.parse_expr()?;
        self.expect(&TokenKind::RParen)?;
        let body = Box::new(self.parse_stmt()?);
        Ok(Stmt::For { var, iter, body })
    }

    fn parse_arg_list(&mut self) -> Result<Vec<Arg>, String> {
        self.expect(&TokenKind::LParen)?;
        let mut args = Vec::new();
        while let Some(k) = self.peek() {
            if *k == TokenKind::RParen {
                self.pos += 1;
                return Ok(args);
            }
            let arg = if matches!(self.peek(), Some(TokenKind::Ident(_)))
                && self.peek_at(1) == Some(&TokenKind::Eq)
            {
                let Some(Token {
                    kind: TokenKind::Ident(name),
                    ..
                }) = self.bump()
                else {
                    unreachable!();
                };
                self.pos += 1; // =
                Arg {
                    name: Some(name),
                    value: self.parse_expr()?,
                }
            } else {
                Arg {
                    name: None,
                    value: self.parse_expr()?,
                }
            };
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

    fn parse_expr(&mut self) -> Result<Expr, String> {
        self.parse_ternary()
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
        while self.peek() == Some(&TokenKind::LBracket) {
            self.pos += 1;
            let idx = self.parse_expr()?;
            self.expect(&TokenKind::RBracket)?;
            expr = Expr::Index {
                target: Box::new(expr),
                idx: Box::new(idx),
            };
        }
        Ok(expr)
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
                    Ok(Expr::Call { name: id, args })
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
                let first = self.parse_expr()?;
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
                let mut items = vec![first];
                while self.peek() == Some(&TokenKind::Comma) {
                    self.pos += 1;
                    if self.peek() == Some(&TokenKind::RBracket) {
                        break;
                    }
                    items.push(self.parse_expr()?);
                }
                self.expect(&TokenKind::RBracket)?;
                Ok(Expr::VecLit(items))
            }
            other => Err(format!(
                "line {}: unexpected token {other:?} in expression",
                tok.line
            )),
        }
    }
}

pub fn parse(tokens: &[Token]) -> Result<Vec<Stmt>, String> {
    let mut p = Parser { tokens, pos: 0 };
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
    fn rejects_broken_syntax() {
        assert!(parse(&tokenize("difference() { cube(10; }").unwrap()).is_err());
    }
}
