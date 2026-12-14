//! A small PHP template renderer for the live view.
//!
//! WebCraft has no PHP server to call, so the live view runs the template in
//! process. The engine covers the parts of PHP that page templates normally
//! use: mixed HTML/PHP blocks, variables, strings with interpolation, arrays,
//! `echo`, `if`/`elseif`/`else`, `foreach`, `for`, `while`, `switch`,
//! user functions, includes, and a set of the usual string, array, number and
//! date helpers.
//!
//! It is deliberately forgiving: an unsupported call or a block it cannot
//! read becomes a short notice instead of a crash, and the rest of the page
//! keeps rendering. Database calls, object methods and network requests are
//! outside the preview and are reported as such.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Upper bound on evaluated statements per page, so a runaway template cannot
/// freeze the editor.
const MAX_STEPS: u64 = 4_000_000;
/// Upper bound on one loop's iterations.
const MAX_LOOP: usize = 100_000;
/// Upper bound on nested includes.
const MAX_INCLUDE_DEPTH: u32 = 12;
/// Upper bound on user function recursion.
const MAX_CALL_DEPTH: u32 = 48;

pub struct RenderedPage {
    pub html: String,
    /// Problems worth telling the person about. Empty when everything ran.
    pub notices: Vec<String>,
}

pub fn is_php_page(path: &Path) -> bool {
    matches!(
        path.extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
            .as_str(),
        "php" | "php3" | "php4" | "php5" | "phtml"
    )
}

/// True when the text has a PHP open tag, so a `.html` file with embedded PHP
/// still goes through the renderer.
pub fn contains_php(source: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    let mut from = 0usize;
    while let Some(p) = lower[from..].find("<?") {
        let at = from + p + 2;
        let rest = &lower[at..];
        if rest.starts_with("php") || rest.starts_with('=') {
            return true;
        }
        from = at;
    }
    false
}

// ---------------------------------------------------------------------------
// Values
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    /// Ordered map. PHP preserves insertion order, and templates rely on it.
    Arr(Vec<(Value, Value)>),
}

impl Value {
    fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(b) => *b,
            Value::Int(i) => *i != 0,
            Value::Float(f) => *f != 0.0,
            Value::Str(s) => !s.is_empty() && s != "0",
            Value::Arr(a) => !a.is_empty(),
        }
    }

    fn num(&self) -> f64 {
        match self {
            Value::Null => 0.0,
            Value::Bool(b) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            Value::Int(i) => *i as f64,
            Value::Float(f) => *f,
            Value::Str(s) => s.trim().parse::<f64>().unwrap_or(0.0),
            Value::Arr(a) => a.len() as f64,
        }
    }

    fn int(&self) -> i64 {
        match self {
            Value::Int(i) => *i,
            _ => self.num() as i64,
        }
    }

    fn text(&self) -> String {
        match self {
            Value::Null => String::new(),
            Value::Bool(b) => {
                if *b {
                    "1".into()
                } else {
                    String::new()
                }
            }
            Value::Int(i) => i.to_string(),
            Value::Float(f) => float_text(*f),
            Value::Str(s) => s.clone(),
            Value::Arr(_) => "Array".into(),
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Value::Null => "NULL",
            Value::Bool(_) => "boolean",
            Value::Int(_) => "integer",
            Value::Float(_) => "double",
            Value::Str(_) => "string",
            Value::Arr(_) => "array",
        }
    }
}

fn float_text(f: f64) -> String {
    if !f.is_finite() {
        return "0".into();
    }
    if f.fract() == 0.0 && f.abs() < 1e15 {
        return format!("{}", f as i64);
    }
    let mut s = format!("{}", f);
    if s.contains('e') {
        s = format!("{:.14}", f);
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

fn value_key(k: &Value) -> String {
    match k {
        Value::Int(i) => format!("#{}", i),
        Value::Float(f) => format!("#{}", *f as i64),
        Value::Bool(b) => format!("#{}", if *b { 1 } else { 0 }),
        Value::Str(s) => s.clone(),
        Value::Null => String::new(),
        Value::Arr(_) => "Array".into(),
    }
}

fn arr_get(arr: &[(Value, Value)], key: &Value) -> Value {
    let needle = value_key(key);
    arr.iter()
        .find(|(k, _)| value_key(k) == needle)
        .map(|(_, v)| v.clone())
        .unwrap_or(Value::Null)
}

fn arr_has(arr: &[(Value, Value)], key: &Value) -> bool {
    let needle = value_key(key);
    arr.iter().any(|(k, _)| value_key(k) == needle)
}

/// Set a key in an array, appending when `key` is None. Integer keys that
/// already exist are replaced, keeping the original position.
fn arr_set(arr: &mut Vec<(Value, Value)>, key: Option<Value>, val: Value) {
    if let Some(k) = key {
        let needle = value_key(&k);
        if let Some(slot) = arr.iter_mut().find(|(ek, _)| value_key(ek) == needle) {
            slot.1 = val;
            return;
        }
        arr.push((k, val));
    } else {
        let next = arr
            .iter()
            .filter_map(|(k, _)| match k {
                Value::Int(i) if *i >= 0 => Some(*i + 1),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        arr.push((Value::Int(next), val));
    }
}

fn loose_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Null, _) | (_, Value::Null) => false,
        (Value::Bool(_), _) | (_, Value::Bool(_)) => a.truthy() == b.truthy(),
        (Value::Arr(x), Value::Arr(y)) => x == y,
        (Value::Arr(_), _) | (_, Value::Arr(_)) => false,
        (Value::Str(x), Value::Str(y)) => {
            if let (Ok(nx), Ok(ny)) = (x.trim().parse::<f64>(), y.trim().parse::<f64>()) {
                nx == ny
            } else {
                x == y
            }
        }
        _ => a.num() == b.num(),
    }
}

// ---------------------------------------------------------------------------
// Lexer: mixed HTML, PHP blocks and tokens
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Text(String),
    Var(String),
    Ident(String),
    Int(i64),
    Float(f64),
    /// Text inside quotes. `true` when the string was double-quoted and may
    /// interpolate variables.
    Str(String, bool),
    Op(String),
    Eof,
}

struct Lexer<'a> {
    src: &'a str,
    bytes: &'a [u8],
    i: usize,
    out: Vec<Token>,
}

fn lex(src: &str) -> Vec<Token> {
    let mut lx = Lexer {
        src,
        bytes: src.as_bytes(),
        i: 0,
        out: Vec::new(),
    };
    let mut text_start = 0usize;
    while lx.i + 1 < lx.bytes.len() {
        if lx.bytes[lx.i] == b'<' && lx.bytes[lx.i + 1] == b'?' {
            let after = &src[lx.i + 2..];
            let lower: String = after
                .chars()
                .take(4)
                .collect::<String>()
                .to_ascii_lowercase();
            // An XML declaration is not PHP.
            if lower.starts_with("xml") {
                lx.i += 2;
                continue;
            }
            if lx.i > text_start {
                lx.out.push(Token::Text(src[text_start..lx.i].to_string()));
            }
            lx.i += 2;
            let rest = &src[lx.i..];
            if rest.len() >= 3 && rest[..3].eq_ignore_ascii_case("php") {
                lx.i += 3;
            } else if rest.starts_with('=') {
                lx.i += 1;
                lx.out.push(Token::Ident("echo".into()));
            }
            lx.lex_php();
            text_start = lx.i;
        } else {
            lx.i += 1;
        }
    }
    if text_start < src.len() {
        lx.out.push(Token::Text(src[text_start..].to_string()));
    }
    lx.out.push(Token::Eof);
    lx.out
}

impl<'a> Lexer<'a> {
    fn lex_php(&mut self) {
        while self.i < self.bytes.len() {
            let b = self.bytes[self.i];
            // Closing tag.
            if b == b'?' && self.i + 1 < self.bytes.len() && self.bytes[self.i + 1] == b'>' {
                self.i += 2;
                self.out.push(Token::Op(";".into()));
                return;
            }
            if b.is_ascii_whitespace() {
                self.i += 1;
                continue;
            }
            // Comments.
            if b == b'/' && self.i + 1 < self.bytes.len() {
                let n = self.bytes[self.i + 1];
                if n == b'/' {
                    while self.i < self.bytes.len() && self.bytes[self.i] != b'\n' {
                        self.i += 1;
                    }
                    continue;
                }
                if n == b'*' {
                    self.i += 2;
                    while self.i + 1 < self.bytes.len()
                        && !(self.bytes[self.i] == b'*' && self.bytes[self.i + 1] == b'/')
                    {
                        self.i += 1;
                    }
                    self.i = (self.i + 2).min(self.bytes.len());
                    continue;
                }
            }
            if b == b'#' {
                while self.i < self.bytes.len() && self.bytes[self.i] != b'\n' {
                    self.i += 1;
                }
                continue;
            }
            if b == b'$' {
                self.i += 1;
                let start = self.i;
                while self.i < self.bytes.len()
                    && (self.bytes[self.i].is_ascii_alphanumeric() || self.bytes[self.i] == b'_')
                {
                    self.i += 1;
                }
                let name = self.src[start..self.i].to_string();
                self.out.push(Token::Var(name));
                continue;
            }
            if b == b'\'' || b == b'"' {
                self.lex_string(b);
                continue;
            }
            if b.is_ascii_digit() {
                self.lex_number();
                continue;
            }
            if b.is_ascii_alphabetic() || b == b'_' || b == b'\\' {
                let start = self.i;
                while self.i < self.bytes.len()
                    && (self.bytes[self.i].is_ascii_alphanumeric()
                        || self.bytes[self.i] == b'_'
                        || self.bytes[self.i] == b'\\')
                {
                    self.i += 1;
                }
                self.out
                    .push(Token::Ident(self.src[start..self.i].to_string()));
                continue;
            }
            if let Some(op) = self.lex_op() {
                self.out.push(Token::Op(op));
                continue;
            }
            // Unknown byte: skip so one odd character cannot stop the page.
            let ch = self.src[self.i..].chars().next().unwrap_or('?');
            self.i += ch.len_utf8();
        }
    }

    fn lex_string(&mut self, quote: u8) {
        self.i += 1;
        let mut val = String::new();
        while self.i < self.bytes.len() {
            let b = self.bytes[self.i];
            if b == quote {
                self.i += 1;
                break;
            }
            if b == b'\\' && self.i + 1 < self.bytes.len() {
                let n = self.bytes[self.i + 1];
                if quote == b'\'' {
                    // Single quotes only know \\ and \'.
                    if n == b'\'' || n == b'\\' {
                        val.push(n as char);
                    } else {
                        val.push('\\');
                        val.push(n as char);
                    }
                } else {
                    match n {
                        b'n' => val.push('\n'),
                        b't' => val.push('\t'),
                        b'r' => val.push('\r'),
                        b'0' => val.push('\0'),
                        b'"' => val.push('"'),
                        b'\\' => val.push('\\'),
                        // A literal dollar must not interpolate; sentinel keeps
                        // it out of the scanner's way.
                        b'$' => val.push('\u{1}'),
                        other => {
                            val.push('\\');
                            val.push(other as char);
                        }
                    }
                }
                self.i += 2;
                continue;
            }
            let ch = self.src[self.i..].chars().next().unwrap_or('?');
            val.push(ch);
            self.i += ch.len_utf8();
        }
        self.out.push(Token::Str(val, quote == b'"'));
    }

    fn lex_number(&mut self) {
        let start = self.i;
        if self.bytes[self.i] == b'0'
            && self.i + 1 < self.bytes.len()
            && (self.bytes[self.i + 1] == b'x' || self.bytes[self.i + 1] == b'X')
        {
            self.i += 2;
            let hs = self.i;
            while self.i < self.bytes.len() && self.bytes[self.i].is_ascii_hexdigit() {
                self.i += 1;
            }
            let v = i64::from_str_radix(&self.src[hs..self.i], 16).unwrap_or(0);
            self.out.push(Token::Int(v));
            return;
        }
        let mut float = false;
        while self.i < self.bytes.len() && self.bytes[self.i].is_ascii_digit() {
            self.i += 1;
        }
        if self.i < self.bytes.len()
            && self.bytes[self.i] == b'.'
            && self.i + 1 < self.bytes.len()
            && self.bytes[self.i + 1].is_ascii_digit()
        {
            float = true;
            self.i += 1;
            while self.i < self.bytes.len() && self.bytes[self.i].is_ascii_digit() {
                self.i += 1;
            }
        }
        if self.i < self.bytes.len() && (self.bytes[self.i] == b'e' || self.bytes[self.i] == b'E') {
            let save = self.i;
            self.i += 1;
            if self.i < self.bytes.len()
                && (self.bytes[self.i] == b'+' || self.bytes[self.i] == b'-')
            {
                self.i += 1;
            }
            let ds = self.i;
            while self.i < self.bytes.len() && self.bytes[self.i].is_ascii_digit() {
                self.i += 1;
            }
            if self.i == ds {
                self.i = save;
            } else {
                float = true;
            }
        }
        let text = &self.src[start..self.i];
        if float {
            self.out
                .push(Token::Float(text.parse::<f64>().unwrap_or(0.0)));
        } else {
            self.out.push(Token::Int(text.parse::<i64>().unwrap_or(0)));
        }
    }

    fn lex_op(&mut self) -> Option<String> {
        const OPS: &[&str] = &[
            "<=>", "===", "!==", "**=", "??=", "...", "->", "=>", "::", "&&", "||", "??", "==",
            "!=", "<>", "<=", ">=", "+=", "-=", "*=", "/=", "%=", ".=", "++", "--", "**", "?:",
            "+", "-", "*", "/", "%", ".", "=", "<", ">", "!", "?", ":", ";", ",", "(", ")", "[",
            "]", "{", "}", "&", "|", "^", "~", "@",
        ];
        let rest = &self.src[self.i..];
        for op in OPS {
            if rest.starts_with(op) {
                self.i += op.len();
                return Some((*op).to_string());
            }
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Syntax tree
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Expr {
    Val(Value),
    Var(String),
    Name(String),
    Arr(Vec<(Option<Expr>, Expr)>),
    Unary(String, Box<Expr>),
    Bin(String, Box<Expr>, Box<Expr>),
    Ternary(Box<Expr>, Box<Expr>, Box<Expr>),
    /// `$x`, `$a['k'] = ...`; the string is "=", "+=", ".=", …
    Assign(Box<Expr>, String, Box<Expr>),
    Index(Box<Expr>, Option<Box<Expr>>),
    Call(Box<Expr>, Vec<Expr>),
    Isset(Vec<Expr>),
    Empty(Box<Expr>),
    IncDec(Box<Expr>, i32, bool),
    Cast(String, Box<Expr>),
    ExitParen(Vec<Expr>),
    Unsupported(String),
}

#[derive(Clone, Debug)]
enum Node {
    Noop,
    Block(Vec<Node>),
    Text(String),
    Echo(Vec<Expr>),
    Expr(Expr),
    If(Vec<(Expr, Vec<Node>)>, Option<Vec<Node>>),
    Foreach {
        subject: Expr,
        key: Option<String>,
        value: String,
        body: Vec<Node>,
    },
    For {
        init: Vec<Expr>,
        cond: Vec<Expr>,
        step: Vec<Expr>,
        body: Vec<Node>,
    },
    While {
        cond: Expr,
        body: Vec<Node>,
    },
    DoWhile {
        body: Vec<Node>,
        cond: Expr,
    },
    Switch {
        subject: Expr,
        cases: Vec<(Option<Expr>, Vec<Node>)>,
    },
    Function {
        name: String,
        params: Vec<(String, Option<Expr>)>,
        body: Vec<Node>,
    },
    Return(Option<Expr>),
    Break(u32),
    Continue(u32),
    Include {
        expr: Expr,
        once: bool,
        required: bool,
    },
    Global(Vec<String>),
    Unset(Vec<Expr>),
    Static,
}

#[derive(Clone, Debug)]
struct Function {
    params: Vec<(String, Option<Expr>)>,
    body: Vec<Node>,
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

fn kw(tok: &Token, word: &str) -> bool {
    matches!(tok, Token::Ident(s) if s.eq_ignore_ascii_case(word))
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    err: Option<String>,
}

fn parse_program(toks: Vec<Token>) -> (Vec<Node>, Option<String>) {
    let mut p = Parser {
        toks,
        pos: 0,
        err: None,
    };
    let mut nodes = Vec::new();
    while !p.eof() {
        let before = p.pos;
        let node = p.statement();
        nodes.push(node);
        if p.pos == before {
            p.pos += 1;
        }
    }
    (nodes, p.err)
}

impl Parser {
    fn peek(&self) -> &Token {
        self.toks.get(self.pos).unwrap_or(&Token::Eof)
    }

    fn peek_at(&self, n: usize) -> &Token {
        self.toks.get(self.pos + n).unwrap_or(&Token::Eof)
    }

    fn eof(&self) -> bool {
        matches!(self.peek(), Token::Eof)
    }

    fn bump(&mut self) -> Token {
        let t = self.peek().clone();
        if !matches!(t, Token::Eof) {
            self.pos += 1;
        }
        t
    }

    fn note(&mut self, msg: impl Into<String>) {
        if self.err.is_none() {
            self.err = Some(msg.into());
        }
    }

    fn is_op(&self, op: &str) -> bool {
        matches!(self.peek(), Token::Op(s) if s == op)
    }

    fn is_kw(&self, word: &str) -> bool {
        kw(self.peek(), word)
    }

    fn eat_op(&mut self, op: &str) -> bool {
        if self.is_op(op) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn eat_kw(&mut self, word: &str) -> bool {
        if self.is_kw(word) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect_op(&mut self, op: &str) -> bool {
        if self.eat_op(op) {
            true
        } else {
            self.note(format!("expected '{}'", op));
            false
        }
    }

    fn expect_kw(&mut self, word: &str) -> bool {
        if self.eat_kw(word) {
            true
        } else {
            self.note(format!("expected '{}'", word));
            false
        }
    }

    fn stop(&self, stops: &[&str]) -> bool {
        for s in stops {
            if *s == "}" {
                if self.is_op("}") {
                    return true;
                }
            } else if self.is_kw(s) {
                return true;
            }
        }
        false
    }

    fn until(&mut self, stops: &[&str]) -> Vec<Node> {
        let mut out = Vec::new();
        while !self.eof() && !self.stop(stops) {
            let before = self.pos;
            out.push(self.statement());
            if self.pos == before {
                self.pos += 1;
            }
        }
        out
    }

    fn body(&mut self) -> Vec<Node> {
        if self.eat_op("{") {
            let nodes = self.until(&["}"]);
            self.expect_op("}");
            nodes
        } else {
            vec![self.statement()]
        }
    }

    fn paren_expr(&mut self) -> Expr {
        self.expect_op("(");
        let e = self.expr();
        self.expect_op(")");
        e
    }

    fn semi(&mut self) {
        let _ = self.eat_op(";");
    }

    fn statement(&mut self) -> Node {
        if let Token::Text(t) = self.peek().clone() {
            self.pos += 1;
            return Node::Text(t);
        }
        if self.eat_op(";") {
            return Node::Noop;
        }
        if self.eat_op("{") {
            let nodes = self.until(&["}"]);
            self.expect_op("}");
            return Node::Block(nodes);
        }
        if self.is_kw("if") {
            return self.if_statement();
        }
        if self.is_kw("foreach") {
            return self.foreach_statement();
        }
        if self.is_kw("for") {
            return self.for_statement();
        }
        if self.is_kw("while") {
            return self.while_statement();
        }
        if self.is_kw("do") {
            return self.do_statement();
        }
        if self.is_kw("switch") {
            return self.switch_statement();
        }
        if self.is_kw("function")
            && matches!(self.peek_at(1), Token::Ident(_))
            && matches!(self.peek_at(2), Token::Op(o) if o == "(")
        {
            return self.function_statement();
        }
        if self.is_kw("echo") {
            self.pos += 1;
            let mut list = Vec::new();
            loop {
                list.push(self.expr());
                if !self.eat_op(",") {
                    break;
                }
            }
            self.semi();
            return Node::Echo(list);
        }
        if self.is_kw("print") {
            self.pos += 1;
            let e = self.expr();
            self.semi();
            return Node::Echo(vec![e]);
        }
        if self.is_kw("return") {
            self.pos += 1;
            if self.is_op(";") {
                self.semi();
                return Node::Return(None);
            }
            let e = self.expr();
            self.semi();
            return Node::Return(Some(e));
        }
        if self.is_kw("break") || self.is_kw("continue") {
            let is_break = self.is_kw("break");
            self.pos += 1;
            let mut level = 1u32;
            if let Token::Int(n) = self.peek().clone() {
                self.pos += 1;
                level = n.max(1) as u32;
            }
            self.semi();
            return if is_break {
                Node::Break(level)
            } else {
                Node::Continue(level)
            };
        }
        if self.is_kw("include")
            || self.is_kw("include_once")
            || self.is_kw("require")
            || self.is_kw("require_once")
        {
            let once = self.is_kw("include_once") || self.is_kw("require_once");
            let required = self.is_kw("require") || self.is_kw("require_once");
            self.pos += 1;
            let e = if self.eat_op("(") {
                let e = self.expr();
                self.expect_op(")");
                e
            } else {
                self.expr()
            };
            self.semi();
            return Node::Include {
                expr: e,
                once,
                required,
            };
        }
        if self.is_kw("global") {
            self.pos += 1;
            let mut names = Vec::new();
            while let Token::Var(n) = self.peek().clone() {
                names.push(n);
                self.pos += 1;
                if !self.eat_op(",") {
                    break;
                }
            }
            self.semi();
            return Node::Global(names);
        }
        if self.is_kw("unset") {
            self.pos += 1;
            let mut list = Vec::new();
            if self.eat_op("(") {
                while !self.eof() && !self.is_op(")") {
                    list.push(self.expr());
                    if !self.eat_op(",") {
                        break;
                    }
                }
                self.expect_op(")");
            }
            self.semi();
            return Node::Unset(list);
        }
        if self.is_kw("static") {
            self.pos += 1;
            return Node::Static;
        }
        // A stray closing keyword at this level belongs to an outer block that
        // the caller did not stop for; swallow it instead of looping forever.
        if self.is_kw("endif")
            || self.is_kw("elseif")
            || self.is_kw("else")
            || self.is_kw("endforeach")
            || self.is_kw("endfor")
            || self.is_kw("endwhile")
            || self.is_kw("endswitch")
        {
            let word = match self.peek() {
                Token::Ident(s) => s.clone(),
                _ => String::new(),
            };
            self.pos += 1;
            self.semi();
            self.note(format!("unexpected '{}'", word));
            return Node::Noop;
        }
        let e = self.expr();
        self.semi();
        Node::Expr(e)
    }

    fn if_statement(&mut self) -> Node {
        self.pos += 1;
        let cond = self.paren_expr();
        let mut branches = Vec::new();
        let mut otherwise = None;
        if self.eat_op(":") {
            branches.push((cond, self.until(&["elseif", "else", "endif"])));
            while self.eat_kw("elseif") || self.eat_kw("else if") {
                let c = self.paren_expr();
                let _ = self.eat_op(":");
                branches.push((c, self.until(&["elseif", "else", "endif"])));
            }
            if self.eat_kw("else") {
                let _ = self.eat_op(":");
                otherwise = Some(self.until(&["endif"]));
            }
            self.expect_kw("endif");
            self.semi();
        } else {
            branches.push((cond, self.body()));
            loop {
                if self.eat_kw("elseif") {
                    let c = self.paren_expr();
                    branches.push((c, self.body()));
                } else if self.is_kw("else") {
                    self.pos += 1;
                    if self.eat_kw("if") {
                        let c = self.paren_expr();
                        branches.push((c, self.body()));
                    } else {
                        otherwise = Some(self.body());
                        break;
                    }
                } else {
                    break;
                }
            }
        }
        Node::If(branches, otherwise)
    }

    fn foreach_statement(&mut self) -> Node {
        self.pos += 1;
        self.expect_op("(");
        let subject = self.expr();
        self.expect_kw("as");
        let _ = self.eat_op("&");
        let first = match self.bump() {
            Token::Var(n) => n,
            _ => {
                self.note("foreach needs a variable");
                "item".into()
            }
        };
        let (key, value) = if self.eat_op("=>") {
            let _ = self.eat_op("&");
            let second = match self.bump() {
                Token::Var(n) => n,
                _ => "item".into(),
            };
            (Some(first), second)
        } else {
            (None, first)
        };
        self.expect_op(")");
        let body = if self.eat_op(":") {
            let b = self.until(&["endforeach"]);
            self.expect_kw("endforeach");
            self.semi();
            b
        } else {
            self.body()
        };
        Node::Foreach {
            subject,
            key,
            value,
            body,
        }
    }

    fn expr_list(&mut self) -> Vec<Expr> {
        let mut out = Vec::new();
        while !self.eof() && !self.is_op(";") && !self.is_op(")") {
            out.push(self.expr());
            if !self.eat_op(",") {
                break;
            }
        }
        out
    }

    fn for_statement(&mut self) -> Node {
        self.pos += 1;
        self.expect_op("(");
        let init = self.expr_list();
        self.expect_op(";");
        let cond = self.expr_list();
        self.expect_op(";");
        let step = self.expr_list();
        self.expect_op(")");
        let body = if self.eat_op(":") {
            let b = self.until(&["endfor"]);
            self.expect_kw("endfor");
            self.semi();
            b
        } else {
            self.body()
        };
        Node::For {
            init,
            cond,
            step,
            body,
        }
    }

    fn while_statement(&mut self) -> Node {
        self.pos += 1;
        let cond = self.paren_expr();
        let body = if self.eat_op(":") {
            let b = self.until(&["endwhile"]);
            self.expect_kw("endwhile");
            self.semi();
            b
        } else {
            self.body()
        };
        Node::While { cond, body }
    }

    fn do_statement(&mut self) -> Node {
        self.pos += 1;
        let body = self.body();
        self.expect_kw("while");
        let cond = self.paren_expr();
        self.semi();
        Node::DoWhile { body, cond }
    }

    fn switch_statement(&mut self) -> Node {
        self.pos += 1;
        let subject = self.paren_expr();
        let alt = self.eat_op(":");
        if !alt {
            self.expect_op("{");
        }
        let mut cases: Vec<(Option<Expr>, Vec<Node>)> = Vec::new();
        loop {
            if self.eof() {
                break;
            }
            if !alt && self.eat_op("}") {
                break;
            }
            if alt && self.eat_kw("endswitch") {
                self.semi();
                break;
            }
            if self.eat_kw("case") {
                let label = self.expr();
                let _ = self.eat_op(":");
                let body = self.until(&["case", "default", "endswitch", "}"]);
                cases.push((Some(label), body));
            } else if self.eat_kw("default") {
                let _ = self.eat_op(":");
                let body = self.until(&["case", "default", "endswitch", "}"]);
                cases.push((None, body));
            } else {
                // Stray token before the first case.
                self.pos += 1;
            }
        }
        Node::Switch { subject, cases }
    }

    fn function_statement(&mut self) -> Node {
        self.pos += 1;
        let name = match self.bump() {
            Token::Ident(n) => n,
            _ => "anonymous".into(),
        };
        let mut params = Vec::new();
        self.expect_op("(");
        while !self.eof() && !self.is_op(")") {
            let _ = self.eat_op("&");
            let _ = self.eat_op("...");
            match self.bump() {
                Token::Var(p) => {
                    let default = if self.eat_op("=") {
                        Some(self.expr())
                    } else {
                        None
                    };
                    params.push((p, default));
                }
                Token::Op(o) if o == "," => {}
                _ => {}
            }
            let _ = self.eat_op(",");
        }
        self.expect_op(")");
        if self.eat_op(":") {
            // Return type declaration.
            while !self.eof() && !self.is_op("{") && !self.is_op(";") {
                self.pos += 1;
            }
        }
        let body = if self.eat_op("{") {
            let b = self.until(&["}"]);
            self.expect_op("}");
            b
        } else {
            self.semi();
            Vec::new()
        };
        Node::Function { name, params, body }
    }

    // ---- expressions

    fn expr(&mut self) -> Expr {
        self.assignment()
    }

    fn assignment(&mut self) -> Expr {
        let left = self.ternary();
        let op = match self.peek() {
            Token::Op(o)
                if matches!(
                    o.as_str(),
                    "=" | "+=" | "-=" | "*=" | "/=" | "%=" | ".=" | "??="
                ) =>
            {
                o.clone()
            }
            _ => return left,
        };
        self.pos += 1;
        let right = self.assignment();
        Expr::Assign(Box::new(left), op, Box::new(right))
    }

    fn ternary(&mut self) -> Expr {
        let cond = self.coalesce();
        if self.eat_op("?") {
            if self.eat_op(":") {
                let alt = self.assignment();
                return Expr::Ternary(Box::new(cond.clone()), Box::new(cond), Box::new(alt));
            }
            let then = self.assignment();
            self.expect_op(":");
            let alt = self.assignment();
            return Expr::Ternary(Box::new(cond), Box::new(then), Box::new(alt));
        }
        cond
    }

    fn coalesce(&mut self) -> Expr {
        let mut left = self.or_expr();
        while self.eat_op("??") {
            let right = self.or_expr();
            left = Expr::Bin("??".into(), Box::new(left), Box::new(right));
        }
        left
    }

    fn or_expr(&mut self) -> Expr {
        let mut left = self.and_expr();
        while self.eat_op("||") || self.eat_kw("or") {
            let right = self.and_expr();
            left = Expr::Bin("||".into(), Box::new(left), Box::new(right));
        }
        left
    }

    fn and_expr(&mut self) -> Expr {
        let mut left = self.bitor();
        while self.eat_op("&&") || self.eat_kw("and") {
            let right = self.bitor();
            left = Expr::Bin("&&".into(), Box::new(left), Box::new(right));
        }
        left
    }

    fn bitor(&mut self) -> Expr {
        let mut left = self.bitand();
        while self.eat_op("|") {
            let right = self.bitand();
            left = Expr::Bin("|".into(), Box::new(left), Box::new(right));
        }
        left
    }

    fn bitand(&mut self) -> Expr {
        let mut left = self.equality();
        while self.eat_op("&") {
            let right = self.equality();
            left = Expr::Bin("&".into(), Box::new(left), Box::new(right));
        }
        left
    }

    fn equality(&mut self) -> Expr {
        let mut left = self.comparison();
        loop {
            let op = match self.peek() {
                Token::Op(o)
                    if matches!(o.as_str(), "==" | "!=" | "===" | "!==" | "<>" | "<=>") =>
                {
                    o.clone()
                }
                _ => break,
            };
            self.pos += 1;
            let right = self.comparison();
            left = Expr::Bin(op, Box::new(left), Box::new(right));
        }
        left
    }

    fn comparison(&mut self) -> Expr {
        let mut left = self.concat();
        loop {
            let op = match self.peek() {
                Token::Op(o) if matches!(o.as_str(), "<" | ">" | "<=" | ">=") => o.clone(),
                _ => break,
            };
            self.pos += 1;
            let right = self.concat();
            left = Expr::Bin(op, Box::new(left), Box::new(right));
        }
        left
    }

    fn concat(&mut self) -> Expr {
        let mut left = self.additive();
        while self.eat_op(".") {
            let right = self.additive();
            left = Expr::Bin(".".into(), Box::new(left), Box::new(right));
        }
        left
    }

    fn additive(&mut self) -> Expr {
        let mut left = self.multiplicative();
        loop {
            let op = match self.peek() {
                Token::Op(o) if o == "+" || o == "-" => o.clone(),
                _ => break,
            };
            self.pos += 1;
            let right = self.multiplicative();
            left = Expr::Bin(op, Box::new(left), Box::new(right));
        }
        left
    }

    fn multiplicative(&mut self) -> Expr {
        let mut left = self.unary();
        loop {
            let op = match self.peek() {
                Token::Op(o) if matches!(o.as_str(), "*" | "/" | "%" | "**") => o.clone(),
                _ => break,
            };
            self.pos += 1;
            let right = self.unary();
            left = Expr::Bin(op, Box::new(left), Box::new(right));
        }
        left
    }

    fn unary(&mut self) -> Expr {
        if let Token::Op(o) = self.peek().clone() {
            match o.as_str() {
                "!" | "~" | "@" | "-" | "+" => {
                    self.pos += 1;
                    return Expr::Unary(o, Box::new(self.unary()));
                }
                "++" | "--" => {
                    self.pos += 1;
                    let e = self.unary();
                    return Expr::IncDec(Box::new(e), if o == "++" { 1 } else { -1 }, true);
                }
                "(" => {
                    // Type cast: (int), (string), (float), …
                    if let Token::Ident(name) = self.peek_at(1).clone() {
                        if matches!(
                            name.to_ascii_lowercase().as_str(),
                            "int"
                                | "integer"
                                | "float"
                                | "double"
                                | "real"
                                | "string"
                                | "bool"
                                | "boolean"
                                | "array"
                                | "object"
                        ) && matches!(self.peek_at(2), Token::Op(o) if o == ")")
                        {
                            self.pos += 3;
                            let inner = self.unary();
                            return Expr::Cast(name.to_ascii_lowercase(), Box::new(inner));
                        }
                    }
                }
                _ => {}
            }
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Expr {
        let mut e = self.primary();
        loop {
            if self.eat_op("[") {
                if self.eat_op("]") {
                    e = Expr::Index(Box::new(e), None);
                } else {
                    let idx = self.expr();
                    self.expect_op("]");
                    e = Expr::Index(Box::new(e), Some(Box::new(idx)));
                }
            } else if self.is_op("(") {
                let args = self.arguments();
                e = Expr::Call(Box::new(e), args);
            } else if self.eat_op("->") || self.eat_op("::") {
                let prop = match self.peek().clone() {
                    Token::Ident(n) => {
                        self.pos += 1;
                        n
                    }
                    Token::Var(n) => {
                        self.pos += 1;
                        n
                    }
                    _ => {
                        self.pos += 1;
                        "member".into()
                    }
                };
                let args = if self.is_op("(") {
                    self.arguments()
                } else {
                    Vec::new()
                };
                e = Expr::Unsupported(format!("object access ({})", prop));
                if !args.is_empty() {
                    // Evaluate the arguments for their side effects.
                    e = Expr::Call(Box::new(e), args);
                }
            } else if self.eat_op("++") {
                e = Expr::IncDec(Box::new(e), 1, false);
            } else if self.eat_op("--") {
                e = Expr::IncDec(Box::new(e), -1, false);
            } else {
                break;
            }
        }
        e
    }

    fn arguments(&mut self) -> Vec<Expr> {
        let mut out = Vec::new();
        self.expect_op("(");
        while !self.eof() && !self.is_op(")") {
            // Named argument: skip the label.
            if let Token::Ident(_) = self.peek() {
                if matches!(self.peek_at(1), Token::Op(o) if o == ":") {
                    self.pos += 2;
                }
            }
            out.push(self.expr());
            if !self.eat_op(",") {
                break;
            }
        }
        self.expect_op(")");
        out
    }

    fn array_literal(&mut self, close: &str) -> Expr {
        let mut items = Vec::new();
        while !self.eof() && !self.is_op(close) {
            let first = self.expr();
            if self.eat_op("=>") {
                let value = self.expr();
                items.push((Some(first), value));
            } else {
                items.push((None, first));
            }
            if !self.eat_op(",") {
                break;
            }
        }
        self.expect_op(close);
        Expr::Arr(items)
    }

    fn primary(&mut self) -> Expr {
        match self.peek().clone() {
            Token::Int(i) => {
                self.pos += 1;
                Expr::Val(Value::Int(i))
            }
            Token::Float(f) => {
                self.pos += 1;
                Expr::Val(Value::Float(f))
            }
            Token::Str(s, interp) => {
                self.pos += 1;
                if interp {
                    Expr::Unary("$interp".into(), Box::new(Expr::Val(Value::Str(s))))
                } else {
                    Expr::Val(Value::Str(s.replace('\u{1}', "$")))
                }
            }
            Token::Var(name) => {
                self.pos += 1;
                Expr::Var(name)
            }
            Token::Ident(name) => {
                let lower = name.to_ascii_lowercase();
                if lower == "true" {
                    self.pos += 1;
                    return Expr::Val(Value::Bool(true));
                }
                if lower == "false" {
                    self.pos += 1;
                    return Expr::Val(Value::Bool(false));
                }
                if lower == "null" {
                    self.pos += 1;
                    return Expr::Val(Value::Null);
                }
                if lower == "array" && matches!(self.peek_at(1), Token::Op(o) if o == "(") {
                    self.pos += 2;
                    return self.array_literal(")");
                }
                if lower == "isset" && matches!(self.peek_at(1), Token::Op(o) if o == "(") {
                    self.pos += 2;
                    let mut list = Vec::new();
                    while !self.eof() && !self.is_op(")") {
                        list.push(self.expr());
                        if !self.eat_op(",") {
                            break;
                        }
                    }
                    self.expect_op(")");
                    return Expr::Isset(list);
                }
                if lower == "empty" && matches!(self.peek_at(1), Token::Op(o) if o == "(") {
                    self.pos += 2;
                    let e = self.expr();
                    self.expect_op(")");
                    return Expr::Empty(Box::new(e));
                }
                if lower == "exit" || lower == "die" {
                    self.pos += 1;
                    let args = if self.is_op("(") {
                        self.arguments()
                    } else {
                        Vec::new()
                    };
                    return Expr::ExitParen(args);
                }
                if lower == "list" || lower == "function" {
                    self.pos += 1;
                    if self.is_op("(") {
                        let _ = self.arguments();
                    }
                    return Expr::Unsupported(format!("{} expression", lower));
                }
                self.pos += 1;
                if self.is_op("(") {
                    let args = self.arguments();
                    Expr::Call(Box::new(Expr::Name(name)), args)
                } else {
                    Expr::Name(name)
                }
            }
            Token::Op(o) if o == "[" => {
                self.pos += 1;
                self.array_literal("]")
            }
            Token::Op(o) if o == "(" => {
                self.pos += 1;
                let e = self.expr();
                self.expect_op(")");
                e
            }
            Token::Op(o) if o == "&" => {
                self.pos += 1;
                self.unary()
            }
            other => {
                self.pos += 1;
                Expr::Unsupported(format!("{:?}", other))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Evaluation
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Flow {
    Normal,
    Break(u32),
    Continue(u32),
    Return(Value),
    Exit,
}

struct Engine {
    root: PathBuf,
    /// Current file first, then the files that included it.
    files: Vec<PathBuf>,
    out: String,
    notices: Vec<String>,
    notice_set: HashSet<String>,
    steps: u64,
    /// Scope stack. Index 0 is global; functions push a fresh top scope.
    scopes: Vec<HashMap<String, Value>>,
    funcs: HashMap<String, Function>,
    consts: HashMap<String, Value>,
    included: HashSet<PathBuf>,
    include_depth: u32,
    call_depth: u32,
    halted: bool,
    /// Output lengths saved by ob_start(), so ob_get_clean() can capture a
    /// template include as a string.
    buffers: Vec<usize>,
}

/// Render one PHP page. `path` is the page on disk (used for includes, and for
/// `__FILE__` / `__DIR__`); `root` is the site folder.
pub fn render(source: &str, path: &Path, root: &Path) -> RenderedPage {
    let mut engine = Engine::new(path, root);
    engine.run_source(source, path);
    RenderedPage {
        html: engine.out,
        notices: engine.notices,
    }
}

// ---------------------------------------------------------------------------
// Built-in helpers
// ---------------------------------------------------------------------------

impl Engine {
    fn new(path: &Path, root: &Path) -> Self {
        let mut consts = HashMap::new();
        consts.insert("php_eol".into(), Value::Str("\n".into()));
        consts.insert("php_version".into(), Value::Str("8.2.12".into()));
        consts.insert(
            "directory_separator".into(),
            Value::Str(std::path::MAIN_SEPARATOR.to_string()),
        );
        consts.insert("e_all".into(), Value::Int(32767));
        consts.insert("true".into(), Value::Bool(true));
        consts.insert("false".into(), Value::Bool(false));
        consts.insert("null".into(), Value::Null);
        let doc_root = root.display().to_string();
        let script = path.display().to_string();
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "index.php".into());
        let server = Value::Arr(vec![
            (
                Value::Str("DOCUMENT_ROOT".into()),
                Value::Str(doc_root.clone()),
            ),
            (
                Value::Str("SCRIPT_FILENAME".into()),
                Value::Str(script.clone()),
            ),
            (
                Value::Str("SCRIPT_NAME".into()),
                Value::Str(format!("/{}", name)),
            ),
            (
                Value::Str("PHP_SELF".into()),
                Value::Str(format!("/{}", name)),
            ),
            (
                Value::Str("REQUEST_URI".into()),
                Value::Str(format!("/{}", name)),
            ),
            (
                Value::Str("REQUEST_METHOD".into()),
                Value::Str("GET".into()),
            ),
            (
                Value::Str("HTTP_HOST".into()),
                Value::Str("localhost".into()),
            ),
            (
                Value::Str("SERVER_NAME".into()),
                Value::Str("localhost".into()),
            ),
            (
                Value::Str("SERVER_SOFTWARE".into()),
                Value::Str("WebCraft PHP preview".into()),
            ),
        ]);
        let mut global = HashMap::new();
        global.insert("_server".into(), server);
        global.insert("_get".into(), Value::Arr(Vec::new()));
        global.insert("_post".into(), Value::Arr(Vec::new()));
        global.insert("_cookie".into(), Value::Arr(Vec::new()));
        global.insert("_session".into(), Value::Arr(Vec::new()));
        global.insert("_files".into(), Value::Arr(Vec::new()));
        global.insert("_env".into(), Value::Arr(Vec::new()));
        global.insert("_request".into(), Value::Arr(Vec::new()));
        global.insert("file_path".into(), Value::Str(path.display().to_string()));
        // A couple of usual application constants so template code that reads
        // them still renders sensible text.
        global.insert("base_url".into(), Value::Str(String::new()));
        global.insert("site_url".into(), Value::Str(String::new()));
        let mut consts = consts;
        consts.insert("__file__".into(), Value::Str(script));
        consts.insert(
            "__dir__".into(),
            Value::Str(
                path.parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
            ),
        );
        Self {
            root: root.to_path_buf(),
            files: vec![path.to_path_buf()],
            out: String::new(),
            notices: Vec::new(),
            notice_set: HashSet::new(),
            steps: 0,
            scopes: vec![global],
            funcs: HashMap::new(),
            consts,
            included: HashSet::new(),
            include_depth: 0,
            call_depth: 0,
            halted: false,
            buffers: Vec::new(),
        }
    }

    fn notice(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        if self.notice_set.insert(msg.clone()) {
            self.notices.push(msg);
        }
    }

    fn tick(&mut self) -> bool {
        self.steps += 1;
        if self.steps > MAX_STEPS {
            self.notice("The page took too long to render; PHP stopped early.");
            self.halted = true;
            return false;
        }
        true
    }

    fn run_source(&mut self, source: &str, path: &Path) {
        if self.halted {
            return;
        }
        self.files.push(path.to_path_buf());
        let toks = lex(source);
        let (nodes, err) = parse_program(toks);
        if let Some(e) = err {
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            self.notice(format!("PHP syntax in {}: {}", name, e));
        }
        let _ = self.exec_nodes(&nodes);
        self.files.pop();
    }

    fn run_include(&mut self, raw: &str, once: bool, required: bool) {
        let raw = raw.trim();
        if raw.is_empty() {
            return;
        }
        let path = self.resolve_include(raw);
        let exists = path.is_file();
        if exists {
            if let Ok(canon) = path.canonicalize() {
                if once {
                    if self.included.contains(&canon) {
                        return;
                    }
                    self.included.insert(canon);
                }
            }
        }
        if !exists || self.include_depth >= MAX_INCLUDE_DEPTH {
            let word = if required { "Required" } else { "Included" };
            self.notice(format!("{} file not found: {}", word, raw));
            return;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            self.notice(format!("Could not read include: {}", raw));
            return;
        };
        let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
        self.include_depth += 1;
        self.run_source(&text, &path);
        self.include_depth -= 1;
    }

    fn resolve_include(&self, raw: &str) -> PathBuf {
        let p = PathBuf::from(raw);
        if p.is_absolute() {
            return p;
        }
        if let Some(dir) = self.files.last().and_then(|f| f.parent()) {
            let candidate = dir.join(&p);
            if candidate.is_file() {
                return candidate;
            }
        }
        let candidate = self.root.join(&p);
        if candidate.is_file() {
            return candidate;
        }
        candidate
    }

    fn current_file(&self) -> String {
        self.files
            .last()
            .map(|p| p.display().to_string())
            .unwrap_or_default()
    }

    fn get_var(&self, name: &str) -> Value {
        let key = name.to_ascii_lowercase();
        if let Some(top) = self.scopes.last() {
            if let Some(v) = top.get(&key) {
                return v.clone();
            }
        }
        if key.starts_with('_') {
            if let Some(global) = self.scopes.first() {
                if let Some(v) = global.get(&key) {
                    return v.clone();
                }
            }
        }
        Value::Null
    }

    fn get_var_opt(&self, name: &str) -> Option<Value> {
        let key = name.to_ascii_lowercase();
        if let Some(top) = self.scopes.last() {
            if let Some(v) = top.get(&key) {
                return Some(v.clone());
            }
        }
        if key.starts_with('_') {
            return self.scopes.first().and_then(|g| g.get(&key)).cloned();
        }
        None
    }

    fn set_var(&mut self, name: &str, value: Value) {
        if let Some(top) = self.scopes.last_mut() {
            top.insert(name.to_ascii_lowercase(), value);
        }
    }

    fn unset_var(&mut self, name: &str) {
        if let Some(top) = self.scopes.last_mut() {
            top.remove(&name.to_ascii_lowercase());
        }
    }

    // ---- statements

    fn exec_nodes(&mut self, nodes: &[Node]) -> Flow {
        for node in nodes {
            if self.halted {
                return Flow::Exit;
            }
            if !self.tick() {
                return Flow::Exit;
            }
            match self.exec(node) {
                Flow::Normal => {}
                other => return other,
            }
        }
        Flow::Normal
    }

    fn exec(&mut self, node: &Node) -> Flow {
        match node {
            Node::Noop | Node::Static => Flow::Normal,
            Node::Block(nodes) => self.exec_nodes(nodes),
            Node::Text(t) => {
                self.out.push_str(t);
                Flow::Normal
            }
            Node::Echo(list) => {
                for e in list {
                    let v = self.eval(e);
                    self.out.push_str(&v.text());
                }
                Flow::Normal
            }
            Node::Expr(e) => {
                let _ = self.eval(e);
                Flow::Normal
            }
            Node::If(branches, otherwise) => {
                for (cond, body) in branches {
                    let v = self.eval(cond);
                    if v.truthy() {
                        return self.exec_nodes(body);
                    }
                }
                if let Some(body) = otherwise {
                    return self.exec_nodes(body);
                }
                Flow::Normal
            }
            Node::Foreach {
                subject,
                key,
                value,
                body,
            } => {
                let subject = self.eval(subject);
                let items = match subject {
                    Value::Arr(items) => items,
                    Value::Null => return Flow::Normal,
                    _ => {
                        self.notice("foreach over something that is not an array.");
                        return Flow::Normal;
                    }
                };
                let mut loops = 0usize;
                for (k, v) in items {
                    loops += 1;
                    if loops > MAX_LOOP || !self.tick() {
                        self.notice("A foreach loop ran too many times.");
                        break;
                    }
                    if let Some(kn) = key {
                        self.set_var(kn, k);
                    }
                    self.set_var(value, v);
                    match self.exec_nodes(body) {
                        Flow::Normal => {}
                        Flow::Break(1) => break,
                        Flow::Break(n) => return Flow::Break(n - 1),
                        Flow::Continue(1) => continue,
                        Flow::Continue(n) => return Flow::Continue(n - 1),
                        other => return other,
                    }
                }
                Flow::Normal
            }
            Node::For {
                init,
                cond,
                step,
                body,
            } => {
                for e in init {
                    let _ = self.eval(e);
                }
                let mut loops = 0usize;
                loop {
                    loops += 1;
                    if loops > MAX_LOOP || !self.tick() {
                        self.notice("A for loop ran too many times.");
                        break;
                    }
                    let mut go = true;
                    for e in cond {
                        go = self.eval(e).truthy();
                        if !go {
                            break;
                        }
                    }
                    if !go {
                        break;
                    }
                    match self.exec_nodes(body) {
                        Flow::Normal => {}
                        Flow::Break(1) => break,
                        Flow::Break(n) => return Flow::Break(n - 1),
                        Flow::Continue(1) => {}
                        Flow::Continue(n) => return Flow::Continue(n - 1),
                        other => return other,
                    }
                    for e in step {
                        let _ = self.eval(e);
                    }
                }
                Flow::Normal
            }
            Node::While { cond, body } => {
                let mut loops = 0usize;
                loop {
                    loops += 1;
                    if loops > MAX_LOOP || !self.tick() {
                        self.notice("A while loop ran too many times.");
                        break;
                    }
                    if !self.eval(cond).truthy() {
                        break;
                    }
                    match self.exec_nodes(body) {
                        Flow::Normal => {}
                        Flow::Break(1) => break,
                        Flow::Break(n) => return Flow::Break(n - 1),
                        Flow::Continue(1) => continue,
                        Flow::Continue(n) => return Flow::Continue(n - 1),
                        other => return other,
                    }
                }
                Flow::Normal
            }
            Node::DoWhile { body, cond } => {
                let mut loops = 0usize;
                loop {
                    loops += 1;
                    if loops > MAX_LOOP || !self.tick() {
                        break;
                    }
                    match self.exec_nodes(body) {
                        Flow::Normal => {}
                        Flow::Break(1) => break,
                        Flow::Break(n) => return Flow::Break(n - 1),
                        Flow::Continue(1) => {}
                        Flow::Continue(n) => return Flow::Continue(n - 1),
                        other => return other,
                    }
                    if !self.eval(cond).truthy() {
                        break;
                    }
                }
                Flow::Normal
            }
            Node::Switch { subject, cases } => {
                let subject = self.eval(subject);
                let mut start = None;
                let mut default = None;
                for (i, (label, _)) in cases.iter().enumerate() {
                    match label {
                        Some(expr) => {
                            let v = self.eval(expr);
                            if start.is_none() && loose_eq(&subject, &v) {
                                start = Some(i);
                            }
                        }
                        None => default = Some(i),
                    }
                }
                let Some(first) = start.or(default) else {
                    return Flow::Normal;
                };
                for (_, body) in cases.iter().skip(first) {
                    match self.exec_nodes(body) {
                        Flow::Normal => {}
                        Flow::Break(_) => break,
                        Flow::Continue(_) => break,
                        other => return other,
                    }
                }
                Flow::Normal
            }
            Node::Function { name, params, body } => {
                self.funcs.insert(
                    name.to_ascii_lowercase(),
                    Function {
                        params: params.clone(),
                        body: body.clone(),
                    },
                );
                Flow::Normal
            }
            Node::Return(e) => {
                let v = e.as_ref().map(|e| self.eval(e)).unwrap_or(Value::Null);
                Flow::Return(v)
            }
            Node::Break(n) => Flow::Break(*n),
            Node::Continue(n) => Flow::Continue(*n),
            Node::Include {
                expr,
                once,
                required,
            } => {
                let v = self.eval(expr);
                self.run_include(&v.text(), *once, *required);
                Flow::Normal
            }
            Node::Global(names) => {
                let global = self.scopes.first().cloned().unwrap_or_default();
                for n in names {
                    if let Some(v) = global.get(&n.to_ascii_lowercase()) {
                        self.set_var(n, v.clone());
                    }
                }
                Flow::Normal
            }
            Node::Unset(list) => {
                for e in list {
                    match e {
                        Expr::Var(n) => self.unset_var(n),
                        Expr::Index(base, key) => {
                            let keyv = key.as_ref().map(|k| self.eval(k));
                            if let (Expr::Var(n), Some(k)) = (&**base, keyv) {
                                let mut arr = match self.get_var(n) {
                                    Value::Arr(a) => a,
                                    _ => Vec::new(),
                                };
                                let needle = value_key(&k);
                                arr.retain(|(ek, _)| value_key(ek) != needle);
                                self.set_var(n, Value::Arr(arr));
                            }
                        }
                        _ => {}
                    }
                }
                Flow::Normal
            }
        }
    }

    // ---- expressions

    fn eval(&mut self, e: &Expr) -> Value {
        if self.halted || !self.tick() {
            return Value::Null;
        }
        match e {
            Expr::Val(v) => v.clone(),
            Expr::Var(n) => self.get_var(n),
            Expr::Name(n) => self.eval_name(n),
            Expr::Arr(items) => {
                let mut arr: Vec<(Value, Value)> = Vec::new();
                for (k, v) in items {
                    let value = self.eval(v);
                    let key = k.as_ref().map(|k| self.eval(k));
                    arr_set(&mut arr, key, value);
                }
                Value::Arr(arr)
            }
            Expr::Unary(op, inner) => {
                if op == "$interp" {
                    let v = self.eval(inner);
                    return Value::Str(self.interpolate(&v.text()));
                }
                let v = self.eval(inner);
                match op.as_str() {
                    "!" => Value::Bool(!v.truthy()),
                    "-" => match v {
                        Value::Int(i) => Value::Int(-i),
                        _ => Value::Float(-v.num()),
                    },
                    "+" => v,
                    "~" => Value::Int(!v.int()),
                    "@" => v,
                    _ => v,
                }
            }
            Expr::Bin(op, l, r) => match op.as_str() {
                "&&" | "and" => {
                    let lv = self.eval(l);
                    if !lv.truthy() {
                        Value::Bool(false)
                    } else {
                        Value::Bool(self.eval(r).truthy())
                    }
                }
                "||" | "or" => {
                    let lv = self.eval(l);
                    if lv.truthy() {
                        Value::Bool(true)
                    } else {
                        Value::Bool(self.eval(r).truthy())
                    }
                }
                "??" => {
                    let lv = self.eval(l);
                    if matches!(lv, Value::Null) {
                        self.eval(r)
                    } else {
                        lv
                    }
                }
                _ => {
                    let a = self.eval(l);
                    let b = self.eval(r);
                    apply_bin(op, a, b)
                }
            },
            Expr::Ternary(c, t, f) => {
                let cv = self.eval(c);
                if cv.truthy() {
                    self.eval(t)
                } else {
                    self.eval(f)
                }
            }
            Expr::Assign(target, op, rhs) => {
                if op == "??=" {
                    let cur = self.eval(target);
                    if !matches!(cur, Value::Null) {
                        return cur;
                    }
                    let val = self.eval(rhs);
                    self.assign_target(target, val.clone());
                    return val;
                }
                if op == "=" {
                    let val = self.eval(rhs);
                    self.assign_target(target, val.clone());
                    return val;
                }
                let cur = self.eval(target);
                let val = self.eval(rhs);
                let next = apply_bin(op.trim_end_matches('='), cur, val);
                self.assign_target(target, next.clone());
                next
            }
            Expr::Index(base, key) => {
                let bv = self.eval(base);
                let kv = key.as_ref().map(|k| self.eval(k));
                match bv {
                    Value::Arr(a) => kv.map(|k| arr_get(&a, &k)).unwrap_or(Value::Null),
                    Value::Str(s) => {
                        let idx = kv.map(|k| k.int()).unwrap_or(0);
                        s.chars()
                            .nth(idx.max(0) as usize)
                            .map(|c| Value::Str(c.to_string()))
                            .unwrap_or(Value::Null)
                    }
                    _ => Value::Null,
                }
            }
            Expr::Call(callee, args) => {
                if let Expr::Unsupported(msg) = &**callee {
                    self.notice(format!("PHP preview cannot run {}", msg));
                    // Still evaluate arguments for their side effects.
                    for a in args {
                        let _ = self.eval(a);
                    }
                    return Value::Null;
                }
                let name = match &**callee {
                    Expr::Name(n) => n.clone(),
                    other => self.eval(other).text(),
                };
                let vals: Vec<Value> = args.iter().map(|a| self.eval(a)).collect();
                if let Some(v) = self.call_mutating(&name, args, &vals) {
                    return v;
                }
                self.call(&name, &vals)
            }
            Expr::Isset(list) => {
                let mut ok = true;
                for e in list {
                    match e {
                        Expr::Var(n) => {
                            if !matches!(self.get_var_opt(n), Some(v) if !matches!(v, Value::Null))
                            {
                                ok = false;
                                break;
                            }
                        }
                        Expr::Index(base, key) => {
                            let b = self.eval(base);
                            let present = match b {
                                Value::Arr(a) => key
                                    .as_ref()
                                    .map(|k| {
                                        let kv = self.eval(k);
                                        arr_has(&a, &kv) && !matches!(arr_get(&a, &kv), Value::Null)
                                    })
                                    .unwrap_or(false),
                                _ => false,
                            };
                            if !present {
                                ok = false;
                                break;
                            }
                        }
                        _ => {
                            if matches!(self.eval(e), Value::Null) {
                                ok = false;
                                break;
                            }
                        }
                    }
                }
                Value::Bool(ok)
            }
            Expr::Empty(inner) => {
                let v = self.eval(inner);
                Value::Bool(!v.truthy())
            }
            Expr::IncDec(target, delta, prefix) => {
                let cur = self.eval(target);
                let next = match &cur {
                    Value::Int(i) => Value::Int(i + *delta as i64),
                    Value::Float(f) => Value::Float(f + *delta as f64),
                    Value::Str(s) => match s.trim().parse::<i64>() {
                        Ok(i) => Value::Int(i + *delta as i64),
                        Err(_) => Value::Int(*delta as i64),
                    },
                    _ => Value::Int(*delta as i64),
                };
                let old = cur.clone();
                self.assign_target(target, next.clone());
                if *prefix { next } else { old }
            }
            Expr::Cast(kind, inner) => {
                let v = self.eval(inner);
                match kind.as_str() {
                    "int" | "integer" => Value::Int(v.int()),
                    "float" | "double" | "real" => Value::Float(v.num()),
                    "string" => Value::Str(v.text()),
                    "bool" | "boolean" => Value::Bool(v.truthy()),
                    "array" => match v {
                        Value::Arr(a) => Value::Arr(a),
                        Value::Null => Value::Arr(Vec::new()),
                        other => Value::Arr(vec![(Value::Int(0), other)]),
                    },
                    _ => v,
                }
            }
            Expr::ExitParen(args) => {
                for a in args {
                    let v = self.eval(a);
                    self.out.push_str(&v.text());
                }
                self.halted = true;
                Value::Null
            }
            Expr::Unsupported(msg) => {
                self.notice(format!("PHP preview skipped {}", msg));
                Value::Null
            }
        }
    }

    fn eval_name(&mut self, name: &str) -> Value {
        let lower = name.to_ascii_lowercase();
        match lower.as_str() {
            "__file__" => return Value::Str(self.current_file()),
            "__dir__" => {
                return Value::Str(
                    self.files
                        .last()
                        .and_then(|p| p.parent())
                        .map(|p| p.display().to_string())
                        .unwrap_or_default(),
                );
            }
            "__line__" => return Value::Int(0),
            _ => {}
        }
        if let Some(v) = self.consts.get(&lower) {
            return v.clone();
        }
        // A bare identifier is almost always a constant the page defined with
        // define(); if it was not defined, the name itself is the most useful
        // thing to show.
        self.notice(format!("Undefined constant '{}'.", name));
        Value::Str(name.to_string())
    }

    fn assign_target(&mut self, target: &Expr, value: Value) {
        match target {
            Expr::Var(n) => self.set_var(n, value),
            Expr::Index(base, key) => {
                let keyv = key.as_ref().map(|k| self.eval(k));
                let base_val = self.eval(base);
                let mut arr = match base_val {
                    Value::Arr(a) => a,
                    Value::Null => Vec::new(),
                    other => {
                        self.notice("Tried to use a non-array as an array.");
                        vec![(Value::Int(0), other)]
                    }
                };
                arr_set(&mut arr, keyv, value);
                self.assign_target(base, Value::Arr(arr));
            }
            _ => self.notice("Cannot assign to this expression."),
        }
    }

    fn eval_fragment(&mut self, source: &str) -> Value {
        let toks = lex_code(source);
        let mut p = Parser {
            toks,
            pos: 0,
            err: None,
        };
        let e = p.expr();
        self.eval(&e)
    }

    fn simple_index(&mut self, raw: &str, at: usize) -> Option<(Value, usize)> {
        let bytes = raw.as_bytes();
        let mut i = at + 1;
        let key = if i < bytes.len() && (bytes[i] == b'\'' || bytes[i] == b'"') {
            let q = bytes[i];
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != q {
                i += 1;
            }
            let s = raw[start..i].to_string();
            if i < bytes.len() {
                i += 1;
            }
            Value::Str(s)
        } else if i < bytes.len() && bytes[i] == b'$' {
            i += 1;
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            self.get_var(&raw[start..i])
        } else {
            let start = i;
            if i < bytes.len() && bytes[i] == b'-' {
                i += 1;
            }
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if start == i {
                return None;
            }
            Value::Int(raw[start..i].parse().unwrap_or(0))
        };
        if i < bytes.len() && bytes[i] == b']' {
            i += 1;
        }
        Some((key, i))
    }

    fn interpolate(&mut self, raw: &str) -> String {
        let bytes = raw.as_bytes();
        let mut out = String::with_capacity(raw.len());
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'$'
                && i + 1 < bytes.len()
                && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_')
            {
                let start = i + 1;
                let mut j = start;
                while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                    j += 1;
                }
                let mut val = self.get_var(&raw[start..j]);
                if j < bytes.len() && bytes[j] == b'[' {
                    if let Some((key, next)) = self.simple_index(raw, j) {
                        if let Value::Arr(a) = val {
                            val = arr_get(&a, &key);
                        }
                        j = next;
                    }
                }
                out.push_str(&val.text());
                i = j;
                continue;
            }
            if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] == b'$' {
                if let Some(rel) = raw[i + 1..].find('}') {
                    let end = i + 1 + rel;
                    let inner = &raw[i + 1..end];
                    let v = self.eval_fragment(inner);
                    out.push_str(&v.text());
                    i = end + 1;
                    continue;
                }
            }
            let ch = raw[i..].chars().next().unwrap_or('?');
            if ch == '\u{1}' {
                out.push('$');
            } else {
                out.push(ch);
            }
            i += ch.len_utf8();
        }
        out
    }

    fn call(&mut self, name: &str, args: &[Value]) -> Value {
        let lower = name.trim_start_matches('\\').to_ascii_lowercase();
        if lower.starts_with("__unsupported") {
            self.notice("PHP preview cannot run object methods.");
            return Value::Null;
        }
        if let Some(f) = self.funcs.get(&lower).cloned() {
            return self.call_user(&f, args);
        }
        match self.builtin(&lower, args) {
            Some(v) => v,
            None => {
                self.notice(format!(
                    "The preview does not run {}(); the page may need a PHP server for that part.",
                    name
                ));
                Value::Null
            }
        }
    }

    fn call_user(&mut self, f: &Function, args: &[Value]) -> Value {
        if self.call_depth >= MAX_CALL_DEPTH {
            self.notice("A PHP function called itself too many times.");
            return Value::Null;
        }
        self.call_depth += 1;
        let global = self.scopes.first().cloned().unwrap_or_default();
        let mut scope = HashMap::new();
        for (k, v) in &global {
            if k.starts_with('_') {
                scope.insert(k.clone(), v.clone());
            }
        }
        self.scopes.push(scope);
        for (i, (name, default)) in f.params.iter().enumerate() {
            let value = args.get(i).cloned().unwrap_or_else(|| {
                default
                    .as_ref()
                    .map(|d| self.eval(d))
                    .unwrap_or(Value::Null)
            });
            self.set_var(name, value);
        }
        let flow = self.exec_nodes(&f.body);
        self.scopes.pop();
        self.call_depth -= 1;
        match flow {
            Flow::Return(v) => v,
            _ => Value::Null,
        }
    }
    fn call_mutating(&mut self, name: &str, args: &[Expr], vals: &[Value]) -> Option<Value> {
        let lower = name.to_ascii_lowercase();
        if !matches!(
            lower.as_str(),
            "sort"
                | "rsort"
                | "asort"
                | "arsort"
                | "ksort"
                | "krsort"
                | "array_push"
                | "array_pop"
                | "array_shift"
                | "array_unshift"
        ) {
            return None;
        }
        let first = args.first()?;
        if !matches!(first, Expr::Var(_) | Expr::Index(_, _)) {
            return None;
        }
        let mut items = match self.eval(first) {
            Value::Arr(a) => a,
            _ => Vec::new(),
        };
        let result =
            match lower.as_str() {
                "sort" | "rsort" => {
                    let sorted = sort_pairs(items, false, lower == "rsort");
                    items = sorted
                        .into_iter()
                        .enumerate()
                        .map(|(i, (_, v))| (Value::Int(i as i64), v))
                        .collect();
                    Value::Bool(true)
                }
                "asort" | "arsort" => {
                    items = sort_pairs(items, false, lower == "arsort");
                    Value::Bool(true)
                }
                "ksort" | "krsort" => {
                    items = sort_pairs(items, true, lower == "krsort");
                    Value::Bool(true)
                }
                "array_push" => {
                    for v in vals.iter().skip(1) {
                        arr_set(&mut items, None, v.clone());
                    }
                    Value::Int(items.len() as i64)
                }
                "array_pop" => items.pop().map(|(_, v)| v).unwrap_or(Value::Null),
                "array_shift" => {
                    if items.is_empty() {
                        Value::Null
                    } else {
                        items.remove(0).1
                    }
                }
                "array_unshift" => {
                    let mut front: Vec<(Value, Value)> = vals
                        .iter()
                        .skip(1)
                        .enumerate()
                        .map(|(i, v)| (Value::Int(i as i64), v.clone()))
                        .collect();
                    front.extend(items.into_iter().enumerate().map(|(i, (_, v))| {
                        (Value::Int((vals.len().saturating_sub(1) + i) as i64), v)
                    }));
                    items = front;
                    Value::Int(items.len() as i64)
                }
                _ => return None,
            };
        self.assign_target(first, Value::Arr(items));
        Some(result)
    }
}

/// Tokenize one fragment of PHP code without any surrounding HTML.
fn lex_code(src: &str) -> Vec<Token> {
    let mut lx = Lexer {
        src,
        bytes: src.as_bytes(),
        i: 0,
        out: Vec::new(),
    };
    lx.lex_php();
    lx.out.push(Token::Eof);
    lx.out
}

// ---------------------------------------------------------------------------
// Built-in functions (first half: strings, arrays, numbers)
// ---------------------------------------------------------------------------

fn a(args: &[Value], i: usize) -> Value {
    args.get(i).cloned().unwrap_or(Value::Null)
}

fn sarg(args: &[Value], i: usize) -> String {
    a(args, i).text()
}

fn iarg(args: &[Value], i: usize) -> i64 {
    a(args, i).int()
}

fn farg(args: &[Value], i: usize) -> f64 {
    a(args, i).num()
}

fn char_slice(s: &str, start: i64, len: Option<i64>) -> String {
    let chars: Vec<char> = s.chars().collect();
    let n = chars.len() as i64;
    let begin = if start < 0 {
        (n + start).max(0)
    } else {
        start.min(n)
    };
    let end = match len {
        Some(l) if l < 0 => (n + l).max(begin),
        Some(l) => (begin + l).min(n),
        None => n,
    };
    chars[begin as usize..end.max(begin) as usize]
        .iter()
        .collect()
}

fn trim_with(s: &str, chars: Option<&str>, left: bool, right: bool) -> String {
    let cut = |c: char| match chars {
        Some(set) => set.contains(c),
        None => c.is_whitespace(),
    };
    let mut out = s;
    if left {
        out = out.trim_start_matches(cut);
    }
    if right {
        out = out.trim_end_matches(cut);
    }
    out.to_string()
}

fn html_escape(s: &str, quotes: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if quotes => out.push_str("&quot;"),
            '\'' if quotes => out.push_str("&#039;"),
            other => out.push(other),
        }
    }
    out
}

fn html_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        if c == '<' {
            in_tag = true;
        } else if c == '>' {
            in_tag = false;
        } else if !in_tag {
            out.push(c);
        }
    }
    out
}

fn nl2br(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\n', "<br />\n")
}

fn arr_items(v: &Value) -> Vec<(Value, Value)> {
    match v {
        Value::Arr(a) => a.clone(),
        _ => Vec::new(),
    }
}

fn sort_pairs(mut a: Vec<(Value, Value)>, by_key: bool, reverse: bool) -> Vec<(Value, Value)> {
    a.sort_by(|(ka, va), (kb, vb)| {
        let (x, y) = if by_key { (ka, kb) } else { (va, vb) };
        let ord = match (x, y) {
            (Value::Int(i), Value::Int(j)) => i.cmp(j),
            (Value::Str(a), Value::Str(b)) => a.cmp(b),
            _ => x
                .num()
                .partial_cmp(&y.num())
                .unwrap_or(std::cmp::Ordering::Equal),
        };
        if reverse { ord.reverse() } else { ord }
    });
    a
}

fn url_encode(s: &str, raw: bool) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        let keep = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if keep {
            out.push(b as char);
        } else if b == b' ' && !raw {
            out.push('+');
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn url_decode(s: &str, plus_space: bool) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = &s[i + 1..i + 3];
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' && plus_space {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

impl Engine {
    fn builtin(&mut self, name: &str, args: &[Value]) -> Option<Value> {
        let v = match name {
            // ---- strings
            "strlen" | "mb_strlen" => Value::Int(sarg(args, 0).chars().count() as i64),
            "strtoupper" | "mb_strtoupper" => Value::Str(sarg(args, 0).to_uppercase()),
            "strtolower" | "mb_strtolower" => Value::Str(sarg(args, 0).to_lowercase()),
            "ucfirst" => {
                let s = sarg(args, 0);
                let mut chars = s.chars();
                match chars.next() {
                    Some(c) => Value::Str(c.to_uppercase().collect::<String>() + chars.as_str()),
                    None => Value::Str(String::new()),
                }
            }
            "lcfirst" => {
                let s = sarg(args, 0);
                let mut chars = s.chars();
                match chars.next() {
                    Some(c) => Value::Str(c.to_lowercase().collect::<String>() + chars.as_str()),
                    None => Value::Str(String::new()),
                }
            }
            "ucwords" => {
                let s = sarg(args, 0);
                let mut out = String::with_capacity(s.len());
                let mut start = true;
                for c in s.chars() {
                    if start && c.is_alphabetic() {
                        out.extend(c.to_uppercase());
                    } else {
                        out.push(c);
                    }
                    start = c.is_whitespace();
                }
                Value::Str(out)
            }
            "trim" => Value::Str(trim_with(
                &sarg(args, 0),
                args.get(1).map(|v| v.text()).as_deref(),
                true,
                true,
            )),
            "ltrim" => Value::Str(trim_with(
                &sarg(args, 0),
                args.get(1).map(|v| v.text()).as_deref(),
                true,
                false,
            )),
            "rtrim" | "chop" => Value::Str(trim_with(
                &sarg(args, 0),
                args.get(1).map(|v| v.text()).as_deref(),
                false,
                true,
            )),
            "substr" | "mb_substr" => {
                let len = if args.len() > 2 {
                    Some(iarg(args, 2))
                } else {
                    None
                };
                Value::Str(char_slice(&sarg(args, 0), iarg(args, 1), len))
            }
            "str_repeat" => {
                let count = iarg(args, 1).clamp(0, 100_000) as usize;
                Value::Str(sarg(args, 0).repeat(count))
            }
            "strrev" => Value::Str(sarg(args, 0).chars().rev().collect()),
            "str_pad" => {
                let s = sarg(args, 0);
                let width = iarg(args, 1).max(0) as usize;
                let pad = sarg(args, 2);
                let kind = iarg(args, 3);
                let pad = if pad.is_empty() { " ".to_string() } else { pad };
                if s.chars().count() >= width {
                    Value::Str(s)
                } else {
                    let need = width - s.chars().count();
                    let padding: String = pad.chars().cycle().take(need).collect();
                    Value::Str(if kind == 0 {
                        format!("{}{}", s, padding)
                    } else if kind == 1 {
                        format!("{}{}", padding, s)
                    } else {
                        let left = need / 2;
                        let right = need - left;
                        let l: String = pad.chars().cycle().take(left).collect();
                        let r: String = pad.chars().cycle().take(right).collect();
                        format!("{}{}{}", l, s, r)
                    })
                }
            }
            "str_replace" | "str_ireplace" => {
                let ci = name == "str_ireplace";
                let subject = a(args, 2);
                let replace_one = |text: &str| -> String {
                    let mut out = text.to_string();
                    match a(args, 0) {
                        Value::Arr(search) => {
                            let reps = arr_items(&a(args, 1));
                            for (i, (_, needle)) in search.iter().enumerate() {
                                let rep = reps.get(i).map(|(_, v)| v.text()).unwrap_or_default();
                                let needle = needle.text();
                                if needle.is_empty() {
                                    continue;
                                }
                                if ci {
                                    out = replace_ci(&out, &needle, &rep);
                                } else {
                                    out = out.replace(&needle, &rep);
                                }
                            }
                        }
                        other => {
                            let needle = other.text();
                            let rep = sarg(args, 1);
                            if !needle.is_empty() {
                                if ci {
                                    out = replace_ci(&out, &needle, &rep);
                                } else {
                                    out = out.replace(&needle, &rep);
                                }
                            }
                        }
                    }
                    out
                };
                match subject {
                    Value::Arr(items) => Value::Arr(
                        items
                            .into_iter()
                            .map(|(k, v)| (k, Value::Str(replace_one(&v.text()))))
                            .collect(),
                    ),
                    other => Value::Str(replace_one(&other.text())),
                }
            }
            "str_contains" => Value::Bool(sarg(args, 0).contains(&sarg(args, 1))),
            "str_starts_with" => Value::Bool(sarg(args, 0).starts_with(&sarg(args, 1))),
            "str_ends_with" => Value::Bool(sarg(args, 0).ends_with(&sarg(args, 1))),
            "strpos" | "stripos" | "strrpos" | "strripos" => {
                let hay = if name.contains('i') {
                    sarg(args, 0).to_lowercase()
                } else {
                    sarg(args, 0)
                };
                let needle = if name.contains('i') {
                    sarg(args, 1).to_lowercase()
                } else {
                    sarg(args, 1)
                };
                let found = if name.starts_with("strr") {
                    hay.rfind(&needle)
                } else {
                    hay.find(&needle)
                };
                match found {
                    Some(byte) => Value::Int(hay[..byte].chars().count() as i64),
                    None => Value::Bool(false),
                }
            }
            "substr_count" => {
                let hay = sarg(args, 0);
                let needle = sarg(args, 1);
                Value::Int(if needle.is_empty() {
                    0
                } else {
                    hay.matches(&needle).count() as i64
                })
            }
            "nl2br" => Value::Str(nl2br(&sarg(args, 0))),
            "htmlspecialchars" | "htmlentities" => Value::Str(html_escape(&sarg(args, 0), true)),
            "html_entity_decode" | "htmlspecialchars_decode" => {
                Value::Str(html_unescape(&sarg(args, 0)))
            }
            "strip_tags" => Value::Str(strip_tags(&sarg(args, 0))),
            "wordwrap" => {
                let s = sarg(args, 0);
                let width = iarg(args, 1).max(1) as usize;
                let brk = sarg(args, 2);
                let brk = if brk.is_empty() { "\n".into() } else { brk };
                let mut lines = Vec::new();
                for line in s.split('\n') {
                    let mut cur = String::new();
                    for word in line.split(' ') {
                        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > width
                        {
                            lines.push(std::mem::take(&mut cur));
                        }
                        if !cur.is_empty() {
                            cur.push(' ');
                        }
                        cur.push_str(word);
                    }
                    lines.push(cur);
                }
                Value::Str(lines.join(&brk))
            }
            "implode" | "join" => {
                let (glue, arr) = match a(args, 0) {
                    Value::Arr(items) => (sarg(args, 1), items),
                    _ => {
                        let items = match a(args, 1) {
                            Value::Arr(items) => items,
                            other => vec![(Value::Int(0), other)],
                        };
                        (sarg(args, 0), items)
                    }
                };
                let parts: Vec<String> = arr.iter().map(|(_, v)| v.text()).collect();
                Value::Str(parts.join(&glue))
            }
            "explode" => {
                let delim = sarg(args, 0);
                let text = sarg(args, 1);
                let limit = if args.len() > 2 { iarg(args, 2) } else { 0 };
                let parts: Vec<&str> = if delim.is_empty() {
                    vec![text.as_str()]
                } else if limit > 0 {
                    text.splitn(limit as usize, &delim).collect()
                } else {
                    text.split(&delim).collect()
                };
                Value::Arr(
                    parts
                        .into_iter()
                        .enumerate()
                        .map(|(i, p)| (Value::Int(i as i64), Value::Str(p.to_string())))
                        .collect(),
                )
            }
            "sprintf" => Value::Str(php_sprintf(&sarg(args, 0), &args[1..])),
            "printf" => {
                let text = php_sprintf(&sarg(args, 0), &args[1..]);
                self.out.push_str(&text);
                Value::Int(text.chars().count() as i64)
            }
            "number_format" => {
                let n = farg(args, 0);
                let dec = if args.len() > 1 {
                    iarg(args, 1).max(0) as usize
                } else {
                    0
                };
                let point = if args.len() > 2 {
                    sarg(args, 2)
                } else {
                    ".".into()
                };
                let sep = if args.len() > 3 {
                    sarg(args, 3)
                } else {
                    ",".into()
                };
                Value::Str(number_format(n, dec, &point, &sep))
            }
            "intval" => {
                let base = if args.len() > 1 {
                    iarg(args, 1) as u32
                } else {
                    10
                };
                match a(args, 0) {
                    Value::Str(s) => Value::Int(
                        i64::from_str_radix(s.trim(), base.max(2))
                            .unwrap_or_else(|_| s.trim().parse::<f64>().unwrap_or(0.0) as i64),
                    ),
                    other => Value::Int(other.int()),
                }
            }
            "floatval" | "doubleval" => Value::Float(farg(args, 0)),
            "strval" => Value::Str(sarg(args, 0)),
            "boolval" => Value::Bool(a(args, 0).truthy()),
            "is_array" => Value::Bool(matches!(a(args, 0), Value::Arr(_))),
            "is_string" => Value::Bool(matches!(a(args, 0), Value::Str(_))),
            "is_int" | "is_integer" | "is_long" => Value::Bool(matches!(a(args, 0), Value::Int(_))),
            "is_float" | "is_double" => Value::Bool(matches!(a(args, 0), Value::Float(_))),
            "is_bool" => Value::Bool(matches!(a(args, 0), Value::Bool(_))),
            "is_null" => Value::Bool(matches!(a(args, 0), Value::Null)),
            "is_numeric" => Value::Bool(
                matches!(a(args, 0), Value::Int(_) | Value::Float(_))
                    || sarg(args, 0).trim().parse::<f64>().is_ok(),
            ),
            "is_scalar" => Value::Bool(!matches!(a(args, 0), Value::Arr(_) | Value::Null)),
            "is_object" => Value::Bool(false),
            "is_callable" => Value::Bool(true),
            "gettype" => Value::Str(a(args, 0).kind().to_lowercase()),
            "get_debug_type" => Value::Str(a(args, 0).kind().to_lowercase()),

            // ---- arrays
            "count" | "sizeof" => Value::Int(match a(args, 0) {
                Value::Arr(items) => items.len() as i64,
                Value::Null => 0,
                _ => 1,
            }),
            "array_keys" => {
                let filter = args.get(1).cloned();
                let items: Vec<Value> = arr_items(&a(args, 0))
                    .into_iter()
                    .filter(|(_, v)| filter.as_ref().map(|f| loose_eq(f, v)).unwrap_or(true))
                    .map(|(k, _)| k)
                    .collect();
                Value::Arr(
                    items
                        .into_iter()
                        .enumerate()
                        .map(|(i, k)| (Value::Int(i as i64), k))
                        .collect(),
                )
            }
            "array_values" => Value::Arr(
                arr_items(&a(args, 0))
                    .into_iter()
                    .enumerate()
                    .map(|(i, (_, v))| (Value::Int(i as i64), v))
                    .collect(),
            ),
            "array_merge" => {
                let mut out: Vec<(Value, Value)> = Vec::new();
                for v in args {
                    for (k, val) in arr_items(v) {
                        if let Value::Str(_) = k {
                            let needle = value_key(&k);
                            out.retain(|(ek, _)| value_key(ek) != needle);
                        }
                        arr_set(&mut out, Some(k), val);
                    }
                }
                Value::Arr(out)
            }
            "array_slice" => {
                let items = arr_items(&a(args, 0));
                let n = items.len() as i64;
                let start = iarg(args, 1);
                let begin = if start < 0 {
                    (n + start).max(0)
                } else {
                    start.min(n)
                };
                let len = if args.len() > 2 { iarg(args, 2) } else { n };
                let end = if len >= 0 {
                    (begin + len).min(n)
                } else {
                    (n + len).max(begin)
                };
                Value::Arr(items[begin as usize..end.max(begin) as usize].to_vec())
            }
            "array_reverse" => {
                let mut items = arr_items(&a(args, 0));
                items.reverse();
                Value::Arr(items)
            }
            "array_unique" => {
                let mut seen = HashSet::new();
                let items: Vec<(Value, Value)> = arr_items(&a(args, 0))
                    .into_iter()
                    .filter(|(_, v)| seen.insert(value_key(v)))
                    .collect();
                Value::Arr(items)
            }
            "array_sum" => Value::Float(arr_items(&a(args, 0)).iter().map(|(_, v)| v.num()).sum()),
            "array_fill" => {
                let start = iarg(args, 0);
                let count = iarg(args, 1).clamp(0, 100_000);
                let val = a(args, 2);
                Value::Arr(
                    (0..count)
                        .map(|i| (Value::Int(start + i), val.clone()))
                        .collect(),
                )
            }
            "array_combine" => {
                let keys = arr_items(&a(args, 0));
                let vals = arr_items(&a(args, 1));
                Value::Arr(
                    keys.into_iter()
                        .zip(vals)
                        .map(|((_, k), (_, v))| (k, v))
                        .collect(),
                )
            }
            "array_column" => {
                let items = arr_items(&a(args, 0));
                let column = a(args, 1);
                let index = args.get(2).cloned();
                let mut out: Vec<(Value, Value)> = Vec::new();
                for (_, row) in items {
                    if let Value::Arr(fields) = row {
                        let value = arr_get(&fields, &column);
                        let key = match &index {
                            Some(Value::Null) => None,
                            Some(k) => Some(arr_get(&fields, k)),
                            None => None,
                        };
                        arr_set(&mut out, key, value);
                    }
                }
                Value::Arr(out)
            }
            "in_array" => {
                let needle = a(args, 0);
                let strict = a(args, 2).truthy();
                let found = arr_items(&a(args, 1)).iter().any(|(_, v)| {
                    if strict {
                        v == &needle
                    } else {
                        loose_eq(v, &needle)
                    }
                });
                Value::Bool(found)
            }
            "array_search" => {
                let needle = a(args, 0);
                let strict = a(args, 2).truthy();
                let mut result = Value::Bool(false);
                for (k, v) in arr_items(&a(args, 1)) {
                    let hit = if strict {
                        &v == &needle
                    } else {
                        loose_eq(&v, &needle)
                    };
                    if hit {
                        result = k;
                        break;
                    }
                }
                result
            }
            "array_key_exists" => Value::Bool(arr_has(&arr_items(&a(args, 1)), &a(args, 0))),
            "range" => {
                let low = a(args, 0);
                let high = a(args, 1);
                let step = if args.len() > 2 {
                    farg(args, 2).abs()
                } else {
                    1.0
                };
                let step = if step == 0.0 { 1.0 } else { step };
                if let (Value::Str(a0), Value::Str(b0)) = (&low, &high) {
                    let a0 = a0.chars().next().unwrap_or('a');
                    let b0 = b0.chars().next().unwrap_or('z');
                    let mut out = Vec::new();
                    let (mut c, end) = (a0 as i64, b0 as i64);
                    while (c <= end && a0 <= b0) || (c >= end && a0 > b0) {
                        out.push(Value::Str(
                            char::from_u32(c as u32).unwrap_or('?').to_string(),
                        ));
                        c += if a0 <= b0 {
                            step as i64
                        } else {
                            -(step as i64)
                        };
                        if out.len() > 100_000 {
                            break;
                        }
                    }
                    Value::Arr(
                        out.into_iter()
                            .enumerate()
                            .map(|(i, v)| (Value::Int(i as i64), v))
                            .collect(),
                    )
                } else {
                    let (low, high) = (low.num(), high.num());
                    let mut out = Vec::new();
                    let mut x = low;
                    while (x <= high && low <= high) || (x >= high && low > high) {
                        out.push(Value::Float(x));
                        x += if low <= high { step } else { -step };
                        if out.len() > 100_000 {
                            break;
                        }
                    }
                    Value::Arr(
                        out.into_iter()
                            .enumerate()
                            .map(|(i, v)| (Value::Int(i as i64), v))
                            .collect(),
                    )
                }
            }
            "array_map" => {
                let callback = a(args, 0);
                let arrays: Vec<Vec<(Value, Value)>> = args[1..].iter().map(arr_items).collect();
                let len = arrays.iter().map(|a| a.len()).min().unwrap_or(0);
                let mut out = Vec::new();
                for i in 0..len {
                    let vals: Vec<Value> = arrays
                        .iter()
                        .map(|a| a.get(i).map(|(_, v)| v.clone()).unwrap_or(Value::Null))
                        .collect();
                    let mapped = match &callback {
                        Value::Null => vals.first().cloned().unwrap_or(Value::Null),
                        other => self.call(&other.text(), &vals),
                    };
                    out.push(Value::Str(mapped.text()));
                }
                Value::Arr(
                    out.into_iter()
                        .enumerate()
                        .map(|(i, v)| (Value::Int(i as i64), v))
                        .collect(),
                )
            }
            "array_filter" => {
                let items = arr_items(&a(args, 0));
                let callback = args.get(1).cloned().unwrap_or(Value::Null);
                let mut out = Vec::new();
                for (k, v) in items {
                    let keep = match &callback {
                        Value::Null => v.truthy(),
                        other => self.call(&other.text(), &[v.clone()]).truthy(),
                    };
                    if keep {
                        out.push((k, v));
                    }
                }
                Value::Arr(out)
            }
            "array_reduce" => {
                let items = arr_items(&a(args, 0));
                let mut acc = a(args, 2);
                let cb = sarg(args, 1);
                for (_, v) in items {
                    acc = self.call(&cb, &[acc, v]);
                }
                acc
            }

            // ---- numbers
            "abs" => match a(args, 0) {
                Value::Int(i) => Value::Int(i.abs()),
                other => Value::Float(other.num().abs()),
            },
            "round" => {
                let p = if args.len() > 1 { iarg(args, 1) } else { 0 };
                let scale = 10f64.powi(p as i32);
                Value::Float((farg(args, 0) * scale).round() / scale)
            }
            "floor" => Value::Float(farg(args, 0).floor()),
            "ceil" => Value::Float(farg(args, 0).ceil()),
            "sqrt" => Value::Float(farg(args, 0).max(0.0).sqrt()),
            "pow" => Value::Float(farg(args, 0).powf(farg(args, 1))),
            "fmod" => Value::Float(farg(args, 0) % farg(args, 1)),
            "pi" => Value::Float(std::f64::consts::PI),
            "max" | "min" => {
                let values: Vec<Value> = if args.len() == 1 {
                    match a(args, 0) {
                        Value::Arr(items) => items.into_iter().map(|(_, v)| v).collect(),
                        other => vec![other],
                    }
                } else {
                    args.to_vec()
                };
                let mut best = values.first().cloned().unwrap_or(Value::Null);
                for v in values.into_iter().skip(1) {
                    let better = if name == "max" {
                        v.num() > best.num()
                    } else {
                        v.num() < best.num()
                    };
                    if better {
                        best = v;
                    }
                }
                best
            }
            "rand" | "mt_rand" | "random_int" => {
                let low = iarg(args, 0);
                let high = if args.len() > 1 {
                    iarg(args, 1)
                } else {
                    i64::MAX
                };
                let (low, high) = if args.len() > 1 {
                    (low, high)
                } else {
                    (0, low)
                };
                let span = (high - low).max(1) as u64;
                let nanos = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.subsec_nanos() as u64)
                    .unwrap_or(0);
                Value::Int(low + (nanos.wrapping_mul(2654435761) % span) as i64)
            }
            "dechex" => Value::Str(format!("{:x}", iarg(args, 0))),
            "hexdec" => Value::Int(
                i64::from_str_radix(sarg(args, 0).trim_start_matches("0x"), 16).unwrap_or(0),
            ),
            "decbin" => Value::Str(format!("{:b}", iarg(args, 0))),
            "bindec" => Value::Int(i64::from_str_radix(&sarg(args, 0), 2).unwrap_or(0)),
            "decoct" => Value::Str(format!("{:o}", iarg(args, 0))),
            "octdec" => Value::Int(i64::from_str_radix(&sarg(args, 0), 8).unwrap_or(0)),
            "chr" => Value::Str(
                char::from_u32(iarg(args, 0).clamp(0, 0x10FFFF) as u32)
                    .unwrap_or('?')
                    .to_string(),
            ),
            "ord" => Value::Int(sarg(args, 0).chars().next().map(|c| c as i64).unwrap_or(0)),
            _ => return self.builtin_second(name, args),
        };
        Some(v)
    }

    // ---- built-ins continued: dates, JSON, files, output, loose ends
    fn builtin_second(&mut self, name: &str, args: &[Value]) -> Option<Value> {
        let v = match name {
            "time" => Value::Int(now_unix()),
            "microtime" => Value::Float(now_unix_f64()),
            "date" | "gmdate" => {
                let ts = if args.len() > 1 {
                    iarg(args, 1)
                } else {
                    now_unix()
                };
                Value::Str(format_date(&sarg(args, 0), ts))
            }
            "mktime" | "gmmktime" => {
                let hour = if args.is_empty() { 0 } else { iarg(args, 0) };
                let minute = if args.len() > 1 { iarg(args, 1) } else { 0 };
                let second = if args.len() > 2 { iarg(args, 2) } else { 0 };
                let month = if args.len() > 3 { iarg(args, 3) } else { 1 };
                let day = if args.len() > 4 { iarg(args, 4) } else { 1 };
                let year = if args.len() > 5 { iarg(args, 5) } else { 1970 };
                Value::Int(time_from_fields(year, month, day, hour, minute, second))
            }
            "strtotime" => match parse_time(&sarg(args, 0)) {
                Some(ts) => Value::Int(ts),
                None => {
                    self.notice(format!(
                        "The preview could not read the date '{}'; it used now instead.",
                        sarg(args, 0)
                    ));
                    Value::Int(now_unix())
                }
            },
            "checkdate" => {
                let (m, d, y) = (iarg(args, 0), iarg(args, 1), iarg(args, 2));
                Value::Bool(valid_date(y, m, d))
            }
            "date_default_timezone_set" => Value::Bool(true),
            "date_default_timezone_get" => Value::Str("UTC".into()),
            "date_create" | "strtotime_now" => Value::Int(now_unix()),

            "json_encode" => Value::Str(json_encode_value(&a(args, 0))),
            "json_last_error" => Value::Int(0),
            "json_last_error_msg" => Value::Str("No error".into()),
            "json_decode" => {
                self.notice(
                    "The preview does not decode JSON yet; use a PHP server for that part.",
                );
                Value::Null
            }

            // ---- files and paths (read-only)
            "basename" => {
                let p = sarg(args, 0).trim_end_matches(['/', '\\']).to_string();
                let base = p.rsplit(['/', '\\']).next().unwrap_or("").to_string();
                Value::Str(match args.get(1) {
                    Some(suffix) if !suffix.text().is_empty() => base
                        .strip_suffix(&suffix.text())
                        .unwrap_or(&base)
                        .to_string(),
                    _ => base,
                })
            }
            "dirname" => {
                let raw = sarg(args, 0);
                let mut p = PathBuf::from(raw.trim_end_matches(['/', '\\']));
                p.pop();
                Value::Str(if p.as_os_str().is_empty() {
                    ".".into()
                } else {
                    p.display().to_string()
                })
            }
            "pathinfo" => {
                let raw = sarg(args, 0);
                let p = PathBuf::from(&raw);
                let base = p
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let ext = p
                    .extension()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let stem = p
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let dir = p
                    .parent()
                    .map(|s| s.display().to_string())
                    .unwrap_or_default();
                if let Some(Value::Str(part)) = args.get(1) {
                    return Some(match part.to_ascii_lowercase().as_str() {
                        "dirname" => Value::Str(dir),
                        "basename" => Value::Str(base),
                        "extension" => Value::Str(ext),
                        "filename" => Value::Str(stem),
                        _ => Value::Null,
                    });
                }
                Value::Arr(vec![
                    (Value::Str("dirname".into()), Value::Str(dir)),
                    (Value::Str("basename".into()), Value::Str(base)),
                    (Value::Str("extension".into()), Value::Str(ext)),
                    (Value::Str("filename".into()), Value::Str(stem)),
                ])
            }
            "realpath" => {
                let p = self.resolve_include(&sarg(args, 0));
                if p.exists() {
                    Value::Str(p.canonicalize().unwrap_or(p).display().to_string())
                } else {
                    Value::Bool(false)
                }
            }
            "file_exists" => {
                let raw = sarg(args, 0);
                if raw.starts_with("http://") || raw.starts_with("https://") {
                    Value::Bool(false)
                } else {
                    Value::Bool(self.resolve_include(&raw).exists())
                }
            }
            "is_file" => Value::Bool(self.resolve_include(&sarg(args, 0)).is_file()),
            "is_dir" => Value::Bool(self.resolve_include(&sarg(args, 0)).is_dir()),
            "filesize" => Value::Int(
                std::fs::metadata(self.resolve_include(&sarg(args, 0)))
                    .map(|m| m.len() as i64)
                    .unwrap_or(0),
            ),
            "filemtime" => Value::Int(
                std::fs::metadata(self.resolve_include(&sarg(args, 0)))
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0),
            ),
            "file_get_contents" => {
                let p = self.resolve_include(&sarg(args, 0));
                match std::fs::metadata(&p) {
                    Ok(m) if m.len() <= 2_000_000 => Value::Str(
                        std::fs::read(&p)
                            .map(|b| String::from_utf8_lossy(&b).to_string())
                            .unwrap_or_default(),
                    ),
                    Ok(_) => {
                        self.notice("A file the page reads is too large for the preview.");
                        Value::Bool(false)
                    }
                    Err(_) => Value::Bool(false),
                }
            }
            "file_put_contents" | "fopen" | "fwrite" | "unlink" | "mkdir" | "rmdir" => {
                self.notice("The preview does not write files; that part needs a PHP server.");
                Value::Bool(false)
            }
            "is_writable" | "is_readable" => {
                Value::Bool(self.resolve_include(&sarg(args, 0)).exists())
            }

            // ---- constants, functions
            "define" => {
                let key = sarg(args, 0).to_ascii_lowercase();
                let val = a(args, 1);
                self.consts.insert(key, val);
                Value::Bool(true)
            }
            "defined" => {
                let key = sarg(args, 0).to_ascii_lowercase();
                Value::Bool(
                    self.consts.contains_key(&key)
                        || matches!(key.as_str(), "true" | "false" | "null"),
                )
            }
            "constant" => {
                let key = sarg(args, 0).to_ascii_lowercase();
                self.consts.get(&key).cloned().unwrap_or(Value::Null)
            }
            "function_exists" => {
                Value::Bool(self.funcs.contains_key(&sarg(args, 0).to_ascii_lowercase()))
            }
            "class_exists" | "method_exists" | "property_exists" => Value::Bool(false),

            // ---- output and buffering
            "print_r" => {
                let text = print_r_value(&a(args, 0), 0);
                if a(args, 1).truthy() {
                    Value::Str(text)
                } else {
                    self.out.push_str(&text);
                    Value::Bool(true)
                }
            }
            "var_dump" => {
                for v in args {
                    self.out.push_str(&print_r_value(v, 0));
                    self.out.push('\n');
                }
                Value::Null
            }
            "var_export" => {
                let text = var_export_value(&a(args, 0));
                if a(args, 1).truthy() {
                    Value::Str(text)
                } else {
                    self.out.push_str(&text);
                    Value::Null
                }
            }
            "ob_start" => {
                self.buffers.push(self.out.len());
                Value::Bool(true)
            }
            "ob_get_clean" => {
                let mark = self.buffers.pop().unwrap_or(0);
                let text = self.out.get(mark..).unwrap_or("").to_string();
                self.out.truncate(mark);
                Value::Str(text)
            }
            "ob_get_contents" => {
                let mark = self.buffers.last().copied().unwrap_or(0);
                Value::Str(self.out.get(mark..).unwrap_or("").to_string())
            }
            "ob_end_clean" => {
                if let Some(mark) = self.buffers.pop() {
                    self.out.truncate(mark);
                }
                Value::Bool(true)
            }
            "ob_end_flush" | "ob_flush" => {
                self.buffers.pop();
                Value::Bool(true)
            }
            "ob_get_level" => Value::Int(self.buffers.len() as i64),
            "flush" | "ob_implicit_flush" => Value::Null,

            // ---- requests, headers, sessions (harmless in a static preview)
            "header" => Value::Bool(true),
            "http_response_code" => Value::Int(200),
            "setcookie" | "setrawcookie" => Value::Bool(true),
            "session_start" | "session_destroy" | "session_regenerate_id" => Value::Bool(true),
            "session_id" => Value::Str(String::new()),
            "session_unset" => Value::Null,
            "session_write_close" => Value::Bool(true),
            "ini_set" => Value::Str(String::new()),
            "ini_get" => Value::Str(String::new()),
            "error_reporting" => Value::Int(32767),
            "set_time_limit" | "ignore_user_abort" => Value::Bool(true),
            "error_log" => Value::Bool(true),
            "mail" => {
                self.notice("The preview does not send mail; that part needs a PHP server.");
                Value::Bool(false)
            }
            "sleep" | "usleep" | "time_nanosleep" => Value::Int(0),
            "uniqid" => Value::Str(format!("{:x}", now_unix())),

            // ---- encoding helpers
            "urlencode" => Value::Str(url_encode(&sarg(args, 0), false)),
            "rawurlencode" => Value::Str(url_encode(&sarg(args, 0), true)),
            "urldecode" => Value::Str(url_decode(&sarg(args, 0), true)),
            "rawurldecode" => Value::Str(url_decode(&sarg(args, 0), false)),
            "base64_encode" => Value::Str(base64_encode(sarg(args, 0).as_bytes())),
            "base64_decode" => {
                Value::Str(String::from_utf8_lossy(&base64_decode(&sarg(args, 0))).to_string())
            }
            "addslashes" => Value::Str(
                sarg(args, 0)
                    .replace('\\', "\\\\")
                    .replace('\'', "\\'")
                    .replace('"', "\\\"")
                    .replace('\0', "\\0"),
            ),
            "stripslashes" => Value::Str(
                sarg(args, 0)
                    .replace("\\\\", "\u{2}")
                    .replace("\\'", "'")
                    .replace("\\\"", "\"")
                    .replace('\u{2}', "\\"),
            ),
            "quotemeta" => Value::Str(
                sarg(args, 0)
                    .chars()
                    .flat_map(|c| {
                        if ".\\+*?[^]$()".contains(c) {
                            vec!['\\', c]
                        } else {
                            vec![c]
                        }
                    })
                    .collect(),
            ),
            "stripcslashes" => Value::Str(sarg(args, 0)),
            "mb_convert_encoding" => Value::Str(sarg(args, 0)),

            // ---- a small literal-only slice of PCRE
            "preg_quote" => Value::Str(
                sarg(args, 0)
                    .chars()
                    .flat_map(|c| {
                        if ".\\+*?[^]$(){}=!<>|:-#".contains(c) {
                            vec!['\\', c]
                        } else {
                            vec![c]
                        }
                    })
                    .collect(),
            ),
            "preg_match" | "preg_match_all" => match simple_pattern(&sarg(args, 0)) {
                Some((pat, ci)) => {
                    let hay = sarg(args, 1);
                    let hit = if ci {
                        hay.to_lowercase().contains(&pat.to_lowercase())
                    } else {
                        hay.contains(&pat)
                    };
                    Value::Int(if hit { 1 } else { 0 })
                }
                None => {
                    self.notice("The preview handles simple literal patterns only; a full regex needs a PHP server.");
                    Value::Int(0)
                }
            },
            "preg_replace" => {
                let subject = sarg(args, 2);
                match simple_pattern(&sarg(args, 0)) {
                    Some((pat, ci)) => {
                        let rep = sarg(args, 1);
                        Value::Str(if ci {
                            replace_ci(&subject, &pat, &rep)
                        } else {
                            subject.replace(&pat, &rep)
                        })
                    }
                    None => {
                        self.notice("The preview handles simple literal patterns only; a full regex needs a PHP server.");
                        Value::Str(subject)
                    }
                }
            }
            "preg_split" => match simple_pattern(&sarg(args, 0)) {
                Some((pat, _)) => {
                    let parts: Vec<(Value, Value)> = sarg(args, 1)
                        .split(&pat)
                        .enumerate()
                        .map(|(i, p)| (Value::Int(i as i64), Value::Str(p.to_string())))
                        .collect();
                    Value::Arr(parts)
                }
                None => {
                    self.notice("The preview handles simple literal patterns only; a full regex needs a PHP server.");
                    Value::Bool(false)
                }
            },

            // ---- arrays that usually mutate their first argument
            "sort" | "rsort" => {
                let mut items = sort_pairs(arr_items(&a(args, 0)), false, name == "rsort");
                items = items
                    .into_iter()
                    .enumerate()
                    .map(|(i, (_, v))| (Value::Int(i as i64), v))
                    .collect();
                Value::Arr(items)
            }
            "ksort" | "krsort" => {
                Value::Arr(sort_pairs(arr_items(&a(args, 0)), true, name == "krsort"))
            }
            "asort" | "arsort" => {
                Value::Arr(sort_pairs(arr_items(&a(args, 0)), false, name == "arsort"))
            }
            "array_push" => {
                Value::Int(arr_items(&a(args, 0)).len() as i64 + (args.len() - 1) as i64)
            }
            "array_pop" => Value::Arr(arr_items(&a(args, 0)))
                .text()
                .is_empty()
                .then_some(Value::Null)
                .unwrap_or_else(|| {
                    arr_items(&a(args, 0))
                        .last()
                        .map(|(_, v)| v.clone())
                        .unwrap_or(Value::Null)
                }),
            "array_shift" => arr_items(&a(args, 0))
                .first()
                .map(|(_, v)| v.clone())
                .unwrap_or(Value::Null),
            "array_unshift" => {
                Value::Int(arr_items(&a(args, 0)).len() as i64 + (args.len() - 1) as i64)
            }
            "array_chunk" | "array_pad" | "array_splice" | "array_walk" => {
                self.notice(format!(
                    "The preview does not run {}(); the page may need a PHP server for that part.",
                    name
                ));
                Value::Null
            }

            "http_build_query" => {
                let mut parts = Vec::new();
                for (k, v) in arr_items(&a(args, 0)) {
                    parts.push(format!(
                        "{}={}",
                        url_encode(&k.text(), false),
                        url_encode(&v.text(), false)
                    ));
                }
                Value::Str(parts.join("&"))
            }

            "hash_equals" => Value::Bool(sarg(args, 0) == sarg(args, 1)),
            "md5" | "sha1" | "crc32" | "hash" | "password_hash" | "password_verify" => {
                self.notice(
                    "The preview does not calculate password hashes; that part needs a PHP server.",
                );
                Value::Str(String::new())
            }

            _ => return None,
        };
        Some(v)
    }
}

fn replace_ci(hay: &str, needle: &str, rep: &str) -> String {
    if needle.is_empty() {
        return hay.to_string();
    }
    let lower = hay.to_lowercase();
    let needle_lower = needle.to_lowercase();
    let mut out = String::new();
    let mut from = 0usize;
    while let Some(rel) = lower[from..].find(&needle_lower) {
        let at = from + rel;
        out.push_str(&hay[from..at]);
        out.push_str(rep);
        from = at + needle.len().min(hay.len() - at);
        if from >= hay.len() {
            break;
        }
    }
    out.push_str(&hay[from.min(hay.len())..]);
    out
}

fn apply_bin(op: &str, a: Value, b: Value) -> Value {
    match op {
        "." => Value::Str(format!("{}{}", a.text(), b.text())),
        "==" => Value::Bool(loose_eq(&a, &b)),
        "!=" | "<>" => Value::Bool(!loose_eq(&a, &b)),
        "===" => Value::Bool(a == b),
        "!==" => Value::Bool(a != b),
        "<=>" => {
            let ord = if matches!((&a, &b), (Value::Str(_), Value::Str(_))) {
                a.text().cmp(&b.text())
            } else {
                a.num()
                    .partial_cmp(&b.num())
                    .unwrap_or(std::cmp::Ordering::Equal)
            };
            Value::Int(match ord {
                std::cmp::Ordering::Less => -1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            })
        }
        "<" | ">" | "<=" | ">=" => {
            let ord = if matches!((&a, &b), (Value::Str(_), Value::Str(_)))
                && !(numeric_str(&a.text()) && numeric_str(&b.text()))
            {
                a.text().cmp(&b.text())
            } else {
                a.num()
                    .partial_cmp(&b.num())
                    .unwrap_or(std::cmp::Ordering::Equal)
            };
            Value::Bool(match op {
                "<" => ord == std::cmp::Ordering::Less,
                ">" => ord == std::cmp::Ordering::Greater,
                "<=" => ord != std::cmp::Ordering::Greater,
                _ => ord != std::cmp::Ordering::Less,
            })
        }
        "+" | "-" | "*" => {
            let ints = matches!((&a, &b), (Value::Int(_), Value::Int(_)));
            let x = a.num();
            let y = b.num();
            let r = match op {
                "+" => x + y,
                "-" => x - y,
                _ => x * y,
            };
            if ints {
                Value::Int(r as i64)
            } else {
                Value::Float(r)
            }
        }
        "/" => {
            let y = b.num();
            if y == 0.0 {
                Value::Bool(false)
            } else {
                Value::Float(a.num() / y)
            }
        }
        "%" => {
            let y = b.int();
            if y == 0 {
                Value::Bool(false)
            } else {
                Value::Int(a.int() % y)
            }
        }
        "**" => Value::Float(a.num().powf(b.num())),
        "&" => Value::Int(a.int() & b.int()),
        "|" => Value::Int(a.int() | b.int()),
        "^" => Value::Int(a.int() ^ b.int()),
        _ => Value::Null,
    }
}

fn numeric_str(s: &str) -> bool {
    !s.trim().is_empty() && s.trim().parse::<f64>().is_ok()
}

fn number_format(n: f64, dec: usize, point: &str, sep: &str) -> String {
    let neg = n < 0.0;
    let text = format!("{:.*}", dec, n.abs());
    let (whole, frac) = match text.split_once('.') {
        Some((w, f)) => (w.to_string(), Some(f.to_string())),
        None => (text, None),
    };
    let mut grouped = String::new();
    let chars: Vec<char> = whole.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 && (chars.len() - i) % 3 == 0 {
            grouped.push_str(sep);
        }
        grouped.push(*c);
    }
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(&grouped);
    if let Some(frac) = frac {
        if dec > 0 {
            out.push_str(point);
            out.push_str(&frac);
        }
    }
    out
}

fn php_sprintf(fmt: &str, args: &[Value]) -> String {
    let mut out = String::new();
    let mut next_arg = 0usize;
    let chars: Vec<char> = fmt.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c != '%' {
            out.push(c);
            i += 1;
            continue;
        }
        i += 1;
        if i >= chars.len() {
            out.push('%');
            break;
        }
        if chars[i] == '%' {
            out.push('%');
            i += 1;
            continue;
        }
        let mut arg_index: Option<usize> = None;
        let mut j = i;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j > i && j < chars.len() && chars[j] == '$' {
            arg_index = chars[i..j]
                .iter()
                .collect::<String>()
                .parse::<usize>()
                .ok()
                .map(|n| n.saturating_sub(1));
            i = j + 1;
        }
        let mut left = false;
        let mut zero = false;
        let mut plus = false;
        loop {
            if i >= chars.len() {
                break;
            }
            match chars[i] {
                '-' => {
                    left = true;
                    i += 1;
                }
                '0' => {
                    zero = true;
                    i += 1;
                }
                '+' => {
                    plus = true;
                    i += 1;
                }
                ' ' | '\'' => {
                    i += 1;
                }
                _ => break,
            }
        }
        let mut width = String::new();
        while i < chars.len() && chars[i].is_ascii_digit() {
            width.push(chars[i]);
            i += 1;
        }
        let width: usize = width.parse().unwrap_or(0);
        let mut precision: Option<usize> = None;
        if i < chars.len() && chars[i] == '.' {
            i += 1;
            let mut p = String::new();
            while i < chars.len() && chars[i].is_ascii_digit() {
                p.push(chars[i]);
                i += 1;
            }
            precision = Some(p.parse().unwrap_or(0));
        }
        if i >= chars.len() {
            break;
        }
        let spec = chars[i];
        i += 1;
        let idx = arg_index.unwrap_or_else(|| {
            let n = next_arg;
            next_arg += 1;
            n
        });
        let val = args.get(idx).cloned().unwrap_or(Value::Null);
        let mut text = match spec {
            's' => {
                let mut t = val.text();
                if let Some(p) = precision {
                    if p == 0 {
                        t.clear();
                    } else {
                        t = t.chars().take(p).collect();
                    }
                }
                t
            }
            'd' | 'i' => {
                let n = val.int();
                if plus && n >= 0 {
                    format!("+{}", n)
                } else {
                    n.to_string()
                }
            }
            'u' => (val.int() as u64).to_string(),
            'f' | 'F' => {
                let p = precision.unwrap_or(6);
                let n = val.num();
                let t = format!("{:.*}", p, n.abs());
                if n < 0.0 {
                    format!("-{}", t)
                } else if plus {
                    format!("+{}", t)
                } else {
                    t
                }
            }
            'e' | 'E' => {
                let p = precision.unwrap_or(6);
                let t = format!("{:.*e}", p, val.num());
                if spec == 'E' { t.to_uppercase() } else { t }
            }
            'g' | 'G' => float_text(val.num()),
            'x' => format!("{:x}", val.int()),
            'X' => format!("{:X}", val.int()),
            'o' => format!("{:o}", val.int()),
            'b' => format!("{:b}", val.int()),
            'c' => char::from_u32(val.int().clamp(0, 0x10FFFF) as u32)
                .unwrap_or('?')
                .to_string(),
            other => other.to_string(),
        };
        if width > text.chars().count() {
            let pad = width - text.chars().count();
            if left {
                text.push_str(&" ".repeat(pad));
            } else {
                let fill = if zero { '0' } else { ' ' };
                let mut prefix = String::new();
                // Keep a sign in front of zero padding.
                if zero && (text.starts_with('-') || text.starts_with('+')) {
                    prefix.push(text.remove(0));
                }
                text = format!("{}{}{}", prefix, fill.to_string().repeat(pad), text);
            }
        }
        out.push_str(&text);
    }
    out
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn now_unix_f64() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = if m > 2 { m - 3 } else { m + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + d as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

fn time_from_fields(year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64) -> i64 {
    let mut y = year;
    let mut m = month;
    let extra_months = if m > 0 { (m - 1) / 12 } else { (m - 12) / 12 };
    if m <= 0 || m > 12 {
        y += extra_months;
        m -= extra_months * 12;
    }
    let days = days_from_civil(y, m as u32, 1) + day - 1;
    days * 86_400 + hour * 3600 + minute * 60 + second
}

fn leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i64, m: i64) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap(y) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn valid_date(y: i64, m: i64, d: i64) -> bool {
    m >= 1 && m <= 12 && d >= 1 && d <= days_in_month(y, m) as i64
}

fn format_date(fmt: &str, ts: i64) -> String {
    let days = ts.div_euclid(86_400);
    let secs = ts.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = secs / 3600;
    let minute = (secs % 3600) / 60;
    let second = secs % 60;
    let wday = ((days + 4).rem_euclid(7)) as usize; // 0 = Sunday
    let yday = days - days_from_civil(year, 1, 1);
    let jan1_wday = ((days_from_civil(year, 1, 1) + 4).rem_euclid(7)) as usize;
    let week = ((yday + jan1_wday as i64) / 7 + 1) as i64;
    let months = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let days_name = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let ordinal = |d: u32| match d {
        1 | 21 | 31 => "st",
        2 | 22 => "nd",
        3 | 23 => "rd",
        _ => "th",
    };
    let hour12 = if hour % 12 == 0 { 12 } else { hour % 12 };
    let mut out = String::new();
    let chars: Vec<char> = fmt.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        match c {
            'd' => out.push_str(&format!("{:02}", day)),
            'j' => out.push_str(&day.to_string()),
            'D' => out.push_str(&days_name[wday][..3]),
            'l' => out.push_str(days_name[wday]),
            'N' => out.push_str(&(if wday == 0 { 7 } else { wday }).to_string()),
            'w' => out.push_str(&wday.to_string()),
            'S' => out.push_str(ordinal(day)),
            'z' => out.push_str(&yday.to_string()),
            'W' => out.push_str(&format!("{:02}", week)),
            'F' => out.push_str(months[(month - 1) as usize]),
            'M' => out.push_str(&months[(month - 1) as usize][..3]),
            'm' => out.push_str(&format!("{:02}", month)),
            'n' => out.push_str(&month.to_string()),
            't' => out.push_str(&days_in_month(year, month as i64).to_string()),
            'L' => out.push_str(if leap(year) { "1" } else { "0" }),
            'Y' => out.push_str(&year.to_string()),
            'y' => out.push_str(&format!("{:02}", year.rem_euclid(100))),
            'a' => out.push_str(if hour < 12 { "am" } else { "pm" }),
            'A' => out.push_str(if hour < 12 { "AM" } else { "PM" }),
            'g' => out.push_str(&hour12.to_string()),
            'G' => out.push_str(&hour.to_string()),
            'h' => out.push_str(&format!("{:02}", hour12)),
            'H' => out.push_str(&format!("{:02}", hour)),
            'i' => out.push_str(&format!("{:02}", minute)),
            's' => out.push_str(&format!("{:02}", second)),
            'U' => out.push_str(&ts.to_string()),
            'e' | 'T' => out.push_str("UTC"),
            'P' => out.push_str("+00:00"),
            'O' => out.push_str("+0000"),
            'c' => out.push_str(&format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}+00:00",
                year, month, day, hour, minute, second
            )),
            'r' => out.push_str(&format!(
                "{}, {:02} {} {:04} {:02}:{:02}:{:02} +0000",
                &days_name[wday][..3],
                day,
                &months[(month - 1) as usize][..3],
                year,
                hour,
                minute,
                second
            )),
            other => out.push(other),
        }
        i += 1;
    }
    out
}

fn parse_time(raw: &str) -> Option<i64> {
    let text = raw.trim().to_ascii_lowercase();
    if text.is_empty() || text == "now" {
        return Some(now_unix());
    }
    if text == "tomorrow" {
        return Some(now_unix() + 86_400);
    }
    if text == "yesterday" {
        return Some(now_unix() - 86_400);
    }
    if text.starts_with('+') || text.starts_with('-') {
        let sign = if text.starts_with('-') { -1 } else { 1 };
        let body = text.trim_start_matches(['+', '-']).trim();
        let mut parts = body.split_whitespace();
        let count: i64 = parts.next()?.parse().ok()?;
        let unit = parts.next().unwrap_or("day");
        let secs = if unit.starts_with("second") {
            1
        } else if unit.starts_with("minute") {
            60
        } else if unit.starts_with("hour") {
            3600
        } else if unit.starts_with("week") {
            7 * 86_400
        } else if unit.starts_with("month") {
            30 * 86_400
        } else if unit.starts_with("year") {
            365 * 86_400
        } else {
            86_400
        };
        return Some(now_unix() + sign * count * secs);
    }
    // YYYY-MM-DD [HH:MM[:SS]]
    let cleaned = text.replace('/', "-");
    let (date_part, time_part) = match cleaned.split_once(' ') {
        Some((d, t)) => (d, Some(t)),
        None => (cleaned.as_str(), None),
    };
    let fields: Vec<i64> = date_part
        .split('-')
        .filter_map(|p| p.parse::<i64>().ok())
        .collect();
    if fields.len() != 3 {
        return None;
    }
    let (y, m, d) = (fields[0], fields[1], fields[2]);
    if !valid_date(y, m, d) {
        return None;
    }
    let (mut hh, mut mm, mut ss) = (0i64, 0i64, 0i64);
    if let Some(t) = time_part {
        let tf: Vec<i64> = t
            .trim_end_matches('z')
            .split(':')
            .filter_map(|p| p.parse::<i64>().ok())
            .collect();
        if !tf.is_empty() {
            hh = tf[0];
            if tf.len() > 1 {
                mm = tf[1];
            }
            if tf.len() > 2 {
                ss = tf[2];
            }
        }
    }
    Some(time_from_fields(y, m, d, hh, mm, ss))
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

fn json_encode_value(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => if *b { "true" } else { "false" }.into(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => float_text(*f),
        Value::Str(s) => json_escape(s),
        Value::Arr(items) => {
            let sequential = items
                .iter()
                .enumerate()
                .all(|(i, (k, _))| matches!(k, Value::Int(n) if *n == i as i64));
            if sequential {
                let parts: Vec<String> = items.iter().map(|(_, v)| json_encode_value(v)).collect();
                format!("[{}]", parts.join(","))
            } else {
                let parts: Vec<String> = items
                    .iter()
                    .map(|(k, v)| format!("{}:{}", json_escape(&k.text()), json_encode_value(v)))
                    .collect();
                format!("{{{}}}", parts.join(","))
            }
        }
    }
}

fn print_r_value(v: &Value, depth: usize) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => if *b { "1" } else { "" }.into(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => float_text(*f),
        Value::Str(s) => s.clone(),
        Value::Arr(items) => {
            let mut out = String::from("Array\n");
            out.push_str(&" ".repeat(depth * 4));
            out.push_str("(\n");
            for (k, val) in items {
                let key = match k {
                    Value::Int(i) => i.to_string(),
                    other => other.text(),
                };
                out.push_str(&" ".repeat((depth + 1) * 4));
                out.push_str(&format!("[{}] => ", key));
                out.push_str(&print_r_value(val, depth + 1));
                out.push('\n');
            }
            out.push_str(&" ".repeat(depth * 4));
            out.push(')');
            out
        }
    }
}

fn var_export_value(v: &Value) -> String {
    match v {
        Value::Null => "NULL".into(),
        Value::Bool(b) => if *b { "true" } else { "false" }.into(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => float_text(*f),
        Value::Str(s) => format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'")),
        Value::Arr(items) => {
            let mut out = String::from("array (\n");
            for (k, val) in items {
                out.push_str("  ");
                out.push_str(&var_export_value(k));
                out.push_str(" => ");
                out.push_str(&var_export_value(val));
                out.push_str(",\n");
            }
            out.push(')');
            out
        }
    }
}

fn simple_pattern(pattern: &str) -> Option<(String, bool)> {
    let chars: Vec<char> = pattern.chars().collect();
    if chars.len() < 2 {
        return None;
    }
    let delim = chars[0];
    if delim.is_alphanumeric() || delim == '\\' {
        return None;
    }
    let close = chars.iter().rposition(|c| *c == delim).filter(|p| *p > 0)?;
    let inner: String = chars[1..close].iter().collect();
    if inner.chars().any(|c| ".+*?[](){}|^$\\".contains(c)) {
        return None;
    }
    let flags: String = chars[close + 1..].iter().collect();
    Some((inner, flags.contains('i')))
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn base64_decode(text: &str) -> Vec<u8> {
    let clean: Vec<u8> = text
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .collect();
    let value = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::new();
    for chunk in clean.chunks(4) {
        let mut n = 0u32;
        let mut count = 0;
        for b in chunk {
            if let Some(v) = value(*b) {
                n = (n << 6) | v as u32;
                count += 1;
            }
        }
        if count >= 2 {
            out.push((n >> 16) as u8);
        }
        if count >= 3 {
            out.push((n >> 8) as u8);
        }
        if count >= 4 {
            out.push(n as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str) -> String {
        render(src, Path::new("C:/site/index.php"), Path::new("C:/site")).html
    }

    #[test]
    fn echoes_html_and_values() {
        let src = "<h1><?php echo $title; ?></h1>";
        let out = render(src, Path::new("C:/site/index.php"), Path::new("C:/site"));
        assert_eq!(out.html, "<h1></h1>");
        let src = "<?php $title = 'Field Notes'; ?><h1><?= $title ?></h1>";
        assert_eq!(run(src), "<h1>Field Notes</h1>");
    }

    #[test]
    fn loops_arrays_and_quotes() {
        let src = "<?php $items = ['Tea', 'Ink']; ?><ul><?php foreach ($items as $i => $item): ?><li><?= $i + 1 ?>. <?= $item ?></li><?php endforeach; ?></ul>";
        let out = run(src);
        assert_eq!(out, "<ul><li>1. Tea</li><li>2. Ink</li></ul>");
    }

    #[test]
    fn conditionals_and_interpolation() {
        let src = "<?php $n = 3; ?><?php if ($n > 5): ?>big<?php elseif ($n > 1): ?>medium <?= $n ?><?php else: ?>small<?php endif; ?>";
        assert_eq!(run(src), "medium 3");
    }

    #[test]
    fn functions_and_string_helpers() {
        let src = "<?php function badge($s) { return strtoupper(trim($s)); } ?><b><?= badge('  field note  ') ?></b>";
        assert_eq!(run(src), "<b>FIELD NOTE</b>");
    }

    #[test]
    fn switch_and_loops() {
        let src = "<?php $total = 0; for ($i = 1; $i <= 4; $i++) { $total += $i; } echo $total; ?>";
        assert_eq!(run(src), "10");
        let src = "<?php $x = 2; switch ($x) { case 1: echo 'one'; break; case 2: echo 'two'; break; default: echo 'other'; } ?>";
        assert_eq!(run(src), "two");
    }

    #[test]
    fn includes_share_the_page() {
        let dir = std::env::temp_dir().join(format!(
            "webcraft-php-test-{}-{}",
            std::process::id(),
            now_unix()
        ));
        let _ = std::fs::create_dir_all(&dir);
        std::fs::write(dir.join("part.php"), "<em><?= $name ?></em>").unwrap();
        let src = "<?php $name = 'Northlight'; include 'part.php'; ?>";
        let out = render(&src, &dir.join("index.php"), &dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(out.html, "<em>Northlight</em>");
    }

    #[test]
    fn dates_json_and_formatting() {
        let src = "<?= date('Y-m-d', 0) ?>|<?= number_format(1234.5, 2) ?>|<?= json_encode(['a' => 1]) ?>";
        assert_eq!(run(src), "1970-01-01|1,234.50|{\"a\":1}");
    }

    #[test]
    fn unknown_calls_become_notices() {
        let out = render(
            "<?php echo db_connect('x'); ?>after",
            Path::new("C:/site/index.php"),
            Path::new("C:/site"),
        );
        assert_eq!(out.html, "after");
        assert!(out.notices.iter().any(|n| n.contains("db_connect")));
    }

    #[test]
    fn plain_html_is_untouched() {
        let src = "<!DOCTYPE html><p class=\"a\">Text &amp; more</p>";
        assert_eq!(run(src), src);
    }
}
