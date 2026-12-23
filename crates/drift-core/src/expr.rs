//! A small expression language for dimension values and variables, with units.
//!
//! ```text
//! width / 2 + 3 mm        sqrt(a^2 + b^2)        1'-6 1/2"        atan2(rise, run)
//! ```
//!
//! - Arithmetic `+ - * / ^`, parentheses, and functions `sqrt abs min max hypot round floor
//!   ceil sin cos tan asin acos atan atan2`, plus the constant `pi`.
//! - Units after a term apply to the whole product before them (`100/2 mm` is 50 mm, `pi/4 rad`
//!   is 45°), except right before `^` (`3mm^2` is (3 mm)²): `mm cm m in ft deg rad`, and the
//!   marks `' " °`.
//!   Architectural forms like `1'-6"`, `1' 6 1/2"`, `6-1/2"` and `3/8"` are single literals,
//!   so `1'-6"` means one foot six inches rather than a subtraction. After feet, the inch
//!   mark may be left off when nothing follows but `+ - ) ,` or the end (`5'-6`, `5'6`,
//!   `1'-6 1/2`), and `5 ft 6 in` reads the same way; `5'-2*w` and `5'-6 in` stay arithmetic.
//! - Lengths, angles and plain numbers are checked: adding a length to an angle is an error.
//!   A plain number added to or taken from a length (or set beside one in `min`, `max`,
//!   `hypot` and `atan2`) is read in the context's unit, as a plain number alone is; a plain
//!   number in a product is a factor (`width * 2`). Angles take plain numbers as degrees.
//!   Trigonometry takes angles, or plain numbers as degrees (the CAD convention).
//! - A result with no units is read in the context's unit (see [`evaluate_input`], which also
//!   writes that unit into the stored text).
//! - Text that nests deeper than [`MAX_DEPTH`] (parentheses, signs, powers, or a long run of
//!   operators) is an error, not a crash, and so are units raised past what they can hold.

use std::f64::consts::PI;
use std::fmt;

use crate::units::{Dim, Kind, LengthFormat, MM_PER_INCH, Quantity};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExprError(pub String);

impl fmt::Display for ExprError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ExprError {}

fn err<T>(msg: impl Into<String>) -> Result<T, ExprError> {
    Err(ExprError(msg.into()))
}

/// How deep an expression may nest: parentheses, signs and powers inside each other, and
/// operators in a row (`a + b + c` is three deep). Far past anything typed, and low enough
/// that parsing and evaluating stay inside a 1 MB stack (Windows' main thread) even in a debug
/// build, where one level of parentheses takes about 9 KB.
pub const MAX_DEPTH: usize = 64;

fn too_deep<T>() -> Result<T, ExprError> {
    err(format!(
        "the expression is too long or nests too deeply (at most {MAX_DEPTH} levels)"
    ))
}

/// Unit names usable after a number: (name, base value, dimension).
const UNITS: &[(&str, f64, Dim)] = &[
    ("mm", 1.0, Dim::LENGTH),
    ("cm", 10.0, Dim::LENGTH),
    ("m", 1000.0, Dim::LENGTH),
    ("in", MM_PER_INCH, Dim::LENGTH),
    ("inch", MM_PER_INCH, Dim::LENGTH),
    ("ft", 12.0 * MM_PER_INCH, Dim::LENGTH),
    ("deg", 1.0, Dim::ANGLE),
    ("rad", 180.0 / PI, Dim::ANGLE),
];

const FUNCTIONS: &[&str] = &[
    "sqrt", "abs", "min", "max", "hypot", "round", "floor", "ceil", "sin", "cos", "tan", "asin",
    "acos", "atan", "atan2",
];

const CONSTANTS: &[&str] = &["pi"];

fn unit(name: &str) -> Option<Quantity> {
    UNITS
        .iter()
        .find(|(n, ..)| *n == name)
        .map(|&(_, value, dim)| Quantity { value, dim })
}

/// Check a variable name: letters, digits and `_`, not starting with a digit, and not a unit,
/// function or constant.
pub fn valid_name(name: &str) -> Result<(), ExprError> {
    let mut chars = name.chars();
    let ok_start = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    if !ok_start || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return err(format!(
            "`{name}` isn't a valid name: use letters, digits and _"
        ));
    }
    if unit(name).is_some() || FUNCTIONS.contains(&name) || CONSTANTS.contains(&name) {
        return err(format!("`{name}` is reserved"));
    }
    Ok(())
}

// ----- Lexer ---------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    /// An imperial literal such as `1'-6 1/2"` (already in mm).
    Literal(Quantity),
    Ident(String),
    Op(char),
    LParen,
    RParen,
    Comma,
    /// `'`, `"` or `°` after a value.
    Mark(char),
}

struct Lexer<'a> {
    chars: Vec<char>,
    text: &'a str,
}

impl Lexer<'_> {
    fn number_at(&self, mut i: usize) -> Option<(f64, usize)> {
        let start = i;
        let c = &self.chars;
        while i < c.len() && c[i].is_ascii_digit() {
            i += 1;
        }
        if i < c.len() && c[i] == '.' {
            i += 1;
            while i < c.len() && c[i].is_ascii_digit() {
                i += 1;
            }
        }
        if i == start || (i == start + 1 && c[start] == '.') {
            return None;
        }
        // Exponent, only if digits follow (so `2em` isn't misread).
        if i < c.len() && (c[i] == 'e' || c[i] == 'E') {
            let mut j = i + 1;
            if j < c.len() && (c[j] == '+' || c[j] == '-') {
                j += 1;
            }
            if j < c.len() && c[j].is_ascii_digit() {
                while j < c.len() && c[j].is_ascii_digit() {
                    j += 1;
                }
                i = j;
            }
        }
        let s: String = c[start..i].iter().collect();
        s.parse().ok().map(|v| (v, i))
    }

    fn integer_at(&self, i: usize) -> Option<(f64, usize)> {
        let c = &self.chars;
        let mut j = i;
        while j < c.len() && c[j].is_ascii_digit() {
            j += 1;
        }
        (j > i).then(|| {
            let s: String = c[i..j].iter().collect();
            (s.parse().unwrap_or(0.0), j)
        })
    }

    /// `a/b` with integers.
    fn fraction_at(&self, i: usize) -> Option<(f64, usize)> {
        let (n, j) = self.integer_at(i)?;
        if self.chars.get(j) != Some(&'/') {
            return None;
        }
        let (d, k) = self.integer_at(j + 1)?;
        (d != 0.0).then_some((n / d, k))
    }

    /// A whole number and a fraction with no mark, `35 1/2` (in the context's unit, as a
    /// bare number is). Spaces, not `-`, join them: `10-1/2` stays arithmetic.
    fn mixed_at(&self, i: usize) -> Option<(f64, usize)> {
        let c = &self.chars;
        let (n, j) = self.integer_at(i)?;
        let mut k = j;
        while c.get(k) == Some(&' ') {
            k += 1;
        }
        if k == j {
            return None;
        }
        let (f, end) = self.fraction_at(k)?;
        Some((n + f, end))
    }

    /// Inches: `6"`, `6.5"`, `3/8"`, `6-1/2"`, `6 1/2"`. Returns inches and the end.
    fn inches_at(&self, i: usize) -> Option<(f64, usize)> {
        let c = &self.chars;
        let close = |j: usize| (c.get(j) == Some(&'"')).then_some(j + 1);
        if let Some((f, j)) = self.fraction_at(i)
            && let Some(end) = close(j)
        {
            return Some((f, end));
        }
        let (n, j) = self.number_at(i)?;
        if let Some(end) = close(j) {
            return Some((n, end));
        }
        // Whole inches then a fraction, joined by `-` or spaces.
        let mut k = j;
        if c.get(k) == Some(&'-') {
            k += 1;
        } else {
            while c.get(k) == Some(&' ') {
                k += 1;
            }
            if k == j {
                return None;
            }
        }
        let (f, m) = self.fraction_at(k)?;
        close(m).map(|end| (n + f, end))
    }

    /// A fraction below one, `1/2`: the only kind read as inches without a mark, so `5'-6/2`
    /// stays arithmetic.
    fn proper_fraction_at(&self, i: usize) -> Option<(f64, usize)> {
        self.fraction_at(i).filter(|&(f, _)| f < 1.0)
    }

    /// True if the term ends at `j`: only spaces, then the end, `+`, `-`, `)` or `,`.
    fn ends_term(&self, j: usize) -> bool {
        let c = &self.chars;
        let mut k = j;
        while c.get(k) == Some(&' ') {
            k += 1;
        }
        matches!(c.get(k), None | Some('+' | '-' | ')' | ','))
    }

    /// Inches after feet with no closing mark (#594): `6`, `6.5`, `1/2`, `6 1/2`, `6-1/2`,
    /// ending the term. Anything after them that makes arithmetic (`*`, `/`, `^`, a unit, a
    /// name, a mark) means they aren't inches: `5'-2*w`, `5'-1/n`, `5'-2^2` and `5'-6 in` keep
    /// reading as feet minus something, as they always have.
    fn bare_inches_at(&self, i: usize) -> Option<(f64, usize)> {
        let c = &self.chars;
        let (value, end) = if let Some(f) = self.proper_fraction_at(i) {
            f
        } else {
            let (n, j) = self.number_at(i)?;
            let mut k = j;
            if c.get(k) == Some(&'-') {
                k += 1;
            } else {
                while c.get(k) == Some(&' ') {
                    k += 1;
                }
            }
            match self.proper_fraction_at(k) {
                Some((f, m)) if k > j => (n + f, m),
                _ => (n, j),
            }
        };
        self.ends_term(end).then_some((value, end))
    }

    /// The word `w` at `i` (after any spaces), not run into more letters (a digit may follow,
    /// as in `5ft6in`): its end.
    fn word_at(&self, i: usize, w: &str) -> Option<usize> {
        let c = &self.chars;
        let mut k = i;
        while c.get(k) == Some(&' ') {
            k += 1;
        }
        let n = w.chars().count();
        let found = c.get(k..k + n)?.iter().copied().eq(w.chars());
        let more = c
            .get(k + n)
            .is_some_and(|ch| ch.is_ascii_alphabetic() || *ch == '_');
        (found && !more).then_some(k + n)
    }

    /// `5 ft 6 in`, `5ft 6 1/2in`: feet and inches spelled out, as one literal.
    fn feet_inches_words_at(&self, i: usize) -> Option<(f64, usize)> {
        let c = &self.chars;
        let (feet, j) = self.number_at(i)?;
        let after_ft = self.word_at(j, "ft")?;
        let mut k = after_ft;
        while c.get(k) == Some(&' ') {
            k += 1;
        }
        let (inches, m) = self
            .mixed_at(k)
            .or_else(|| self.proper_fraction_at(k))
            .or_else(|| self.number_at(k))?;
        let end = self.word_at(m, "in").or_else(|| self.word_at(m, "inch"))?;
        Some((feet * 12.0 + inches, end))
    }

    /// Feet with optional inches: `2'`, `1'-6"`, `1' 6 1/2"`, `5'-6`, `5 ft 6 in`, or inches
    /// alone.
    fn imperial_at(&self, i: usize) -> Option<(Quantity, usize)> {
        let c = &self.chars;
        if let Some((inches, end)) = self.feet_inches_words_at(i) {
            return Some((Quantity::length(inches * MM_PER_INCH), end));
        }
        if let Some((feet, j)) = self.number_at(i)
            && c.get(j) == Some(&'\'')
        {
            let after = j + 1;
            let mut k = after;
            if c.get(k) == Some(&'-') {
                k += 1;
            } else {
                while c.get(k) == Some(&' ') {
                    k += 1;
                }
            }
            if let Some((inches, end)) = self.inches_at(k).or_else(|| self.bare_inches_at(k)) {
                let total = feet * 12.0 + inches;
                return Some((Quantity::length(total * MM_PER_INCH), end));
            }
            return Some((Quantity::length(feet * 12.0 * MM_PER_INCH), after));
        }
        self.inches_at(i)
            .map(|(inches, end)| (Quantity::length(inches * MM_PER_INCH), end))
    }

    fn tokens(&self) -> Result<Vec<(Tok, usize, usize)>, ExprError> {
        let c = &self.chars;
        let mut out = Vec::new();
        let mut i = 0;
        while i < c.len() {
            let ch = c[i];
            let start = i;
            if ch.is_whitespace() {
                i += 1;
                continue;
            }
            if ch.is_ascii_digit() || (ch == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit))
            {
                if let Some((q, end)) = self.imperial_at(i) {
                    out.push((Tok::Literal(q), start, end));
                    i = end;
                } else if let Some((v, end)) = self.mixed_at(i) {
                    out.push((Tok::Num(v), start, end));
                    i = end;
                } else if let Some((v, end)) = self.number_at(i) {
                    out.push((Tok::Num(v), start, end));
                    i = end;
                } else {
                    return err(format!("bad number at `{}`", self.rest(i)));
                }
                continue;
            }
            if ch.is_ascii_alphabetic() || ch == '_' {
                while i < c.len() && (c[i].is_ascii_alphanumeric() || c[i] == '_') {
                    i += 1;
                }
                out.push((Tok::Ident(c[start..i].iter().collect()), start, i));
                continue;
            }
            let tok = match ch {
                '+' | '-' | '*' | '/' | '^' => Tok::Op(ch),
                '×' => Tok::Op('*'),
                '÷' => Tok::Op('/'),
                '(' => Tok::LParen,
                ')' => Tok::RParen,
                ',' => Tok::Comma,
                '\'' | '"' | '°' => Tok::Mark(ch),
                _ => return err(format!("unexpected `{ch}`")),
            };
            out.push((tok, start, i + 1));
            i += 1;
        }
        Ok(out)
    }

    fn rest(&self, i: usize) -> String {
        let s: String = self.chars[i..].iter().collect();
        if s.is_empty() { self.text.into() } else { s }
    }
}

// ----- Parser --------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum NodeKind {
    Value(Quantity),
    Var(String),
    Neg(Box<Node>),
    Bin(char, Box<Node>, Box<Node>),
    Call(String, Vec<Node>),
}

/// A node of the tree and where it came from: `start..end` are character offsets into the
/// parsed text, so [`evaluate_input`] can write a unit after an operand it read in the
/// context's unit. A parenthesised expression is the inner node with the parentheses in its
/// span and `paren` set.
#[derive(Clone, Debug, PartialEq)]
struct Node {
    kind: NodeKind,
    start: usize,
    end: usize,
    paren: bool,
    /// Levels from here to the deepest leaf (a leaf is 1); at most [`MAX_DEPTH`], so walking
    /// the tree recursively can't run out of stack.
    depth: usize,
}

impl NodeKind {
    /// The depth of a node of this kind: one more than its deepest child.
    fn depth(&self) -> usize {
        1 + match self {
            NodeKind::Value(_) | NodeKind::Var(_) => 0,
            NodeKind::Neg(a) => a.depth,
            NodeKind::Bin(_, a, b) => a.depth.max(b.depth),
            NodeKind::Call(_, args) => args.iter().map(|a| a.depth).max().unwrap_or(0),
        }
    }
}

/// A parsed expression.
#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    root: Node,
}

struct Parser {
    /// Tokens with their character spans.
    toks: Vec<(Tok, usize, usize)>,
    pos: usize,
    /// How many [`Parser::unary`] calls are open: every way the parser recurses passes
    /// through it, so this bounds the parser's own stack.
    nesting: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|(t, ..)| t)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).map(|(t, ..)| t.clone());
        self.pos += 1;
        t
    }

    /// A node spanning the tokens from `first` to the last one consumed. An error if it would
    /// make the tree deeper than [`MAX_DEPTH`].
    fn node(&self, kind: NodeKind, first: usize) -> Result<Node, ExprError> {
        let depth = kind.depth();
        if depth > MAX_DEPTH {
            return too_deep();
        }
        Ok(Node {
            kind,
            start: self.toks[first].1,
            end: self.toks[self.pos - 1].2,
            paren: false,
            depth,
        })
    }

    /// A node for the single token at `at`.
    fn leaf(&self, kind: NodeKind, at: usize) -> Node {
        Node {
            kind,
            start: self.toks[at].1,
            end: self.toks[at].2,
            paren: false,
            depth: 1,
        }
    }

    fn sum(&mut self) -> Result<Node, ExprError> {
        let first = self.pos;
        let mut left = self.product()?;
        while let Some(Tok::Op(op @ ('+' | '-'))) = self.peek().cloned() {
            self.pos += 1;
            let right = self.product()?;
            left = self.node(NodeKind::Bin(op, Box::new(left), Box::new(right)), first)?;
        }
        Ok(left)
    }

    /// The unit at `pos`, if any.
    fn unit_at(&self, pos: usize) -> Option<Quantity> {
        match self.toks.get(pos).map(|(t, ..)| t) {
            Some(Tok::Ident(name)) => unit(name),
            Some(Tok::Mark('\'')) => unit("ft"),
            Some(Tok::Mark('"')) => unit("in"),
            Some(Tok::Mark('°')) => unit("deg"),
            _ => None,
        }
    }

    /// `left` times the unit `u` at `pos` (consumed here), spanning from token `first`.
    fn times_unit(&mut self, left: Node, u: Quantity, first: usize) -> Result<Node, ExprError> {
        let unit = self.leaf(NodeKind::Value(u), self.pos);
        self.pos += 1;
        self.node(NodeKind::Bin('*', Box::new(left), Box::new(unit)), first)
    }

    fn product(&mut self) -> Result<Node, ExprError> {
        let first = self.pos;
        let mut left = self.unary()?;
        loop {
            // A unit applies to the product so far.
            if let Some(u) = self.unit_at(self.pos) {
                left = self.times_unit(left, u, first)?;
                continue;
            }
            let Some(Tok::Op(op @ ('*' | '/'))) = self.peek().cloned() else {
                break;
            };
            self.pos += 1;
            let right = self.unary()?;
            left = self.node(NodeKind::Bin(op, Box::new(left), Box::new(right)), first)?;
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Node, ExprError> {
        if self.nesting >= MAX_DEPTH {
            return too_deep();
        }
        self.nesting += 1;
        let node = self.signed();
        self.nesting -= 1;
        node
    }

    fn signed(&mut self) -> Result<Node, ExprError> {
        let first = self.pos;
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.pos += 1;
                let inner = self.unary()?;
                self.node(NodeKind::Neg(Box::new(inner)), first)
            }
            Some(Tok::Op('+')) => {
                self.pos += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Result<Node, ExprError> {
        let first = self.pos;
        let mut base = self.primary()?;
        // `3mm^2`: a unit right before `^` belongs to the base.
        if let Some(u) = self.unit_at(self.pos)
            && matches!(self.toks.get(self.pos + 1), Some((Tok::Op('^'), ..)))
        {
            base = self.times_unit(base, u, first)?;
        }
        if let Some(Tok::Op('^')) = self.peek() {
            self.pos += 1;
            let exp = self.unary()?;
            return self.node(NodeKind::Bin('^', Box::new(base), Box::new(exp)), first);
        }
        Ok(base)
    }

    fn primary(&mut self) -> Result<Node, ExprError> {
        let first = self.pos;
        match self.next() {
            Some(Tok::Num(v)) => Ok(self.leaf(NodeKind::Value(Quantity::number(v)), first)),
            Some(Tok::Literal(q)) => Ok(self.leaf(NodeKind::Value(q), first)),
            Some(Tok::LParen) => {
                let inner = self.sum()?;
                match self.next() {
                    Some(Tok::RParen) => Ok(Node {
                        paren: true,
                        ..self.node(inner.kind, first)?
                    }),
                    _ => err("missing `)`"),
                }
            }
            Some(Tok::Ident(name)) => {
                if let Some(Tok::LParen) = self.peek() {
                    if !FUNCTIONS.contains(&name.as_str()) {
                        return err(format!("unknown function `{name}`"));
                    }
                    self.pos += 1;
                    let mut args = Vec::new();
                    if let Some(Tok::RParen) = self.peek() {
                        self.pos += 1;
                    } else {
                        loop {
                            args.push(self.sum()?);
                            match self.next() {
                                Some(Tok::Comma) => {}
                                Some(Tok::RParen) => break,
                                _ => return err(format!("missing `)` after {name}(…")),
                            }
                        }
                    }
                    return self.node(NodeKind::Call(name, args), first);
                }
                if name == "pi" {
                    return Ok(self.leaf(NodeKind::Value(Quantity::number(PI)), first));
                }
                if unit(&name).is_some() {
                    return err(format!("`{name}` needs a number before it"));
                }
                Ok(self.leaf(NodeKind::Var(name), first))
            }
            Some(Tok::Op(op)) => err(format!("unexpected `{op}`")),
            Some(Tok::Mark(m)) => err(format!("unexpected `{m}`")),
            Some(Tok::RParen) => err("unexpected `)`"),
            Some(Tok::Comma) => err("unexpected `,`"),
            None => err("expression ends too soon"),
        }
    }
}

/// Parse an expression.
pub fn parse(text: &str) -> Result<Expr, ExprError> {
    let lexer = Lexer {
        chars: text.chars().collect(),
        text,
    };
    let toks = lexer.tokens()?;
    if toks.is_empty() {
        return err("empty expression");
    }
    let mut p = Parser {
        toks,
        pos: 0,
        nesting: 0,
    };
    let root = p.sum()?;
    if let Some(t) = p.peek() {
        return err(match t {
            Tok::Ident(name) => format!("unexpected `{name}`"),
            Tok::RParen => "unexpected `)`".into(),
            _ => "unexpected text after the expression".into(),
        });
    }
    Ok(Expr { root })
}

/// Look up a variable's value: `None` if there is no such variable.
pub type Lookup<'a> = dyn Fn(&str) -> Option<Result<Quantity, ExprError>> + 'a;

fn same_dim(op: &str, a: Quantity, b: Quantity) -> Result<(), ExprError> {
    if a.dim == b.dim {
        Ok(())
    } else {
        err(format!("can't {op} {} and {}", a.dim.name(), b.dim.name()))
    }
}

/// The units of a product (`sign` 1) or quotient (`sign` -1): an error past what a [`Dim`]
/// holds (`1mm^64 * 1mm^64`), rather than wrapping round.
fn combine_dims(a: Dim, b: Dim, sign: i16) -> Result<Dim, ExprError> {
    let add = |x: i8, y: i8| i8::try_from(i16::from(x) + sign * i16::from(y)).ok();
    match (add(a.length, b.length), add(a.angle, b.angle)) {
        (Some(length), Some(angle)) => Ok(Dim { length, angle }),
        _ => err("the units' powers are too large"),
    }
}

/// The units raised to the power `k`, if that is a whole power a [`Dim`] holds.
fn scale_dim(d: Dim, k: f64) -> Option<Dim> {
    let l = f64::from(d.length) * k;
    let a = f64::from(d.angle) * k;
    let int = |x: f64| {
        let r = x.round();
        ((x - r).abs() < 1e-9 && (f64::from(i8::MIN)..=f64::from(i8::MAX)).contains(&r))
            .then_some(r as i8)
    };
    Some(Dim {
        length: int(l)?,
        angle: int(a)?,
    })
}

/// A number for a message: in exponent form when very large or small, so `1mm^1e300` doesn't
/// answer with 301 digits.
fn short_number(v: f64) -> String {
    if v != 0.0 && !(1e-6..1e6).contains(&v.abs()) {
        format!("{v:e}")
    } else {
        format!("{v}")
    }
}

/// Radians for a trigonometric argument: angles, or plain numbers taken as degrees.
fn radians(q: Quantity, f: &str) -> Result<f64, ExprError> {
    match q.dim {
        d if d == Dim::ANGLE || d.is_none() => Ok(q.value.to_radians()),
        d => err(format!("{f}() takes an angle, not {}", d.name())),
    }
}

/// What an evaluation reads bare numbers in, and the operands it did that to.
struct EvalCtx {
    length: LengthFormat,
    /// Operands read in the context's unit, in text order.
    coerced: Vec<Coerced>,
}

/// An operand with no unit that was read in the context's unit, by its span in the text.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Coerced {
    start: usize,
    end: usize,
    /// The dimension it was read as (length or angle).
    dim: Dim,
    /// An operand under a binary operator (`60 + 10`, `2*30`) is parenthesised before the
    /// unit, as a whole result is (`(10*3) mm`), so the text reads as it evaluates.
    binary: bool,
}

/// Read a unitless operand in the context's unit when it meets a length or an angle: lengths
/// in `ctx.length`, angles in degrees (as a bare number alone is read). Records the operand
/// so the stored text can carry the unit. `None` when `q` keeps its dimension.
fn coerce(ctx: &mut EvalCtx, q: Quantity, node: &Node, to: Dim) -> Option<Quantity> {
    if !q.dim.is_none() {
        return None;
    }
    let value = if to == Dim::LENGTH {
        q.value * ctx.length.mm_per_unit()
    } else if to == Dim::ANGLE {
        q.value
    } else {
        return None;
    };
    ctx.coerced.push(Coerced {
        start: node.start,
        end: node.end,
        dim: to,
        binary: matches!(node.kind, NodeKind::Bin(..)) && !node.paren,
    });
    Some(Quantity { value, dim: to })
}

/// Functions whose arguments are like quantities (compared or combined, not multiplied), so
/// a bare number among lengths or angles is read in the context's unit.
const LIKE_ARGS: &[&str] = &["min", "max", "hypot", "atan2"];

impl Node {
    fn eval(&self, vars: &Lookup<'_>, ctx: &mut EvalCtx) -> Result<Quantity, ExprError> {
        Ok(match &self.kind {
            NodeKind::Value(q) => *q,
            NodeKind::Var(name) => match vars(name) {
                Some(r) => r?,
                None => return err(format!("unknown variable `{name}`")),
            },
            NodeKind::Neg(a) => {
                let q = a.eval(vars, ctx)?;
                Quantity {
                    value: -q.value,
                    ..q
                }
            }
            NodeKind::Bin(op, a, b) => {
                let (mut x, mut y) = (a.eval(vars, ctx)?, b.eval(vars, ctx)?);
                match op {
                    '+' | '-' => {
                        // A bare number added to a length or an angle is in the context's unit.
                        if x.dim != y.dim {
                            if let Some(q) = coerce(ctx, x, a, y.dim) {
                                x = q;
                            } else if let Some(q) = coerce(ctx, y, b, x.dim) {
                                y = q;
                            }
                        }
                        let adding = *op == '+';
                        same_dim(if adding { "add" } else { "subtract" }, x, y)?;
                        Quantity {
                            value: if adding {
                                x.value + y.value
                            } else {
                                x.value - y.value
                            },
                            dim: x.dim,
                        }
                    }
                    '*' => Quantity {
                        value: x.value * y.value,
                        dim: combine_dims(x.dim, y.dim, 1)?,
                    },
                    '/' => {
                        if y.value == 0.0 {
                            return err("division by zero");
                        }
                        Quantity {
                            value: x.value / y.value,
                            dim: combine_dims(x.dim, y.dim, -1)?,
                        }
                    }
                    _ => {
                        if !y.dim.is_none() {
                            return err("an exponent must be a plain number");
                        }
                        let Some(dim) = scale_dim(x.dim, y.value) else {
                            return err(format!(
                                "can't raise {} to the power {}",
                                x.dim.name(),
                                short_number(y.value)
                            ));
                        };
                        Quantity {
                            value: x.value.powf(y.value),
                            dim,
                        }
                    }
                }
            }
            NodeKind::Call(f, args) => {
                let mut values: Vec<Quantity> = args
                    .iter()
                    .map(|a| a.eval(vars, ctx))
                    .collect::<Result<_, _>>()?;
                // Like quantities: a bare number among lengths or angles is in the context's unit.
                if LIKE_ARGS.contains(&f.as_str())
                    && let Some(dim) = values.iter().map(|q| q.dim).find(|d| !d.is_none())
                {
                    for (q, node) in values.iter_mut().zip(args) {
                        if let Some(c) = coerce(ctx, *q, node, dim) {
                            *q = c;
                        }
                    }
                }
                call(f, &values)?
            }
        })
    }

    fn identifiers(&self, out: &mut Vec<String>) {
        match &self.kind {
            NodeKind::Value(_) => {}
            NodeKind::Var(name) => {
                if !out.contains(name) {
                    out.push(name.clone());
                }
            }
            NodeKind::Neg(a) => a.identifiers(out),
            NodeKind::Bin(_, a, b) => {
                a.identifiers(out);
                b.identifiers(out);
            }
            NodeKind::Call(_, args) => args.iter().for_each(|a| a.identifiers(out)),
        }
    }
}

fn call(f: &str, args: &[Quantity]) -> Result<Quantity, ExprError> {
    let arity = |n: usize| {
        if args.len() == n {
            Ok(())
        } else {
            err(format!(
                "{f}() takes {n} argument{}",
                if n == 1 { "" } else { "s" }
            ))
        }
    };
    let number = |q: Quantity| {
        if q.dim.is_none() {
            Ok(q.value)
        } else {
            err(format!("{f}() takes a plain number, not {}", q.dim.name()))
        }
    };
    Ok(match f {
        "sqrt" => {
            arity(1)?;
            let q = args[0];
            if q.value < 0.0 {
                return err("sqrt() of a negative value");
            }
            let Some(dim) = scale_dim(q.dim, 0.5) else {
                return err(format!("can't take the square root of {}", q.dim.name()));
            };
            Quantity {
                value: q.value.sqrt(),
                dim,
            }
        }
        "abs" => {
            arity(1)?;
            Quantity {
                value: args[0].value.abs(),
                ..args[0]
            }
        }
        "round" | "floor" | "ceil" => {
            arity(1)?;
            let v = number(args[0])?;
            Quantity::number(match f {
                "round" => v.round(),
                "floor" => v.floor(),
                _ => v.ceil(),
            })
        }
        "min" | "max" | "hypot" => {
            if args.is_empty() {
                return err(format!("{f}() needs arguments"));
            }
            for q in &args[1..] {
                same_dim(&format!("use {f}() on"), args[0], *q)?;
            }
            let values = args.iter().map(|q| q.value);
            let value = match f {
                "min" => values.fold(f64::INFINITY, f64::min),
                "max" => values.fold(f64::NEG_INFINITY, f64::max),
                _ => values.map(|v| v * v).sum::<f64>().sqrt(),
            };
            Quantity {
                value,
                dim: args[0].dim,
            }
        }
        "sin" | "cos" | "tan" => {
            arity(1)?;
            let r = radians(args[0], f)?;
            Quantity::number(match f {
                "sin" => r.sin(),
                "cos" => r.cos(),
                _ => r.tan(),
            })
        }
        "asin" | "acos" | "atan" => {
            arity(1)?;
            let v = number(args[0])?;
            if f != "atan" && !(-1.0..=1.0).contains(&v) {
                return err(format!("{f}() needs a value between -1 and 1"));
            }
            Quantity::angle(
                match f {
                    "asin" => v.asin(),
                    "acos" => v.acos(),
                    _ => v.atan(),
                }
                .to_degrees(),
            )
        }
        "atan2" => {
            arity(2)?;
            same_dim("use atan2() on", args[0], args[1])?;
            Quantity::angle(args[0].value.atan2(args[1].value).to_degrees())
        }
        _ => return err(format!("unknown function `{f}`")),
    })
}

impl Expr {
    /// Evaluate with variables from `vars`, reading a bare number added to a length in
    /// `length` (the module doc has the rule).
    pub fn eval(&self, vars: &Lookup<'_>, length: LengthFormat) -> Result<Quantity, ExprError> {
        self.eval_recording(vars, length).map(|(q, _)| q)
    }

    /// [`Expr::eval`], also returning the operands read in the context's unit.
    fn eval_recording(
        &self,
        vars: &Lookup<'_>,
        length: LengthFormat,
    ) -> Result<(Quantity, Vec<Coerced>), ExprError> {
        let mut ctx = EvalCtx {
            length,
            coerced: Vec::new(),
        };
        let q = self.root.eval(vars, &mut ctx)?;
        if q.value.is_finite() {
            Ok((q, ctx.coerced))
        } else {
            err("the result isn't a finite number")
        }
    }

    /// Variables the expression refers to, in order of first use.
    pub fn identifiers(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.root.identifiers(&mut out);
        out
    }

    /// True for a single number with no units (e.g. `12.5`).
    pub fn is_bare_number(&self) -> bool {
        matches!(self.root.kind, NodeKind::Value(q) if q.dim.is_none())
    }
}

/// Convert a quantity to a value of `kind` as dimensions store it (mm, degrees, plain). A
/// result without units is read in the context's unit: `default` for lengths, degrees for
/// angles.
pub fn to_kind(q: Quantity, kind: Kind, default: LengthFormat) -> Result<f64, ExprError> {
    match (kind, q.dim) {
        (Kind::Length, d) if d == Dim::LENGTH => Ok(q.value),
        (Kind::Length, d) if d.is_none() => Ok(q.value * default.mm_per_unit()),
        (Kind::Angle, d) if d == Dim::ANGLE => Ok(q.value),
        (Kind::Angle, d) if d.is_none() => Ok(q.value),
        (Kind::Number | Kind::YesNo, d) if d.is_none() => Ok(q.value),
        (kind, d) => err(format!("expected {}, got {}", kind.dim().name(), d.name())),
    }
}

/// A value of `kind` (mm, degrees, plain) as a quantity in base units.
pub fn from_kind(value: f64, kind: Kind) -> Quantity {
    match kind {
        Kind::Length => Quantity::length(value),
        Kind::Angle => Quantity::angle(value),
        Kind::Number | Kind::YesNo => Quantity::number(value),
    }
}

/// The result of evaluating typed input in a context.
#[derive(Clone, Debug, PartialEq)]
pub struct Evaluated {
    /// The value as stored for the kind (mm, degrees, plain).
    pub value: f64,
    /// The text to store: with the context's unit made explicit when the input had none, so
    /// changing the display unit later never changes the value.
    pub text: String,
    /// Variables the expression uses (empty for a constant).
    pub references: Vec<String>,
}

/// Evaluate typed input for a value of `kind`, reading bare numbers in `default`.
pub fn evaluate_input(
    text: &str,
    kind: Kind,
    default: LengthFormat,
    vars: &Lookup<'_>,
) -> Result<Evaluated, ExprError> {
    let text = text.trim();
    // A yes/no value typed as a word is kept as 1 or 0.
    let text = match crate::units::yes_no_word(text) {
        Some(yes) if kind == Kind::YesNo => {
            if yes {
                "1"
            } else {
                "0"
            }
        }
        _ => text,
    };
    let expr = parse(text)?;
    let (q, coerced) = expr.eval_recording(vars, default)?;
    let value = to_kind(q, kind, default)?;
    let text = with_units(text, &coerced, default);
    let unit = match kind {
        Kind::Length => default.symbol(),
        Kind::Angle => "deg",
        Kind::Number | Kind::YesNo => "",
    };
    let text = if q.dim.is_none() && !unit.is_empty() {
        if expr.is_bare_number() {
            format!("{text} {unit}")
        } else {
            format!("({text}) {unit}")
        }
    } else {
        text
    };
    Ok(Evaluated {
        value,
        text,
        references: expr.identifiers(),
    })
}

/// `text` with the unit written after each operand that was read in the context's unit
/// (`spacing + 60` → `spacing + 60 mm`), so the stored text keeps its value whatever the
/// display unit becomes. An operand under a binary operator is parenthesised first, as a whole
/// result is: `60 + 10 + spacing` → `(60 + 10) mm + spacing`, `spacing + 2*30` →
/// `spacing + (2*30) mm`. Spans can nest (`spacing + (spacing + 60) / spacing` reads `60` and
/// then the whole quotient), so they are written as a tree.
fn with_units(text: &str, coerced: &[Coerced], length: LengthFormat) -> String {
    if coerced.is_empty() {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut spans = coerced.to_vec();
    // By position, an outer span before the spans inside it.
    spans.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
    let mut out = String::new();
    write_spans(&chars, &spans, &mut 0, 0, chars.len(), length, &mut out);
    out
}

/// Write `chars[from..to]` to `out`, with every span from `spans[*next..]` that lies inside
/// it (they are sorted outer first) wrapped and followed by its unit.
fn write_spans(
    chars: &[char],
    spans: &[Coerced],
    next: &mut usize,
    from: usize,
    to: usize,
    length: LengthFormat,
    out: &mut String,
) {
    let mut last = from;
    while let Some(c) = spans.get(*next).copied()
        && c.start < to
    {
        *next += 1;
        out.extend(&chars[last..c.start]);
        if c.binary {
            out.push('(');
        }
        write_spans(chars, spans, next, c.start, c.end, length, out);
        if c.binary {
            out.push(')');
        }
        out.push(' ');
        out.push_str(if c.dim == Dim::LENGTH {
            length.symbol()
        } else {
            "deg"
        });
        last = c.end;
    }
    out.extend(&chars[last..to]);
}

/// Replace whole-word uses of variable `old` with `new` (for renaming a variable).
pub fn rename(text: &str, old: &str, new: &str) -> String {
    let lexer = Lexer {
        chars: text.chars().collect(),
        text,
    };
    let Ok(tokens) = lexer.tokens() else {
        return text.to_owned();
    };
    let mut out = String::new();
    let mut last = 0;
    for (i, (tok, start, end)) in tokens.iter().enumerate() {
        let is_call = matches!(tokens.get(i + 1), Some((Tok::LParen, ..)));
        if let Tok::Ident(name) = tok
            && name == old
            && !is_call
        {
            out.extend(&lexer.chars[last..*start]);
            out.push_str(new);
            last = *end;
        }
    }
    out.extend(&lexer.chars[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval_in(text: &str, length: LengthFormat) -> Result<Quantity, ExprError> {
        let vars = |name: &str| match name {
            "width" => Some(Ok(Quantity::length(120.0))),
            "spacing" => Some(Ok(Quantity::length(60.0))),
            "tilt" => Some(Ok(Quantity::angle(30.0))),
            "n" => Some(Ok(Quantity::number(4.0))),
            "broken" => Some(err("broken")),
            _ => None,
        };
        parse(text)?.eval(&vars, length)
    }

    fn eval(text: &str) -> Result<Quantity, ExprError> {
        eval_in(text, LengthFormat::Millimetre)
    }

    fn mm(text: &str) -> f64 {
        let q = eval(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(q.dim, Dim::LENGTH, "{text}");
        q.value
    }

    #[test]
    fn arithmetic_and_units() {
        assert_eq!(mm("1in + 3mm"), 28.4);
        assert_eq!(mm("width / 2 + 3 mm"), 63.0);
        assert_eq!(mm("2 * (10 mm + 5mm)"), 30.0);
        assert_eq!(mm("(1 + 2) cm"), 30.0);
        assert_eq!(mm("100/2 mm"), 50.0);
        assert_eq!(mm("1in + 100/2 mm"), 75.4);
        assert_eq!(mm("-2mm"), -2.0);
        assert_eq!(mm("sqrt(3mm^2 + 4mm^2)"), 5.0);
        assert_eq!(mm("hypot(3mm, 4mm)"), 5.0);
        assert_eq!(mm("max(width, 1m) - width"), 880.0);
        assert_eq!(mm("width / n"), 30.0);
        assert_eq!(mm("1.5e2 mm"), 150.0);
        assert_eq!(eval("2 + 3 * 4 ^ 2").unwrap(), Quantity::number(50.0));
        assert_eq!(eval("round(2.5)").unwrap(), Quantity::number(3.0));
    }

    #[test]
    fn imperial_literals() {
        let inch = MM_PER_INCH;
        assert_eq!(mm("2'"), 24.0 * inch);
        assert_eq!(mm("3\""), 3.0 * inch);
        assert_eq!(mm("1'6\""), 18.0 * inch);
        assert_eq!(mm("1'-6\""), 18.0 * inch);
        assert_eq!(mm("1' 6 1/2\""), 18.5 * inch);
        assert_eq!(mm("1'-6 1/2\""), 18.5 * inch);
        assert_eq!(mm("6-1/2\""), 6.5 * inch);
        assert_eq!(mm("6 1/2\""), 6.5 * inch);
        assert_eq!(mm("3/8\""), 0.375 * inch);
        assert_eq!(mm("2.5\""), 2.5 * inch);
        // With spaces around `-`, it's arithmetic.
        assert!((mm("2' - 6\"") - 18.0 * inch).abs() < 1e-12);
        // Not imperial: plain arithmetic.
        assert_eq!(eval("10-1/2").unwrap(), Quantity::number(9.5));
        // A whole number and a fraction, no mark: one number (inches, in an inch drawing).
        assert_eq!(eval("35 1/2").unwrap(), Quantity::number(35.5));
        assert_eq!(eval("2 * 35 1/2").unwrap(), Quantity::number(71.0));
        assert!((mm("1' + 1\"") - 13.0 * inch).abs() < 1e-12);
    }

    const EVERY_LENGTH_FORMAT: [LengthFormat; 7] = [
        LengthFormat::Millimetre,
        LengthFormat::Centimetre,
        LengthFormat::Metre,
        LengthFormat::Inch,
        LengthFormat::Foot,
        LengthFormat::Architectural,
        LengthFormat::FractionalInch,
    ];

    /// Feet then inches with no inch mark read as feet and inches in every display unit
    /// (#594), as Revit and AutoCAD read them.
    #[test]
    fn feet_and_inches_without_the_inch_mark() {
        let inch = MM_PER_INCH;
        let none = |_: &str| None;
        let cases: &[(&str, f64)] = &[
            ("5'-6", 66.0),
            ("5'6", 66.0),
            ("5' 6", 66.0),
            ("1'-6 1/2", 18.5),
            ("1'-6-1/2", 18.5),
            ("1'6.5", 18.5),
            ("2'-1/2", 24.5),
            ("5 ft 6 in", 66.0),
            ("5ft 6in", 66.0),
            ("5ft6in", 66.0),
            ("5 ft 6 1/2 inch", 66.5),
            ("(5'-6)", 66.0),
            ("-5'-6", -66.0),
        ];
        for length in EVERY_LENGTH_FORMAT {
            for (typed, inches) in cases {
                let q = eval_in(typed, length).unwrap_or_else(|e| panic!("{typed}: {e}"));
                assert_eq!(q.dim, Dim::LENGTH, "{typed} in {length:?}");
                assert!(
                    (q.value - inches * inch).abs() < 1e-9,
                    "{typed} in {length:?}: {} mm",
                    q.value
                );
                // Stored as typed: a literal needs no unit written after it.
                let r = evaluate_input(typed, Kind::Length, length, &none).unwrap();
                assert_eq!(r.text, *typed, "{typed} in {length:?}");
            }
        }
        // Inches still join the sum around them.
        assert!((mm("5'-6 + 1\"") - 67.0 * inch).abs() < 1e-9);
        assert!((mm("5'-6 - 2'") - 42.0 * inch).abs() < 1e-9);
        assert!((mm("max(5'-6, 1')") - 66.0 * inch).abs() < 1e-9);
    }

    /// Forms that saved text relies on keep the values they had before #594: after feet, a
    /// number followed by arithmetic, a unit, an improper fraction or a spaced `-` isn't inches.
    #[test]
    fn feet_then_arithmetic_keeps_its_old_reading() {
        let inch = MM_PER_INCH;
        let feet5 = 60.0 * inch;
        let cases: &[(&str, LengthFormat, f64)] = &[
            ("5'-2*width", LengthFormat::Millimetre, feet5 - 240.0),
            ("5'-6*n", LengthFormat::Millimetre, feet5 - 24.0),
            ("5'-6*n", LengthFormat::Inch, feet5 - 24.0 * inch),
            ("5'-1/n", LengthFormat::Millimetre, feet5 - 0.25),
            ("5'-2^2", LengthFormat::Millimetre, feet5 - 4.0),
            ("5'-2^2", LengthFormat::Inch, feet5 - 4.0 * inch),
            ("5'-6 in", LengthFormat::Millimetre, feet5 - 6.0 * inch),
            ("5'-6 in", LengthFormat::Inch, feet5 - 6.0 * inch),
            ("5'-6 mm", LengthFormat::Inch, feet5 - 6.0),
            ("5' - 6", LengthFormat::Millimetre, feet5 - 6.0),
            ("5' - 6", LengthFormat::Inch, feet5 - 6.0 * inch),
            ("5'-6/2", LengthFormat::Millimetre, feet5 - 3.0),
            ("5'-6'", LengthFormat::Millimetre, -12.0 * inch),
        ];
        for (typed, length, want) in cases {
            let q = eval_in(typed, *length).unwrap_or_else(|e| panic!("{typed}: {e}"));
            assert!(
                (q.value - want).abs() < 1e-9,
                "{typed} in {length:?}: {} mm, want {want}",
                q.value
            );
        }
        // Spelled-out feet with no inches, or feet times something, is arithmetic as before.
        assert!((mm("5 ft") - feet5).abs() < 1e-9);
        assert!((mm("5 ft * 2") - 2.0 * feet5).abs() < 1e-9);
        assert_eq!(
            eval("5 ft 6").unwrap_err().0,
            "unexpected text after the expression"
        );
    }

    /// Run `f` on a thread with a 1 MB stack, as a hostile file or paste might meet it on a
    /// small stack.
    fn on_small_stack(f: impl FnOnce() + Send + 'static) {
        std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(f)
            .unwrap()
            .join()
            .unwrap();
    }

    /// Over-long and over-deep text, and units raised past what they hold, are ordinary
    /// errors (#600): never a stack overflow, never a wrapped exponent.
    #[test]
    fn hostile_expressions_are_errors_not_crashes() {
        on_small_stack(|| {
            let n = 20_000;
            let deep = [
                format!("{}1{}", "(".repeat(n), ")".repeat(n)),
                format!("{}1", "-".repeat(n)),
                format!("{}1", "+".repeat(n)),
                format!("{}2", "2^".repeat(n)),
                format!("{}1", "1+".repeat(n)),
                format!("{}1", "1*".repeat(n)),
                format!("{}width", "width - ".repeat(n)),
                format!("{}n", "n*".repeat(n)),
                format!("{}1{}", "sqrt(".repeat(n), ")".repeat(n)),
                format!("{}1{}", "max(1, ".repeat(n), ")".repeat(n)),
                format!("{}1", "1 mm * ".repeat(n)),
            ];
            for text in &deep {
                let e = eval(text).unwrap_err().0;
                assert!(e.contains("too long or nests too deeply"), "{e}");
                let none = |_: &str| None;
                assert!(evaluate_input(text, Kind::Length, LengthFormat::Inch, &none).is_err());
                // Renaming walks tokens, not the tree: it still works on such text.
                assert!(!rename(text, "width", "w").contains("width"));
            }
            // Just inside the limit still parses and evaluates, on the same small stack.
            let at_limit = [
                format!(
                    "{}1{}",
                    "(".repeat(MAX_DEPTH - 1),
                    ")".repeat(MAX_DEPTH - 1)
                ),
                format!("{}1", "-".repeat(MAX_DEPTH - 1)),
                format!("{}1", "1+".repeat(MAX_DEPTH - 1)),
                format!("{}spacing", "spacing + ".repeat(MAX_DEPTH - 1)),
            ];
            for text in &at_limit {
                eval(text).unwrap_or_else(|e| panic!("{}…: {e}", &text[..20]));
            }
            let msg = |t: &str| eval(t).unwrap_err().0;
            assert_eq!(msg("1mm^64 * 1mm^64"), "the units' powers are too large");
            assert_eq!(
                msg("1 / 1mm^100 / 1mm^100"),
                "the units' powers are too large"
            );
            assert_eq!(msg("1mm^200"), "can't raise a length to the power 200");
            assert_eq!(
                msg("(1mm^100)^2"),
                "can't raise length^100·angle^0 to the power 2"
            );
            assert_eq!(msg("1mm^1e300"), "can't raise a length to the power 1e300");
            assert_eq!(eval("1mm^127").unwrap().dim.length, 127);
            assert_eq!(eval("1 / 1mm^64 / 1mm^64").unwrap().dim.length, -128);
        });
    }

    #[test]
    fn angles_and_trigonometry() {
        let q = eval("30deg").unwrap();
        assert_eq!(q.dim, Dim::ANGLE);
        assert_eq!(q.value, 30.0);
        assert!((eval("sin(30)").unwrap().value - 0.5).abs() < 1e-15);
        assert!((eval("sin(30°)").unwrap().value - 0.5).abs() < 1e-15);
        assert!((eval("cos(pi rad)").unwrap().value + 1.0).abs() < 1e-15);
        let a = eval("atan2(1mm, 1mm)").unwrap();
        assert_eq!(a.dim, Dim::ANGLE);
        assert!((to_kind(a, Kind::Angle, LengthFormat::Millimetre).unwrap() - 45.0).abs() < 1e-12);
    }

    #[test]
    fn errors_explain_themselves() {
        let msg = |t: &str| eval(t).unwrap_err().0;
        assert_eq!(msg("3mm^2 + 5"), "can't add an area and a number");
        assert_eq!(msg("5mm + 2deg"), "can't add a length and an angle");
        assert_eq!(msg("height * 2"), "unknown variable `height`");
        assert_eq!(msg("broken + 1"), "broken");
        assert_eq!(msg("frob(2)"), "unknown function `frob`");
        assert_eq!(msg("(1 + 2"), "missing `)`");
        assert_eq!(msg("1 / 0"), "division by zero");
        assert_eq!(msg("sqrt(2mm)"), "can't take the square root of a length");
        assert_eq!(msg("2 width"), "unexpected `width`");
        assert_eq!(msg(""), "empty expression");
        assert_eq!(msg("mm"), "`mm` needs a number before it");
        assert_eq!(msg("1 $"), "unexpected `$`");
    }

    #[test]
    fn input_is_read_in_the_context_unit_and_normalised() {
        let none = |_: &str| None;
        let r = evaluate_input("2", Kind::Length, LengthFormat::Inch, &none).unwrap();
        assert_eq!((r.value, r.text.as_str()), (2.0 * MM_PER_INCH, "2 in"));
        let r = evaluate_input("10*3", Kind::Length, LengthFormat::Millimetre, &none).unwrap();
        assert_eq!((r.value, r.text.as_str()), (30.0, "(10*3) mm"));
        let r = evaluate_input("1'6\"", Kind::Length, LengthFormat::Millimetre, &none).unwrap();
        assert_eq!(r.text, "1'6\"");
        let r = evaluate_input("45", Kind::Angle, LengthFormat::Millimetre, &none).unwrap();
        assert_eq!((r.value, r.text.as_str()), (45.0, "45 deg"));
        let r = evaluate_input("pi/4 rad", Kind::Angle, LengthFormat::Millimetre, &none).unwrap();
        assert!((r.value - 45.0).abs() < 1e-12);
        assert!(evaluate_input("3mm", Kind::Angle, LengthFormat::Millimetre, &none).is_err());
        let vars = |n: &str| (n == "w").then_some(Ok(Quantity::length(10.0)));
        let r = evaluate_input("w/2", Kind::Length, LengthFormat::Inch, &vars).unwrap();
        assert_eq!((r.value, r.references), (5.0, vec!["w".to_owned()]));
    }

    /// A bare number added to or taken from a length is in the context's unit (#241), as it
    /// is alone; beside an angle it is degrees; in a product it is a factor.
    #[test]
    fn bare_numbers_beside_lengths_follow_the_context_unit() {
        let inch = MM_PER_INCH;
        let in_inches = |t: &str| eval_in(t, LengthFormat::Inch).unwrap();
        assert_eq!(mm("spacing + 60"), 120.0);
        assert_eq!(
            in_inches("spacing + 60"),
            Quantity::length(60.0 + 60.0 * inch)
        );
        assert_eq!(in_inches("width + 2"), Quantity::length(120.0 + 2.0 * inch));
        assert_eq!(mm("10 + 5mm"), 15.0);
        assert_eq!(in_inches("10 + 5mm"), Quantity::length(10.0 * inch + 5.0));
        assert_eq!(mm("spacing - 10"), 50.0);
        assert_eq!(mm("60 - spacing"), 0.0);
        assert_eq!(mm("spacing + 2*5"), 70.0);
        assert_eq!(mm("spacing + n"), 64.0);
        // Products stay plain arithmetic.
        assert_eq!(eval("2 * 3").unwrap(), Quantity::number(6.0));
        assert_eq!(mm("spacing * 2"), 120.0);
        assert_eq!(mm("spacing * n"), 240.0);
        // Functions of like quantities read a bare number the same way.
        assert_eq!(mm("min(spacing, 50)"), 50.0);
        assert_eq!(mm("max(50, spacing)"), 60.0);
        assert_eq!(mm("hypot(spacing, 80)"), 100.0);
        let a = eval("atan2(spacing, 60)").unwrap();
        assert_eq!(a.dim, Dim::ANGLE);
        assert!((a.value - 45.0).abs() < 1e-12);
        // Angles: a bare number is degrees.
        assert_eq!(eval("tilt + 5").unwrap(), Quantity::angle(35.0));
        assert!((eval("sin(tilt + 60)").unwrap().value - 1.0).abs() < 1e-15);
        // Real mismatches still fail.
        let msg = |t: &str| eval(t).unwrap_err().0;
        assert_eq!(msg("5mm + 2deg"), "can't add a length and an angle");
        assert_eq!(msg("3mm^2 + 5"), "can't add an area and a number");
        assert_eq!(
            msg("spacing - 2deg"),
            "can't subtract a length and an angle"
        );
        assert_eq!(
            msg("min(spacing, 2deg)"),
            "can't use min() on a length and an angle"
        );
    }

    /// The stored text carries the unit a bare operand was read in, so it keeps its value
    /// whatever the display unit becomes, and evaluating it again changes nothing.
    #[test]
    fn coerced_operands_are_stored_with_their_unit() {
        let vars = |name: &str| match name {
            "spacing" => Some(Ok(Quantity::length(60.0))),
            "tilt" => Some(Ok(Quantity::angle(30.0))),
            "n" => Some(Ok(Quantity::number(4.0))),
            "a" | "b" => Some(Ok(Quantity::length(1.0))),
            _ => None,
        };
        let cases: &[(&str, &str, f64)] = &[
            ("spacing + 60", "spacing + 60 mm", 120.0),
            ("60 + spacing", "60 mm + spacing", 120.0),
            ("spacing - 2*5", "spacing - (2*5) mm", 50.0),
            ("spacing + 2*30", "spacing + (2*30) mm", 120.0),
            ("spacing + n", "spacing + n mm", 64.0),
            ("spacing + (10 + 20)", "spacing + (10 + 20) mm", 90.0),
            ("spacing + max(10, 20)", "spacing + max(10, 20) mm", 80.0),
            ("spacing + -5", "spacing + -5 mm", 55.0),
            ("spacing + 2^3", "spacing + (2^3) mm", 68.0),
            ("spacing + 35 1/2", "spacing + 35 1/2 mm", 95.5),
            ("max(spacing, 50)", "max(spacing, 50 mm)", 60.0),
            ("a + (b + 60)", "a + (b + 60 mm)", 62.0),
            ("(60 + 2) + spacing", "(60 + 2) mm + spacing", 122.0),
            // Operands under a binary operator are parenthesised, as a whole result is.
            ("60 + 10 + spacing", "(60 + 10) mm + spacing", 130.0),
            ("max(10 + 20, spacing)", "max((10 + 20) mm, spacing)", 60.0),
            // Nested: a sum read in the unit, inside a quotient read in it too.
            (
                "spacing + (spacing + 60) / spacing",
                "spacing + ((spacing + 60 mm) / spacing) mm",
                62.0,
            ),
            (
                "spacing + n * ((spacing + 60) / spacing)",
                "spacing + (n * ((spacing + 60 mm) / spacing)) mm",
                68.0,
            ),
            // Untouched: a factor, and text that already has its units.
            ("spacing * n", "spacing * n", 240.0),
            ("spacing + 60 mm", "spacing + 60 mm", 120.0),
        ];
        for (typed, stored, value) in cases {
            let r = evaluate_input(typed, Kind::Length, LengthFormat::Millimetre, &vars)
                .unwrap_or_else(|e| panic!("{typed}: {e}"));
            assert_eq!((r.text.as_str(), r.value), (*stored, *value), "{typed}");
            // Round trip: the same value in another display unit, and stable in this one.
            let again = evaluate_input(stored, Kind::Length, LengthFormat::Inch, &vars).unwrap();
            assert_eq!(
                (again.text.as_str(), again.value),
                (*stored, *value),
                "{stored} in inches"
            );
            let same =
                evaluate_input(stored, Kind::Length, LengthFormat::Millimetre, &vars).unwrap();
            assert_eq!(same.text, *stored, "{stored} again");
        }
        // Every case one level deeper, so its spans nest inside a read quotient: no panic,
        // the right value, and a stable text.
        for (typed, _, value) in cases {
            let deeper = format!("spacing + ({typed}) / spacing");
            let r = evaluate_input(&deeper, Kind::Length, LengthFormat::Millimetre, &vars)
                .unwrap_or_else(|e| panic!("{deeper}: {e}"));
            assert_eq!(r.value, 60.0 + value / 60.0, "{deeper}");
            let same = evaluate_input(&r.text, Kind::Length, LengthFormat::Inch, &vars)
                .unwrap_or_else(|e| panic!("{}: {e}", r.text));
            assert_eq!((same.text.as_str(), same.value), (r.text.as_str(), r.value));
        }
        // Inches, angles, and a bare operand inside a result that is itself bare.
        let r = evaluate_input("spacing + 2", Kind::Length, LengthFormat::Inch, &vars).unwrap();
        assert_eq!(
            (r.text.as_str(), r.value),
            ("spacing + 2 in", 60.0 + 2.0 * MM_PER_INCH)
        );
        let r = evaluate_input("tilt + 5", Kind::Angle, LengthFormat::Millimetre, &vars).unwrap();
        assert_eq!((r.text.as_str(), r.value), ("tilt + 5 deg", 35.0));
        let r = evaluate_input(
            "(spacing + 60) / spacing",
            Kind::Length,
            LengthFormat::Millimetre,
            &vars,
        )
        .unwrap();
        assert_eq!(
            (r.text.as_str(), r.value),
            ("((spacing + 60 mm) / spacing) mm", 2.0)
        );
        let same = evaluate_input(&r.text, Kind::Length, LengthFormat::Inch, &vars).unwrap();
        assert_eq!((same.text.as_str(), same.value), (r.text.as_str(), 2.0));
    }

    #[test]
    fn rename_and_names() {
        assert_eq!(
            rename("w + w2*w - max(w, 1)", "w", "width"),
            "width + w2*width - max(width, 1)"
        );
        assert!(valid_name("hole_d2").is_ok());
        assert!(valid_name("2x").is_err());
        assert!(valid_name("in").is_err());
        assert!(valid_name("sqrt").is_err());
        assert!(valid_name("a-b").is_err());
    }
}
