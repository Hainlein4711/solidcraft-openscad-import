#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Number(f64),
    Str(String),
    UseInclude(String),
    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Semi,
    Colon,
    Question,
    Eq,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Bang,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    Hash,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
}

pub fn tokenize(src: &str) -> Result<Vec<Token>, String> {
    let bytes = src.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut tokens = Vec::new();

    while i < n {
        let b = bytes[i];
        if b == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comment
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
            i += 2;
            while i < n && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Block comment
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i + 1 < n {
                if bytes[i] == b'\n' {
                    line += 1;
                }
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err(format!("line {line}: unterminated block comment"));
            }
            continue;
        }
        // String literal
        if b == b'"' {
            i += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < n {
                let c = bytes[i];
                if c == b'\n' {
                    line += 1;
                }
                if c == b'\\' && i + 1 < n {
                    let next = bytes[i + 1];
                    match next {
                        b'n' => s.push('\n'),
                        b't' => s.push('\t'),
                        b'"' => s.push('"'),
                        b'\\' => s.push('\\'),
                        other => s.push(other as char),
                    }
                    i += 2;
                    continue;
                }
                if c == b'"' {
                    i += 1;
                    closed = true;
                    break;
                }
                s.push(c as char);
                i += 1;
            }
            if !closed {
                return Err(format!("line {line}: unterminated string literal"));
            }
            tokens.push(Token {
                kind: TokenKind::Str(s),
                line,
            });
            continue;
        }
        // Number literal
        if b.is_ascii_digit() || (b == b'.' && i + 1 < n && bytes[i + 1].is_ascii_digit()) {
            let start = i;
            while i < n && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            if i < n && (bytes[i] == b'e' || bytes[i] == b'E') {
                i += 1;
                if i < n && (bytes[i] == b'+' || bytes[i] == b'-') {
                    i += 1;
                }
                while i < n && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let num_str = &src[start..i];
            let val: f64 = num_str
                .parse()
                .map_err(|_| format!("line {line}: invalid number '{num_str}'"))?;
            tokens.push(Token {
                kind: TokenKind::Number(val),
                line,
            });
            continue;
        }
        // Identifier or use/include <...>
        if b.is_ascii_alphabetic() || b == b'_' || b == b'$' {
            let start = i;
            i += 1;
            while i < n && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let ident = src[start..i].to_string();
            if ident == "use" || ident == "include" {
                let mut j = i;
                while j < n && bytes[j].is_ascii_whitespace() {
                    if bytes[j] == b'\n' {
                        line += 1;
                    }
                    j += 1;
                }
                if j < n && bytes[j] == b'<' {
                    j += 1;
                    let pstart = j;
                    while j < n && bytes[j] != b'>' && bytes[j] != b'\n' {
                        j += 1;
                    }
                    if j < n && bytes[j] == b'>' {
                        let path = src[pstart..j].to_string();
                        i = j + 1;
                        tokens.push(Token {
                            kind: TokenKind::UseInclude(format!("{ident} <{path}>")),
                            line,
                        });
                        continue;
                    }
                }
            }
            tokens.push(Token {
                kind: TokenKind::Ident(ident),
                line,
            });
            continue;
        }
        // Two-char operators
        let two = if i + 1 < n { Some((b, bytes[i + 1])) } else { None };
        let matched2 = match two {
            Some((b'=', b'=')) => Some(TokenKind::EqEq),
            Some((b'!', b'=')) => Some(TokenKind::NotEq),
            Some((b'<', b'=')) => Some(TokenKind::Le),
            Some((b'>', b'=')) => Some(TokenKind::Ge),
            Some((b'&', b'&')) => Some(TokenKind::AndAnd),
            Some((b'|', b'|')) => Some(TokenKind::OrOr),
            _ => None,
        };
        if let Some(kind) = matched2 {
            tokens.push(Token { kind, line });
            i += 2;
            continue;
        }
        // Single-char punctuation/operators
        let kind = match b {
            b'(' => TokenKind::LParen,
            b')' => TokenKind::RParen,
            b'[' => TokenKind::LBracket,
            b']' => TokenKind::RBracket,
            b'{' => TokenKind::LBrace,
            b'}' => TokenKind::RBrace,
            b',' => TokenKind::Comma,
            b';' => TokenKind::Semi,
            b':' => TokenKind::Colon,
            b'?' => TokenKind::Question,
            b'=' => TokenKind::Eq,
            b'<' => TokenKind::Lt,
            b'>' => TokenKind::Gt,
            b'!' => TokenKind::Bang,
            b'+' => TokenKind::Plus,
            b'-' => TokenKind::Minus,
            b'*' => TokenKind::Star,
            b'/' => TokenKind::Slash,
            b'%' => TokenKind::Percent,
            b'^' => TokenKind::Caret,
            b'#' => TokenKind::Hash,
            other => {
                return Err(format!(
                    "line {line}: unexpected character '{}'",
                    other as char
                ));
            }
        };
        tokens.push(Token { kind, line });
        i += 1;
    }

    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_comments_numbers_and_use() {
        let src = r#"
        use <MCAD/boxes.scad>
        // comment
        $fn = 32;
        cube([10.5, 2e1, 5], center=true);
        "#;
        let toks = tokenize(src).expect("tokens");
        assert!(matches!(toks[0].kind, TokenKind::UseInclude(_)));
        assert!(toks.iter().any(|t| t.kind == TokenKind::Ident("$fn".into())));
        assert!(toks.iter().any(|t| t.kind == TokenKind::Number(20.0)));
    }

    #[test]
    fn rejects_unterminated_string() {
        assert!(tokenize("a = \"hello;").is_err());
    }
}
