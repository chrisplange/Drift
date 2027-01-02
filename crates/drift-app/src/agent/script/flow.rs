//! Loops and conditions (`for`, `if`, `end`), `{…}` and `selection` (#683): worked out on the
//! script's lines before they are parsed, so that what is checked, run and explained is an
//! ordinary script with each turn of a loop written out.
//!
//! ```text
//! for i in 1..N
//!   rect post{i} 90 mm x 90 mm at (i-1)*S,0
//!   if i > 1
//!     dim post{i-1}.sw to post{i}.sw = S horizontal
//!   end
//! end
//! for c in selection
//!   horizontal c
//! end
//! ```
//!
//! Conditions and ranges go by the drawing's variables and the `let` lines before them, as
//! they are when the script runs: what a loop made doesn't follow them afterwards.

use std::collections::HashMap;

use drift_core::expr;
use drift_core::units::{Kind as VKind, Quantity};
use drift_core::{Document, EntityId, InstanceId, Variable, params};

use super::errors::ScriptError;
use web_time::Instant;

use super::lex::{Line, Tok, Token, tokens, with_unit};
use super::parse::{self, Stmt, VarKind};

type R<T> = Result<T, ScriptError>;

/// The most lines a script may come to with its loops written out, and turns its loops may
/// take: a slip in a range is an error at once. (What is within them and still takes long is
/// given up by the clock: see `LONGEST` in the script's module.)
const MOST_LINES: usize = 2000;
const MOST_TURNS: usize = 10_000;
/// How deep `for` and `if` may go in each other.
const MOST_DEEP: usize = 16;

/// Statements that take a list of names, where `selection` is all that is picked.
const LISTS: &[&str] = &[
    "parallel",
    "perpendicular",
    "equal",
    "collinear",
    "tangent",
    "concentric",
    "coincident",
    "horizontal",
    "vertical",
    "symmetric",
    "use",
    "block",
];

/// What the user has picked in Drift, by id.
#[derive(Clone, Debug, Default)]
pub(super) struct Picks {
    pub curves: Vec<EntityId>,
    pub points: Vec<EntityId>,
    pub copies: Vec<InstanceId>,
}

impl Picks {
    /// The ids `selection.<kind>` is; `selection` alone is the curves, or the points where no
    /// curve is picked.
    fn ids(&self, kind: Option<&str>) -> Vec<String> {
        let all = |ids: &[EntityId]| ids.iter().map(ToString::to_string).collect();
        match kind {
            Some("copies") => self.copies.iter().map(ToString::to_string).collect(),
            Some("points") => all(&self.points),
            None if self.curves.is_empty() => all(&self.points),
            _ => all(&self.curves),
        }
    }
}

/// A script's lines, with what belongs to a loop or condition in it.
enum Node {
    Line(Line),
    For {
        head: Line,
        body: Vec<Node>,
    },
    /// Each `if`, `else if` and `else` with its lines.
    If(Vec<(Line, Vec<Node>)>),
}

fn word(line: &Line, k: usize) -> Option<&str> {
    match &line.tokens.get(k)?.tok {
        Tok::Word(w) => Some(w),
        _ => None,
    }
}

fn err(line: &Line, message: impl Into<String>) -> ScriptError {
    ScriptError::new(line.number, &line.text, message).within(line.within.clone())
}

fn err_at(line: &Line, t: &Token, message: impl Into<String>) -> ScriptError {
    err(line, message).span(t.start, t.end)
}

/// The lines up to this block's `end` (or `else`), which is left in `rest`.
fn block(rest: &mut std::iter::Peekable<std::vec::IntoIter<Line>>, deep: usize) -> R<Vec<Node>> {
    let mut out = Vec::new();
    while let Some(line) = rest.peek() {
        match word(line, 0) {
            Some("end" | "else") => break,
            Some("for" | "if") if deep >= MOST_DEEP => {
                return Err(err(
                    line,
                    format!("`for` and `if` go at most {MOST_DEEP} deep in each other"),
                ));
            }
            _ => {}
        }
        let Some(line) = rest.next() else { break };
        match word(&line, 0) {
            Some("for") => {
                let body = block(rest, deep + 1)?;
                end(rest, &line)?;
                out.push(Node::For { head: line, body });
            }
            Some("if") => {
                let first = line.clone();
                let mut arms = vec![(line, block(rest, deep + 1)?)];
                while let Some(arm) = rest.next_if(|l| word(l, 0) == Some("else")) {
                    if arms.last().is_some_and(|(l, _)| is_last(l)) {
                        return Err(err(
                            &arm,
                            "nothing comes after `else` but its lines and `end`",
                        ));
                    }
                    if arm.tokens.len() > 1 && word(&arm, 1) != Some("if") {
                        return Err(err_at(
                            &arm,
                            &arm.tokens[1],
                            "`else` is a line of its own, or `else if` and a condition",
                        ));
                    }
                    arms.push((arm, block(rest, deep + 1)?));
                }
                end(rest, &first)?;
                out.push(Node::If(arms));
            }
            _ => out.push(Node::Line(line)),
        }
    }
    Ok(out)
}

/// Whether an arm of an `if` is its `else`.
fn is_last(line: &Line) -> bool {
    word(line, 0) == Some("else") && line.tokens.len() == 1
}

fn end(rest: &mut std::iter::Peekable<std::vec::IntoIter<Line>>, of: &Line) -> R<()> {
    let what = word(of, 0).unwrap_or_default().to_owned();
    match rest.next() {
        Some(l) if word(&l, 0) == Some("end") => match l.tokens.get(1) {
            Some(t) => Err(err_at(&l, t, "`end` is a line of its own")),
            None => Ok(()),
        },
        Some(l) => Err(err(
            &l,
            format!(
                "this `else` is in a `{what}` (line {}), not an `if`",
                of.number
            ),
        )),
        None => Err(err(of, format!("this `{what}` has no `end`"))
            .hint("close it with a line that says `end`")),
    }
}

/// The variables as they stand at a line: the drawing's, with the script's `let`s so far.
struct Vars {
    doc: Document,
    eval: params::Evaluation,
    /// The `let` lines that can't be worked out, by their variable.
    failed: HashMap<String, ScriptError>,
}

impl Vars {
    fn new(doc: &Document) -> Self {
        Self {
            eval: params::evaluate(doc),
            doc: doc.clone(),
            failed: HashMap::new(),
        }
    }

    /// What a `let` line does, as running it will. (One that fails is told of when it runs, or
    /// when a loop or condition goes by it.)
    fn set(&mut self, line: &Line, name: &str, text: &str, kind: Option<VarKind>) {
        let known = self.doc.variable_named(name);
        let kinds: &[VKind] = match (kind, known.and_then(|id| self.doc.variable(id))) {
            (Some(VarKind::Length), _) => &[VKind::Length],
            (Some(VarKind::Angle), _) => &[VKind::Angle],
            (Some(VarKind::Number), _) => &[VKind::Number],
            (None, Some(v)) => &[v.kind],
            (None, None) => &[VKind::Length, VKind::Angle, VKind::Number],
        };
        let unit = self.doc.units().length.symbol();
        let texts = [Some(text.to_owned()), with_unit(text, unit)];
        let found = kinds.iter().find_map(|k| {
            let read = |t: &String| params::evaluate_text(&self.doc, &self.eval, t, *k).ok();
            Some((*k, texts.iter().flatten().find_map(read)?.text))
        });
        let Some((kind, expr)) = found else {
            let why = params::evaluate_text(&self.doc, &self.eval, text, kinds[0]);
            let why = why.map_or_else(|e| e.0, |_| "it can't be worked out".into());
            let at = line.text.find(text).unwrap_or(0);
            // (Where it goes by one that failed before it, that is the one at fault.)
            let e = (self.blame(text))
                .unwrap_or_else(|| err(line, format!("`{text}`: {why}")).span(at, at + text.len()));
            self.failed.insert(name.to_owned(), e);
            return;
        };
        self.failed.remove(name);
        let done = match known {
            Some(id) => (self.doc.set_variable_kind(id, kind))
                .and_then(|()| self.doc.set_variable_expr(id, &expr)),
            None => self
                .doc
                .add_variable(Variable {
                    name: name.to_owned(),
                    expr,
                    kind,
                })
                .map(|_| ()),
        };
        if done.is_ok() {
            self.eval = params::evaluate(&self.doc);
        }
    }

    /// The `let` line that a value in `text` can't be worked out for, if that is why.
    fn blame(&self, text: &str) -> Option<ScriptError> {
        let names = expr::parse(text).ok()?.identifiers();
        names.iter().find_map(|n| self.failed.get(n).cloned())
    }

    fn value(&self, text: &str) -> Result<Quantity, String> {
        let units = self.doc.units().length;
        let parsed = expr::parse(text).map_err(|e| e.0)?;
        let lookup = |name: &str| {
            let id = self.doc.variable_named(name)?;
            let kind = self.doc.variable(id)?.kind;
            let value = self.eval.value(&self.doc, id)?;
            Some(value.map(|x| expr::from_kind(x, kind)))
        };
        let read = |e: &expr::Expr| e.eval(&lookup, units).map_err(|e| e.0);
        // (A plain number added to a length is in the drawing's unit, as in any value.)
        read(&parsed).or_else(
            |e| match with_unit(text, units.symbol()).map(|t| expr::parse(&t)) {
                Some(Ok(p)) => read(&p).map_err(|_| e),
                _ => Err(e),
            },
        )
    }

    /// `q` as a plain number: a length in the drawing's unit, as it is typed, and an area in
    /// that unit squared.
    fn plain(&self, q: Quantity) -> f64 {
        q.value / (self.doc.units().length.mm_per_unit()).powi(i32::from(q.dim.length))
    }
}

/// A number as it is written into a line.
fn written(x: f64) -> String {
    let r = (x * 1e9).round() / 1e9;
    format!("{}", if r == 0.0 { 0.0 } else { r })
}

struct Expander<'a> {
    source: &'a Document,
    /// The variables, worked out once a loop or condition asks; until then, the `let`s seen.
    vars: Option<Vars>,
    lets: Vec<(Line, String, String, Option<VarKind>)>,
    /// What is picked; or why there is no saying. None where the script has its own `selection`.
    picks: Option<Result<&'a Picks, &'a str>>,
    /// The names already given to what is picked, by a `use` line put in.
    used: Vec<&'static str>,
    /// The loops a line is in: their variables and what those are now.
    bound: Vec<(String, String)>,
    turns: usize,
    deadline: Instant,
    out: Vec<Line>,
}

/// `lines` with their loops and conditions worked out, for the drawing `doc`. `picks` is what
/// the user has picked, or why it isn't known.
pub(super) fn expand(
    lines: Vec<Line>,
    doc: &Document,
    picks: Result<&Picks, &str>,
    deadline: Instant,
) -> R<Vec<Line>> {
    let plain = |l: &Line| {
        !matches!(word(l, 0), Some("for" | "if" | "else" | "end"))
            && !(l.tokens.iter()).any(|t| match &t.tok {
                Tok::Sym('{') => true,
                Tok::Word(w) => w == "selection",
                _ => false,
            })
    };
    if lines.iter().all(plain) {
        return Ok(lines);
    }
    // (A script from before there was a `selection` may have one of its own.)
    let own = doc.variable_named("selection").is_some()
        || doc.blocks().any(|(_, b)| b.name == "selection")
        || lines.iter().any(|l| {
            let k = 1 + usize::from(word(l, 0) == Some("construction"));
            let names = !matches!(word(l, 0), Some(w) if LISTS[..10].contains(&w)
                || ["for", "if", "else", "fix", "midpoint", "on", "dim", "label", "hatch", "fill", "trim", "use", "explode", "values", "type", "save"].contains(&w));
            (names && word(l, k) == Some("selection"))
                || (word(l, 0) == Some("use") && word(l, l.tokens.len() - 1) == Some("selection"))
        });
    let mut rest = lines.into_iter().peekable();
    let nodes = block(&mut rest, 0)?;
    if let Some(line) = rest.next() {
        let what = word(&line, 0).unwrap_or_default().to_owned();
        return Err(err(
            &line,
            format!(
                "this `{what}` belongs to no `{}`",
                if what == "else" { "if" } else { "for` or `if" }
            ),
        ));
    }
    let mut e = Expander {
        source: doc,
        vars: None,
        lets: Vec::new(),
        picks: (!own).then_some(picks),
        used: Vec::new(),
        bound: Vec::new(),
        turns: 0,
        deadline,
        out: Vec::new(),
    };
    e.nodes(&nodes)?;
    Ok(e.out)
}

impl Expander<'_> {
    fn vars(&mut self) -> &Vars {
        let source = self.source;
        let vars = self.vars.get_or_insert_with(|| Vars::new(source));
        for (line, name, text, kind) in self.lets.drain(..) {
            vars.set(&line, &name, &text, kind);
        }
        vars
    }

    fn nodes(&mut self, nodes: &[Node]) -> R<()> {
        for node in nodes {
            if !self.bound.is_empty() && Instant::now() >= self.deadline {
                let (Node::Line(l) | Node::For { head: l, .. }) = node else {
                    let Node::If(arms) = node else { continue };
                    let l = &arms[0].0;
                    return Err(super::too_long(l.number, &l.text).within(self.within()));
                };
                return Err(super::too_long(l.number, &l.text).within(self.within()));
            }
            match node {
                Node::Line(line) => {
                    let line = self.written_out(line)?;
                    if word(&line, 0) == Some("let")
                        && let Ok(st) = parse::statement(&line)
                        && let Stmt::Let { name, value, kind } = st.stmt
                    {
                        self.lets.push((line.clone(), name, value.text, kind));
                    }
                    self.push(line)?;
                }
                Node::If(arms) => {
                    for (head, body) in arms {
                        if is_last(head) || self.holds(head)? {
                            self.nodes(body)?;
                            break;
                        }
                    }
                }
                Node::For { head, body } => self.repeat(head, body)?,
            }
        }
        Ok(())
    }

    fn push(&mut self, line: Line) -> R<()> {
        if self.out.len() >= MOST_LINES {
            return Err(err(
                &line,
                format!("with its loops written out the script is over {MOST_LINES} lines"),
            )
            .hint("use `array` for copies of one thing, or split the script"));
        }
        self.out.push(line);
        Ok(())
    }

    /// `for i in 1..N [by 2]`, or `for c in selection[.points|.curves|.copies]`.
    fn repeat(&mut self, head: &Line, body: &[Node]) -> R<()> {
        const HOW: &str = "write it as: for i in 1..N, or: for c in selection";
        let (Some(name), Some("in"), Some(_)) = (word(head, 1), word(head, 2), head.tokens.get(3))
        else {
            return Err(err(head, "this `for` can't be read").hint(HOW));
        };
        let taken = if parse::is_keyword(name) || parse::is_unit(name) || name == "selection" {
            Some("means something else in a script")
        } else if expr::valid_name(name).is_err() {
            Some("can't be a variable's name")
        } else if self.bound.iter().any(|(n, _)| n == name) {
            Some("is already the variable of the loop this one is in")
        } else if self.vars().doc.variable_named(name).is_some() {
            Some("is already a variable")
        } else {
            None
        };
        if let Some(why) = taken {
            return Err(err_at(head, &head.tokens[1], format!("`{name}` {why}"))
                .hint("choose another name for the loop's variable"));
        }
        let name = name.to_owned();
        let over = match self.picked(head, 3)? {
            Some(p) if p.end == head.tokens.len() && p.index.is_none() && !p.count => {
                self.some_picked(head, &p)?
            }
            _ => {
                let head = self.written_out(head)?;
                self.range(&head)?
            }
        };
        for value in over {
            self.turns += 1;
            if self.turns > MOST_TURNS {
                return Err(err(
                    head,
                    format!("the script's loops take over {MOST_TURNS} turns"),
                ));
            }
            self.bound.push((name.clone(), value));
            let done = self.nodes(body);
            self.bound.pop();
            done?;
        }
        Ok(())
    }

    /// The numbers of a written out `for i in a..b [by c]`.
    fn range(&mut self, head: &Line) -> R<Vec<String>> {
        let toks = &head.tokens;
        let Some(dots) = toks.iter().position(|t| t.tok == Tok::Sym('~')) else {
            return Err(err_at(
                head,
                &toks[3],
                "expected a range such as `1..N`, or `selection`",
            ));
        };
        let by = toks.iter().position(|t| t.tok == Tok::Word("by".into()));
        let from = self.number(head, 3, dots)?;
        let to = self.number(head, dots + 1, by.unwrap_or(toks.len()))?;
        let step = by
            .map(|k| self.number(head, k + 1, toks.len()))
            .transpose()?;
        let whole = |x: f64| (x - x.round()).abs() < 1e-9;
        if step.is_none() && !(whole(from) && whole(to)) {
            return Err(err_at(
                head,
                &toks[3],
                format!(
                    "{}..{} isn't a range of whole numbers",
                    written(from),
                    written(to)
                ),
            )
            .hint("say how far apart with `by`, as in 0..2.4 by 0.6"));
        }
        let step = step.unwrap_or(1.0);
        if step == 0.0 {
            return Err(err(head, "`by 0` gets nowhere"));
        }
        // (A range that ends before it starts has nothing in it: 2..N where N is 1.)
        let n = ((to - from) / step + 1e-9).floor();
        if n < 0.0 {
            return Ok(Vec::new());
        }
        if n >= MOST_TURNS as f64 {
            return Err(err(
                head,
                format!("a loop of {} turns is over {MOST_TURNS}", n + 1.0),
            ));
        }
        Ok((0..=n as usize)
            .map(|k| written(from + k as f64 * step))
            .collect())
    }

    /// The value written in tokens `a..b` of a line, as a plain number.
    fn number(&mut self, line: &Line, a: usize, b: usize) -> R<f64> {
        let q = self.quantity(line, a, b)?;
        Ok(self.vars().plain(q))
    }

    fn quantity(&mut self, line: &Line, a: usize, b: usize) -> R<Quantity> {
        let Some(toks) = line.tokens.get(a..b).filter(|t| !t.is_empty()) else {
            return Err(err(line, "a value is missing here").span(
                line.tokens.get(a).map_or(line.text.len(), |t| t.start),
                line.text.len(),
            ));
        };
        let (start, end) = (toks[0].start, toks[toks.len() - 1].end);
        let text = &line.text[start..end];
        match text {
            "yes" | "true" => return Ok(Quantity::number(1.0)),
            "no" | "false" => return Ok(Quantity::number(0.0)),
            _ => {}
        }
        let vars = self.vars();
        vars.value(text).map_err(|e| {
            if let Some(e) = vars.blame(text) {
                return e;
            }
            err(line, format!("`{text}`: {e}"))
                .span(start, end)
                .hint("a loop or condition goes by numbers, variables of the drawing, and `let` lines before it")
        })
    }

    /// Whether an `if` or `else if` line's condition holds. What is left to see once that is
    /// known isn't looked at, so `if i > 1 and …t{i-1}…` does as it says.
    fn holds(&mut self, head: &Line) -> R<bool> {
        let start = if word(head, 0) == Some("else") { 2 } else { 1 };
        let n = head.tokens.len();
        if start >= n {
            return Err(err(head, "`if` needs a condition, such as `if N > 3`"));
        }
        // `or` between groups of `and`.
        let (mut all, mut a) = (true, start);
        for k in start..=n {
            let joint = if k == n { Some("or") } else { word(head, k) };
            if !matches!(joint, Some("and" | "or")) {
                continue;
            }
            if a >= k {
                return Err(err(head, "a value is missing here").span(
                    head.tokens.get(a).map_or(head.text.len(), |t| t.start),
                    head.text.len(),
                ));
            }
            all = all && self.part_holds(head, a, k)?;
            a = k + 1;
            if joint == Some("or") {
                // (A group is done: it holds, or the next may.)
                if all && k < n {
                    // (What follows is at least there.)
                    return if a < n {
                        Ok(true)
                    } else {
                        Err(err(head, "a value is missing here"))
                    };
                }
                if k == n {
                    return Ok(all);
                }
                all = true;
            }
        }
        Ok(all)
    }

    /// Whether tokens `a..b` of a condition hold, a loop's variables written into them alone.
    fn part_holds(&mut self, head: &Line, a: usize, b: usize) -> R<bool> {
        let toks = head.tokens[a..b].to_vec();
        // (Where it stands in the line, for the marker under it.)
        let (from, to) = (toks[0].start, toks[toks.len() - 1].end);
        let blank = |s: &str| " ".repeat(s.len());
        let part = Line {
            text: format!("{}{}", blank(&head.text[..from]), &head.text[from..to]),
            tokens: toks,
            ..head.clone()
        };
        // (An error shows the whole line, with what is written into this part of it.)
        let whole = |mut e: ScriptError| {
            if e.line == head.number && e.source.len() >= from {
                let (a, b) = (&head.text[..from], &head.text[to..]);
                e.source = format!("{a}{}{b}", &e.source[from..]);
            }
            e
        };
        let line = self.written_out(&part).map_err(whole)?;
        let n = line.tokens.len();
        self.compared(&line, 0, n).map_err(whole)
    }

    /// One comparison, or a value that is yes unless it is 0.
    fn compared(&mut self, line: &Line, a: usize, b: usize) -> R<bool> {
        let sym = |k: usize| match line.tokens.get(k).map(|t| &t.tok) {
            Some(Tok::Sym(c)) if k < b && "<>=!".contains(*c) => Some(*c),
            _ => None,
        };
        let Some(k) = (a..b).find(|k| sym(*k).is_some()) else {
            return Ok(self.quantity(line, a, b)?.value != 0.0);
        };
        let (op, after) = match (sym(k), sym(k + 1)) {
            (Some('<'), Some('=')) => ("<=", k + 2),
            (Some('>'), Some('=')) => (">=", k + 2),
            (Some('='), Some('=')) => ("=", k + 2),
            (Some('!'), Some('=')) | (Some('<'), Some('>')) => ("!=", k + 2),
            (Some('<'), None) => ("<", k + 1),
            (Some('>'), None) => (">", k + 1),
            (Some('='), None) => ("=", k + 1),
            _ => {
                return Err(err_at(
                    line,
                    &line.tokens[k],
                    "expected one of < <= > >= = !=",
                ));
            }
        };
        if let Some(more) = (after..b).find(|k| sym(*k).is_some()) {
            return Err(err_at(
                line,
                &line.tokens[more],
                "one comparison at a time: join two with `and`",
            ));
        }
        let (x, y) = (self.quantity(line, a, k)?, self.quantity(line, after, b)?);
        // (A plain number is in the other's unit: the drawing's for a length, or degrees.)
        let (x, y) = if x.dim == y.dim {
            (x.value, y.value)
        } else if x.dim.is_none() || y.dim.is_none() {
            (self.vars().plain(x), self.vars().plain(y))
        } else {
            return Err(err_at(
                line,
                &line.tokens[k],
                "these two can't be compared: one is a length, the other isn't",
            ));
        };
        let same = (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0);
        Ok(match op {
            "<" => x < y && !same,
            "<=" => x < y || same,
            ">" => x > y && !same,
            ">=" => x > y || same,
            "=" => same,
            _ => !same,
        })
    }

    /// `line` with the loops' variables, `{…}` and `selection` written out.
    fn written_out(&mut self, line: &Line) -> R<Line> {
        // What goes in place of which bytes of the line, in order.
        let mut edits: Vec<(usize, usize, String)> = Vec::new();
        let toks = &line.tokens;
        let is = |k: usize, c: char| toks.get(k).is_some_and(|t| t.tok == Tok::Sym(c));
        let within = self.within();
        let here = Line {
            within: within.clone(),
            ..line.clone()
        };
        let mut k = 0;
        while k < toks.len() {
            let t = &toks[k];
            match &t.tok {
                Tok::Sym('{') => {
                    let Some(close) = (k + 1..toks.len()).find(|j| is(*j, '}')) else {
                        return Err(err_at(&here, t, "this `{` has no `}`"));
                    };
                    let end = toks[close].end;
                    // In a name (`t{i}`) it is part of the word, so never in brackets.
                    let glued = k > 0
                        && toks[k - 1].end == t.start
                        && matches!(toks[k - 1].tok, Tok::Word(_));
                    let text = self.braces(&here, t.end, toks[close].start)?;
                    if glued && !text.chars().all(|c| c.is_alphanumeric() || c == '_') {
                        return Err(err(&here, format!("`{text}` can't be part of a name"))
                            .span(t.start, end)
                            .hint("a name takes whole numbers from 0"));
                    }
                    edits.push((t.start, end, bracketed(text)));
                    k = close + 1;
                    continue;
                }
                Tok::Sym('[') if self.mentions(toks, k + 1, ']') => {
                    let close = (k + 1..toks.len()).find(|j| is(*j, ']')).unwrap_or(k + 1);
                    let text = self.braces(&here, t.end, toks[close].start)?;
                    edits.push((t.end, toks[close].start, text));
                    k = close + 1;
                    continue;
                }
                Tok::Word(w) if !(k > 0 && is(k - 1, '.') && toks[k - 1].end == t.start) => {
                    if let Some((_, v)) = self.bound.iter().find(|(n, _)| n == w) {
                        edits.push((t.start, t.end, bracketed(v.clone())));
                    } else if !names_other(toks, k)
                        && let Some(p) = self.picked(&here, k)?
                    {
                        let text = self.selected(&here, &p)?;
                        edits.push((t.start, toks[p.end - 1].end, text));
                        k = p.end;
                        continue;
                    }
                }
                Tok::Str(s) if s.contains('{') => {
                    // (Words in quotes keep their braces, unless a loop's variable is in some:
                    // then whatever has a value is written in.)
                    let mut found = Vec::new();
                    let mut at = t.start + 1;
                    while let Some(a) = line.text[at..t.end].find('{').map(|i| at + i) {
                        let Some(b) = line.text[a..t.end].find('}').map(|i| a + i) else {
                            break;
                        };
                        let inner = tokens(&line.text[a + 1..b]).unwrap_or_default();
                        found.push((a, b, self.mentions(&inner, 0, '}')));
                        at = b + 1;
                    }
                    if found.iter().any(|(.., of_loop)| *of_loop) {
                        for (a, b, of_loop) in found {
                            match self.braces(&here, a + 1, b) {
                                Ok(text) => edits.push((a, b + 1, text)),
                                Err(e) if of_loop => return Err(e),
                                Err(_) => {}
                            }
                        }
                    }
                }
                _ => {}
            }
            k += 1;
        }
        if edits.is_empty() {
            return Ok(here);
        }
        let mut text = String::new();
        let mut at = 0;
        for (a, b, new) in edits {
            text.push_str(&line.text[at..a]);
            text.push_str(&new);
            at = b;
        }
        text.push_str(&line.text[at..]);
        let tokens = tokens(&text).map_err(|(col, m)| {
            ScriptError::at(line.number, &text, col, m).within(within.clone())
        })?;
        Ok(Line {
            number: line.number,
            text,
            tokens,
            within,
        })
    }

    /// The loops' variables now, for errors.
    fn within(&self) -> Option<String> {
        let now: Vec<_> = self
            .bound
            .iter()
            .map(|(n, v)| format!("{n} = {v}"))
            .collect();
        (!now.is_empty()).then(|| now.join(", "))
    }

    /// Whether a loop's variable is among the tokens from `k` up to `close`.
    fn mentions(&self, toks: &[Token], k: usize, close: char) -> bool {
        (toks.iter().skip(k))
            .take_while(|t| t.tok != Tok::Sym(close))
            .any(|t| matches!(&t.tok, Tok::Word(w) if self.bound.iter().any(|(n, _)| n == w)))
    }

    /// What is between `{` and `}` (or `[` and `]`), at bytes `a..b` of the line: a loop's
    /// variable, or a value worked out.
    fn braces(&mut self, line: &Line, a: usize, b: usize) -> R<String> {
        let inner = line.text[a..b].trim();
        if let Some((_, v)) = self.bound.iter().find(|(n, _)| n == inner) {
            return Ok(v.clone());
        }
        let off = |m: String| err(line, m).span(a, b);
        let toks = tokens(&line.text[a..b]).map_err(|(_, m)| off(m))?;
        let sub = Line {
            text: line.text[a..b].to_owned(),
            tokens: toks,
            ..line.clone()
        };
        let mut text = String::new();
        let (mut at, mut k) = (0, 0);
        while let Some(t) = sub.tokens.get(k) {
            let (new, end) = match &t.tok {
                // (`[{i}]` is `[i]`.)
                Tok::Sym('{') => ("(".to_owned(), k + 1),
                Tok::Sym('}') => (")".to_owned(), k + 1),
                Tok::Word(w) => {
                    if let Some((_, v)) = self.bound.iter().find(|(n, _)| n == w) {
                        (bracketed(v.clone()), k + 1)
                    } else if let Some(p) =
                        self.picked(&sub, k).map_err(|e| off(e.message.clone()))?
                    {
                        let ids = self
                            .selected(&sub, &p)
                            .map_err(|e| off(e.message.clone()))?;
                        (ids, p.end)
                    } else {
                        k += 1;
                        continue;
                    }
                }
                _ => {
                    k += 1;
                    continue;
                }
            };
            text.push_str(&sub.text[at..t.start]);
            text.push_str(&new);
            at = sub.tokens[end - 1].end;
            k = end;
        }
        text.push_str(&sub.text[at..]);
        let vars = self.vars();
        let q = vars.value(text.trim()).map_err(|e| {
            (vars.blame(text.trim())).unwrap_or_else(|| off(format!("`{inner}`: {e}")))
        })?;
        Ok(written(vars.plain(q)))
    }

    /// The `selection[.points|.curves|.copies][.count|[k]]` that starts at token `k`, if one does.
    fn picked(&mut self, line: &Line, k: usize) -> R<Option<Picked>> {
        if self.picks.is_none() || word(line, k) != Some("selection") {
            return Ok(None);
        }
        let is = |k: usize, c: char| line.tokens.get(k).is_some_and(|t| t.tok == Tok::Sym(c));
        let mut p = Picked {
            kind: None,
            count: false,
            index: None,
            start: k,
            end: k + 1,
        };
        while is(p.end, '.') && !p.count {
            match word(line, p.end + 1) {
                Some("points") if p.kind.is_none() => p.kind = Some("points"),
                Some("curves") if p.kind.is_none() => p.kind = Some("curves"),
                Some("copies") if p.kind.is_none() => p.kind = Some("copies"),
                Some("count") => p.count = true,
                _ => {
                    return Err(err_at(
                        line,
                        &line.tokens[p.end],
                        "`selection` has .curves, .points, .copies, .count and [1], [2] …",
                    )
                    .hint("for a part of one that is picked: selection[1].start"));
                }
            }
            p.end += 2;
        }
        if is(p.end, '[') && !p.count {
            let Some(close) = (p.end + 1..line.tokens.len()).find(|j| is(*j, ']')) else {
                return Err(err_at(line, &line.tokens[p.end], "this `[` has no `]`"));
            };
            let (a, b) = (line.tokens[p.end].end, line.tokens[close].start);
            let n = self.braces(line, a, b)?;
            let Some(n) = n.parse::<usize>().ok().filter(|n| *n >= 1) else {
                return Err(err(line, "expected a number from 1, as in `selection[2]`").span(a, b));
            };
            p.index = Some(n);
            p.end = close + 1;
        }
        Ok(Some(p))
    }

    /// The ids `p` is; an error where there are none.
    fn some_picked(&self, line: &Line, p: &Picked) -> R<Vec<String>> {
        let at =
            |m: String| err(line, m).span(line.tokens[p.start].start, line.tokens[p.end - 1].end);
        let picks = match self.picks {
            Some(Ok(picks)) => picks,
            Some(Err(why)) => return Err(at(why.to_owned())),
            None => return Ok(Vec::new()),
        };
        let ids = picks.ids(p.kind);
        if ids.is_empty() && !p.count {
            let what = match p.kind {
                Some("copies") => "no block copy is",
                Some("points") => "no point is",
                Some(_) => "no curve is",
                None => "nothing a script can take is",
            };
            return Err(at(format!("{what} picked in Drift"))
                .hint("ask the user to pick it, then run the script again"));
        }
        Ok(ids)
    }

    /// What is written for `p`: a count, an id, the ids where the statement takes a list, or
    /// else a name for them all.
    fn selected(&mut self, line: &Line, p: &Picked) -> R<String> {
        let ids = self.some_picked(line, p)?;
        if p.count {
            return Ok(ids.len().to_string());
        }
        if let Some(n) = p.index {
            return ids.get(n - 1).cloned().ok_or_else(|| {
                err(
                    line,
                    format!("there is no [{n}]: {} picked in Drift", ids.len()),
                )
                .span(line.tokens[p.start].start, line.tokens[p.end - 1].end)
            });
        }
        if ids.len() == 1 || word(line, 0).is_some_and(|w| LISTS.contains(&w)) {
            return Ok(ids.join(" "));
        }
        let name = match p.kind {
            None => "selection",
            Some("points") => "selection_points",
            Some("curves") => "selection_curves",
            Some(_) => {
                return Err(err(line, "block copies are taken one at a time")
                    .span(line.tokens[p.start].start, line.tokens[p.end - 1].end)
                    .hint("for c in selection.copies, or selection.copies[1]"));
            }
        };
        if !self.used.contains(&name) {
            self.used.push(name);
            let text = format!("use {} as {name}", ids.join(" "));
            let tokens = tokens(&text).unwrap_or_default();
            self.push(Line {
                number: line.number,
                text,
                tokens,
                within: None,
            })?;
        }
        Ok(name.to_owned())
    }
}

/// Whether the word at `k` names a layer (`… on Walls`, at the end) or a block's value
/// (`with Width = 900 mm`), not geometry.
fn names_other(toks: &[Token], k: usize) -> bool {
    let is = |k: usize, w: &str| toks.get(k).is_some_and(|t| t.tok == Tok::Word(w.into()));
    let layer = k + 1 == toks.len() && k > 0 && is(k - 1, "on");
    let value = toks.get(k + 1).is_some_and(|t| t.tok == Tok::Sym('='))
        && (is(0, "values") || is(0, "place"));
    layer || value
}

/// `selection…` in a line.
struct Picked {
    kind: Option<&'static str>,
    count: bool,
    index: Option<usize>,
    /// Its tokens.
    start: usize,
    end: usize,
}

/// A number below 0 in brackets, so that it stays one value in an expression.
fn bracketed(text: String) -> String {
    if text.starts_with('-') {
        format!("({text})")
    } else {
        text
    }
}
