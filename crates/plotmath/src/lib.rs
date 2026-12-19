//! The Graph card app's mathematics: expressions in `x` as people write them (`2x^2 - 3`,
//! `sin x`, `√(x+1)`, `(x+1)(x-1)`, `y1(2x)`), worked out in radians or degrees; where a
//! function crosses zero, its highest and lowest points, where two meet, the area under one
//! and its slope; and the pixels of its graph, broken where it jumps (`tan x`, `1/x`). No
//! device calls, so it is tested on the PC.
//!
//! The app keeps its functions and window in `graph.txt`:
//!
//! ```text
//! y1 on sin(x)
//! y2 off x^2 - 2
//! window -10 10 -6 6
//! angle radians
//! grid yes
//! table 0 1
//! ```
#![no_std]

extern crate alloc;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[cfg(test)]
mod tests;

/// Functions kept: y1 to y6.
pub const FUNCS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Angle {
    Radians,
    Degrees,
}

// ---- Expressions ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Func {
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Asinh,
    Acosh,
    Atanh,
    Sqrt,
    Cbrt,
    Abs,
    Ln,
    Log,
    Log2,
    Exp,
    Floor,
    Ceil,
    Round,
    Sign,
}

/// Functions of two numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Func2 {
    Min,
    Max,
    Mod,
    /// `root(x, n)`: the n-th root (odd roots of negative numbers too).
    Root,
    /// `log(x, b)`: the logarithm to base b.
    LogBase,
}

const NAMES: &[(&str, Func)] = &[
    ("sin", Func::Sin),
    ("cos", Func::Cos),
    ("tan", Func::Tan),
    ("asin", Func::Asin),
    ("acos", Func::Acos),
    ("atan", Func::Atan),
    ("arcsin", Func::Asin),
    ("arccos", Func::Acos),
    ("arctan", Func::Atan),
    ("sinh", Func::Sinh),
    ("cosh", Func::Cosh),
    ("tanh", Func::Tanh),
    ("asinh", Func::Asinh),
    ("acosh", Func::Acosh),
    ("atanh", Func::Atanh),
    ("sqrt", Func::Sqrt),
    ("cbrt", Func::Cbrt),
    ("abs", Func::Abs),
    ("ln", Func::Ln),
    ("log", Func::Log),
    ("log2", Func::Log2),
    ("exp", Func::Exp),
    ("floor", Func::Floor),
    ("ceil", Func::Ceil),
    ("round", Func::Round),
    ("sign", Func::Sign),
];

const NAMES2: &[(&str, Func2)] = &[("min", Func2::Min), ("max", Func2::Max), ("mod", Func2::Mod), ("root", Func2::Root)];

/// The names a user may write, for a picker: functions, then constants.
pub const PICK: &[&str] = &[
    "sin(", "cos(", "tan(", "asin(", "acos(", "atan(", "sinh(", "cosh(", "tanh(", "√(", "cbrt(", "root(", "abs(", "ln(",
    "log(", "log2(", "exp(", "floor(", "ceil(", "round(", "sign(", "min(", "max(", "mod(", "π", "e", "^", "!",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    X,
    Neg(Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
    Fact(Box<Expr>),
    F1(Func, Box<Expr>),
    F2(Func2, Box<Expr>, Box<Expr>),
    /// Another function (0 for y1) of an expression (`x` when written alone).
    Ref(usize, Box<Expr>),
}

/// Why an expression could not be read, and where (in characters).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub at: usize,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    X,
    Const(f64),
    F1(Func),
    F2(Func2),
    Ref(usize),
    Open,
    Close,
    Comma,
    Op(char),
}

fn err<T>(at: usize, why: &str) -> Result<T, Error> {
    Err(Error { at, why: why.to_string() })
}

/// The words of a run of letters and digits: "xsin" is x, sin; "pix" is pi, x; "x2" is x, 2.
fn split_name(run: &str, at: usize, out: &mut Vec<(Tok, usize)>) -> Result<(), Error> {
    let lower = run.to_ascii_lowercase();
    let mut p = 0;
    while p < lower.len() {
        let rest = &lower[p..];
        if rest.as_bytes()[0].is_ascii_digit() {
            let n = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
            out.push((Tok::Num(rest[..n].parse().unwrap_or(0.0)), at + p));
            p += n;
            continue;
        }
        // the longest known name here
        let mut best: Option<(usize, Tok)> = None;
        let mut try_name = |name: &str, t: Tok| {
            if rest.starts_with(name) && best.as_ref().is_none_or(|(l, _)| name.len() > *l) {
                best = Some((name.len(), t));
            }
        };
        for (n, f) in NAMES {
            try_name(n, Tok::F1(*f));
        }
        for (n, f) in NAMES2 {
            try_name(n, Tok::F2(*f));
        }
        try_name("x", Tok::X);
        try_name("pi", Tok::Const(core::f64::consts::PI));
        try_name("e", Tok::Const(core::f64::consts::E));
        for k in 1..=FUNCS {
            try_name(&format!("y{}", k), Tok::Ref(k - 1));
        }
        match best {
            Some((n, t)) => {
                out.push((t, at + p));
                p += n;
            }
            None => {
                let word: String = rest.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
                return err(at + p, &format!("Unknown name \"{}\"", word));
            }
        }
    }
    Ok(())
}

fn lex(text: &str) -> Result<Vec<(Tok, usize)>, Error> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let at = i;
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit())) {
            let mut s = String::new();
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                s.push(chars[i]);
                i += 1;
            }
            // 1.5e3, but "2e" stays 2·e
            if i + 1 < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let mut j = i + 1;
                if chars[j] == '-' || chars[j] == '+' {
                    j += 1;
                }
                if chars.get(j).is_some_and(|d| d.is_ascii_digit()) {
                    s.push('e');
                    s.extend(&chars[i + 1..j]);
                    i = j;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        s.push(chars[i]);
                        i += 1;
                    }
                }
            }
            match s.parse::<f64>() {
                Ok(v) => out.push((Tok::Num(v), at)),
                Err(_) => return err(at, &format!("\"{}\" is not a number", s)),
            }
        } else if c.is_ascii_alphabetic() {
            let mut s = String::new();
            while i < chars.len() && chars[i].is_ascii_alphanumeric() {
                s.push(chars[i]);
                i += 1;
            }
            split_name(&s, at, &mut out)?;
        } else {
            i += 1;
            match c {
                '(' | '[' => out.push((Tok::Open, at)),
                ')' | ']' => out.push((Tok::Close, at)),
                ',' | ';' => out.push((Tok::Comma, at)),
                '+' | '-' | '*' | '/' | '^' | '!' => out.push((Tok::Op(c), at)),
                '−' | '–' => out.push((Tok::Op('-'), at)),
                '×' | '·' | '⋅' => out.push((Tok::Op('*'), at)),
                '÷' => out.push((Tok::Op('/'), at)),
                'π' => out.push((Tok::Const(core::f64::consts::PI), at)),
                '√' => out.push((Tok::F1(Func::Sqrt), at)),
                '∛' => out.push((Tok::F1(Func::Cbrt), at)),
                '²' | '³' => {
                    out.push((Tok::Op('^'), at));
                    out.push((Tok::Num(if c == '²' { 2.0 } else { 3.0 }), at));
                }
                _ => return err(at, &format!("\"{}\" is not used here", c)),
            }
        }
    }
    Ok(out)
}

struct Parser {
    toks: Vec<(Tok, usize)>,
    p: usize,
    end: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.p).map(|t| &t.0)
    }
    fn at(&self) -> usize {
        self.toks.get(self.p).map_or(self.end, |t| t.1)
    }
    fn is_op(&self, c: char) -> bool {
        self.peek() == Some(&Tok::Op(c))
    }
    /// Whether the next token starts a value (for "2x" and "(x+1)(x-1)").
    fn starts_value(&self) -> bool {
        matches!(self.peek(), Some(Tok::Num(_) | Tok::X | Tok::Const(_) | Tok::F1(_) | Tok::F2(_) | Tok::Ref(_) | Tok::Open))
    }

    fn expr(&mut self) -> Result<Expr, Error> {
        let mut a = self.term()?;
        loop {
            let op = if self.is_op('+') {
                Op::Add
            } else if self.is_op('-') {
                Op::Sub
            } else {
                return Ok(a);
            };
            self.p += 1;
            let b = self.term()?;
            a = Expr::Bin(op, Box::new(a), Box::new(b));
        }
    }

    fn term(&mut self) -> Result<Expr, Error> {
        let mut a = self.unary()?;
        loop {
            let op = if self.is_op('*') {
                self.p += 1;
                Op::Mul
            } else if self.is_op('/') {
                self.p += 1;
                Op::Div
            } else if self.starts_value() {
                Op::Mul // written next to each other
            } else {
                return Ok(a);
            };
            let b = self.unary()?;
            a = Expr::Bin(op, Box::new(a), Box::new(b));
        }
    }

    fn unary(&mut self) -> Result<Expr, Error> {
        if self.is_op('-') {
            self.p += 1;
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        if self.is_op('+') {
            self.p += 1;
            return self.unary();
        }
        self.power()
    }

    fn power(&mut self) -> Result<Expr, Error> {
        let base = self.postfix()?;
        if self.is_op('^') {
            self.p += 1;
            let exp = self.unary()?; // 2^-1, and 2^3^2 = 2^(3^2)
            return Ok(Expr::Bin(Op::Pow, Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }

    fn postfix(&mut self) -> Result<Expr, Error> {
        let mut a = self.primary()?;
        while self.is_op('!') {
            self.p += 1;
            a = Expr::Fact(Box::new(a));
        }
        Ok(a)
    }

    /// `( expr )`, its ')' checked.
    fn group(&mut self) -> Result<Expr, Error> {
        let open = self.at();
        self.p += 1;
        let e = self.expr()?;
        if self.peek() != Some(&Tok::Close) {
            return err(open, "A \")\" is missing");
        }
        self.p += 1;
        Ok(e)
    }

    /// A function's argument: in brackets, or the value written after it ("sin x").
    fn argument(&mut self) -> Result<Expr, Error> {
        if self.peek() == Some(&Tok::Open) {
            self.group()
        } else if self.starts_value() || self.is_op('-') {
            // "sin 2x" is sin(2x): the factors written next to it, up to another function
            let mut a = self.power_no_implicit()?;
            while self.starts_value() && !matches!(self.peek(), Some(Tok::F1(_) | Tok::F2(_))) {
                let b = self.power()?;
                a = Expr::Bin(Op::Mul, Box::new(a), Box::new(b));
            }
            Ok(a)
        } else {
            err(self.at(), "What is it of?")
        }
    }

    fn power_no_implicit(&mut self) -> Result<Expr, Error> {
        if self.is_op('-') {
            self.p += 1;
            return Ok(Expr::Neg(Box::new(self.power_no_implicit()?)));
        }
        self.power()
    }

    fn primary(&mut self) -> Result<Expr, Error> {
        let at = self.at();
        let Some(t) = self.peek().cloned() else {
            return err(at, if self.toks.is_empty() { "Write a function of x" } else { "Something is missing at the end" });
        };
        match t {
            Tok::Num(v) | Tok::Const(v) => {
                self.p += 1;
                Ok(Expr::Num(v))
            }
            Tok::X => {
                self.p += 1;
                Ok(Expr::X)
            }
            Tok::Open => self.group(),
            Tok::F1(f) => {
                self.p += 1;
                if f == Func::Log && self.peek() == Some(&Tok::Open) {
                    // log(x) or log(x, base)
                    let open = self.at();
                    self.p += 1;
                    let a = self.expr()?;
                    let e = if self.peek() == Some(&Tok::Comma) {
                        self.p += 1;
                        let b = self.expr()?;
                        Expr::F2(Func2::LogBase, Box::new(a), Box::new(b))
                    } else {
                        Expr::F1(Func::Log, Box::new(a))
                    };
                    if self.peek() != Some(&Tok::Close) {
                        return err(open, "A \")\" is missing");
                    }
                    self.p += 1;
                    return Ok(e);
                }
                Ok(Expr::F1(f, Box::new(self.argument()?)))
            }
            Tok::F2(f) => {
                self.p += 1;
                if self.peek() != Some(&Tok::Open) {
                    return err(at, "It takes two numbers: name(a, b)");
                }
                let open = self.at();
                self.p += 1;
                let a = self.expr()?;
                if self.peek() != Some(&Tok::Comma) {
                    return err(self.at(), "A \",\" and a second number are missing");
                }
                self.p += 1;
                let b = self.expr()?;
                if self.peek() != Some(&Tok::Close) {
                    return err(open, "A \")\" is missing");
                }
                self.p += 1;
                Ok(Expr::F2(f, Box::new(a), Box::new(b)))
            }
            Tok::Ref(k) => {
                self.p += 1;
                let arg = if self.peek() == Some(&Tok::Open) { self.group()? } else { Expr::X };
                Ok(Expr::Ref(k, Box::new(arg)))
            }
            Tok::Close => err(at, "A \")\" with no \"(\""),
            Tok::Comma => err(at, "A \",\" is only for two numbers: max(a, b)"),
            Tok::Op(c) => err(at, &format!("Something is missing before \"{}\"", c)),
        }
    }
}

/// Reads an expression in x.
pub fn parse(text: &str) -> Result<Expr, Error> {
    let toks = lex(text)?;
    let end = text.chars().count();
    let mut p = Parser { toks, p: 0, end };
    let e = p.expr()?;
    if p.p < p.toks.len() {
        let at = p.at();
        return match p.peek() {
            Some(Tok::Close) => err(at, "A \")\" with no \"(\""),
            Some(Tok::Comma) => err(at, "A \",\" is only for two numbers: max(a, b)"),
            _ => err(at, "This part is not understood"),
        };
    }
    Ok(e)
}

/// The functions an expression uses (y1 is 0).
pub fn uses(e: &Expr, out: &mut Vec<usize>) {
    match e {
        Expr::Num(_) | Expr::X => {}
        Expr::Neg(a) | Expr::Fact(a) | Expr::F1(_, a) => uses(a, out),
        Expr::Bin(_, a, b) | Expr::F2(_, a, b) => {
            uses(a, out);
            uses(b, out);
        }
        Expr::Ref(k, a) => {
            if !out.contains(k) {
                out.push(*k);
            }
            uses(a, out);
        }
    }
}

/// A function that uses itself through others (y1 = y2, y2 = y1), if any.
pub fn circular(fns: &[Option<Expr>]) -> Option<usize> {
    for start in 0..fns.len() {
        let mut seen = Vec::new();
        let mut todo = alloc::vec![start];
        while let Some(k) = todo.pop() {
            let mut next = Vec::new();
            if let Some(Some(e)) = fns.get(k) {
                uses(e, &mut next);
            }
            for n in next {
                if n == start {
                    return Some(start);
                }
                if !seen.contains(&n) {
                    seen.push(n);
                    todo.push(n);
                }
            }
        }
    }
    None
}

/// What expressions are worked out with.
pub struct Ctx<'a> {
    pub angle: Angle,
    /// The functions y1..y6, for `y1(...)` (None: not written, or not readable).
    pub fns: &'a [Option<Expr>],
}

/// The value at x: NaN where there is none (outside its domain, a function not written...).
pub fn eval(e: &Expr, x: f64, c: &Ctx) -> f64 {
    eval_in(e, x, c, 0)
}

fn factorial(v: f64) -> f64 {
    if v < 0.0 && libm::floor(v) == v {
        return f64::NAN;
    }
    if libm::floor(v) == v && v <= 170.0 {
        let mut p = 1.0;
        let mut k = 2.0;
        while k <= v {
            p *= k;
            k += 1.0;
        }
        return p;
    }
    libm::tgamma(v + 1.0)
}

/// a^b, with real odd roots of negative numbers (x^(1/3) of -8 is -2).
pub fn power(a: f64, b: f64) -> f64 {
    if a >= 0.0 || libm::floor(b) == b {
        return libm::pow(a, b);
    }
    for q in [3.0, 5.0, 7.0, 9.0] {
        let p = libm::round(b * q);
        if libm::fabs(b * q - p) < 1e-9 {
            let m = libm::pow(-a, b);
            return if libm::fmod(p, 2.0) == 0.0 { m } else { -m };
        }
    }
    f64::NAN
}

fn eval_in(e: &Expr, x: f64, c: &Ctx, depth: u32) -> f64 {
    if depth > 12 {
        return f64::NAN;
    }
    let ev = |e: &Expr| eval_in(e, x, c, depth);
    let rad = |v: f64| if c.angle == Angle::Degrees { v * core::f64::consts::PI / 180.0 } else { v };
    let deg = |v: f64| if c.angle == Angle::Degrees { v * 180.0 / core::f64::consts::PI } else { v };
    match e {
        Expr::Num(v) => *v,
        Expr::X => x,
        Expr::Neg(a) => -ev(a),
        Expr::Bin(op, a, b) => {
            let (a, b) = (ev(a), ev(b));
            match op {
                Op::Add => a + b,
                Op::Sub => a - b,
                Op::Mul => a * b,
                Op::Div => {
                    if b == 0.0 {
                        f64::NAN
                    } else {
                        a / b
                    }
                }
                Op::Pow => power(a, b),
            }
        }
        Expr::Fact(a) => factorial(ev(a)),
        Expr::F1(f, a) => {
            let v = ev(a);
            match f {
                Func::Sin => {
                    let s = libm::sin(rad(v));
                    // sin(180°) and sin(π) are 0, not 1e-16
                    if libm::fabs(s) < 1e-15 {
                        0.0
                    } else {
                        s
                    }
                }
                Func::Cos => {
                    let s = libm::cos(rad(v));
                    if libm::fabs(s) < 1e-15 {
                        0.0
                    } else {
                        s
                    }
                }
                Func::Tan => {
                    let r = rad(v);
                    if libm::fabs(libm::cos(r)) < 1e-15 {
                        f64::NAN
                    } else {
                        libm::tan(r)
                    }
                }
                Func::Asin => deg(libm::asin(v)),
                Func::Acos => deg(libm::acos(v)),
                Func::Atan => deg(libm::atan(v)),
                Func::Sinh => libm::sinh(v),
                Func::Cosh => libm::cosh(v),
                Func::Tanh => libm::tanh(v),
                Func::Asinh => libm::asinh(v),
                Func::Acosh => libm::acosh(v),
                Func::Atanh => libm::atanh(v),
                Func::Sqrt => libm::sqrt(v),
                Func::Cbrt => libm::cbrt(v),
                Func::Abs => libm::fabs(v),
                Func::Ln => {
                    if v <= 0.0 {
                        f64::NAN
                    } else {
                        libm::log(v)
                    }
                }
                Func::Log => {
                    if v <= 0.0 {
                        f64::NAN
                    } else {
                        libm::log10(v)
                    }
                }
                Func::Log2 => {
                    if v <= 0.0 {
                        f64::NAN
                    } else {
                        libm::log2(v)
                    }
                }
                Func::Exp => libm::exp(v),
                Func::Floor => libm::floor(v),
                Func::Ceil => libm::ceil(v),
                Func::Round => libm::round(v),
                Func::Sign => {
                    if v > 0.0 {
                        1.0
                    } else if v < 0.0 {
                        -1.0
                    } else {
                        0.0
                    }
                }
            }
        }
        Expr::F2(f, a, b) => {
            let (a, b) = (ev(a), ev(b));
            match f {
                Func2::Min => a.min(b),
                Func2::Max => a.max(b),
                Func2::Mod => {
                    if b == 0.0 {
                        f64::NAN
                    } else {
                        a - b * libm::floor(a / b)
                    }
                }
                Func2::Root => {
                    if b == 0.0 {
                        f64::NAN
                    } else {
                        power(a, 1.0 / b)
                    }
                }
                Func2::LogBase => {
                    if a <= 0.0 || b <= 0.0 || b == 1.0 {
                        f64::NAN
                    } else {
                        libm::log(a) / libm::log(b)
                    }
                }
            }
        }
        Expr::Ref(k, a) => {
            let arg = ev(a);
            match c.fns.get(*k) {
                Some(Some(f)) => eval_in(f, arg, c, depth + 1),
                _ => f64::NAN,
            }
        }
    }
}

// ---- Numbers shown ----

/// A number as short as it can be read: 6 significant digits, no trailing zeros, powers of
/// ten for the very large and very small; "-" for no value.
pub fn fmt(v: f64) -> String {
    fmt_digits(v, 6)
}

/// A number to `sig` significant digits (3 to 10), as [`fmt`] writes it.
pub fn fmt_digits(v: f64, sig: i32) -> String {
    let sig = sig.clamp(3, 10);
    if !v.is_finite() {
        return "-".to_string();
    }
    if v == 0.0 || libm::fabs(v) < 1e-12 {
        return "0".to_string();
    }
    let a = libm::fabs(v);
    if !(1e-4..1e7).contains(&a) {
        let e = libm::floor(libm::log10(a)) as i32;
        let m = v / libm::pow(10.0, e as f64);
        let (m, e) = if libm::fabs(libm::round(m * libm::pow(10.0, (sig - 2) as f64)) / libm::pow(10.0, (sig - 2) as f64)) >= 10.0 { (m / 10.0, e + 1) } else { (m, e) };
        return format!("{}E{}", trim(&format!("{:.*}", (sig - 2) as usize, m)), e);
    }
    let a = libm::round(a * libm::pow(10.0, (sig - 1 - libm::floor(libm::log10(a)) as i32) as f64))
        / libm::pow(10.0, (sig - 1 - libm::floor(libm::log10(a)) as i32) as f64);
    let digits = sig - (libm::floor(libm::log10(a)) as i32 + 1);
    let digits = digits.clamp(0, 10) as usize;
    let s = trim(&format!("{:.*}", digits, v));
    if s == "-0" {
        "0".to_string()
    } else {
        s
    }
}

fn trim(s: &str) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s.to_string()
    }
}

/// A step for grid lines and ticks: 1, 2 or 5 times a power of ten, giving at most `most`
/// steps across `range`.
pub fn nice_step(range: f64, most: f64) -> f64 {
    let raw = libm::fabs(range) / most.max(1.0);
    if raw <= 0.0 || !raw.is_finite() {
        return 1.0;
    }
    let p = libm::pow(10.0, libm::floor(libm::log10(raw)));
    for m in [1.0, 2.0, 5.0, 10.0] {
        if m * p >= raw {
            return m * p;
        }
    }
    10.0 * p
}

// ---- The window and the graph ----

/// The part of the plane shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub xmin: f64,
    pub xmax: f64,
    pub ymin: f64,
    pub ymax: f64,
}

impl View {
    /// x and y from -10 to 10, y fitted to the screen's shape when `h`/`w` given.
    pub fn standard(w: i32, h: i32) -> View {
        let ry = if w > 0 { 10.0 * h as f64 / w as f64 } else { 10.0 };
        View { xmin: -10.0, xmax: 10.0, ymin: -round_to(ry, 0.5), ymax: round_to(ry, 0.5) }
    }

    pub fn valid(&self) -> bool {
        self.xmin.is_finite() && self.xmax.is_finite() && self.ymin.is_finite() && self.ymax.is_finite() && self.xmax > self.xmin && self.ymax > self.ymin
    }

    /// The pixel column of x, in a graph `w` pixels wide (fractions kept).
    pub fn px(&self, x: f64, w: i32) -> f64 {
        (x - self.xmin) / (self.xmax - self.xmin) * (w - 1) as f64
    }
    pub fn py(&self, y: f64, h: i32) -> f64 {
        (self.ymax - y) / (self.ymax - self.ymin) * (h - 1) as f64
    }
    pub fn x_at(&self, px: f64, w: i32) -> f64 {
        self.xmin + px / (w - 1).max(1) as f64 * (self.xmax - self.xmin)
    }
    pub fn y_at(&self, py: f64, h: i32) -> f64 {
        self.ymax - py / (h - 1).max(1) as f64 * (self.ymax - self.ymin)
    }

    /// Zoomed by `f` (2: twice as close) about (cx, cy).
    pub fn zoom(&self, f: f64, cx: f64, cy: f64) -> View {
        View { xmin: cx - (cx - self.xmin) / f, xmax: cx + (self.xmax - cx) / f, ymin: cy - (cy - self.ymin) / f, ymax: cy + (self.ymax - cy) / f }
    }

    /// Moved by a drag of (dx, dy) pixels.
    pub fn pan(&self, dx: f64, dy: f64, w: i32, h: i32) -> View {
        let sx = dx / (w - 1).max(1) as f64 * (self.xmax - self.xmin);
        let sy = dy / (h - 1).max(1) as f64 * (self.ymax - self.ymin);
        View { xmin: self.xmin - sx, xmax: self.xmax - sx, ymin: self.ymin + sy, ymax: self.ymax + sy }
    }
}

fn round_to(v: f64, step: f64) -> f64 {
    libm::round(v / step) * step
}

/// A y range that shows the functions over [xmin, xmax]: their values without the few
/// that run away near asymptotes, with a margin; None when none has a value there.
pub fn fit_y(fs: &[&dyn Fn(f64) -> f64], xmin: f64, xmax: f64) -> Option<(f64, f64)> {
    let mut ys = Vec::new();
    for f in fs {
        for k in 0..=200 {
            let y = f(xmin + (xmax - xmin) * k as f64 / 200.0);
            if y.is_finite() {
                ys.push(y);
            }
        }
    }
    if ys.is_empty() {
        return None;
    }
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
    let cut = ys.len() / 50; // 2% at each end
    let (lo, hi) = (ys[cut], ys[ys.len() - 1 - cut]);
    if hi - lo < 1e-9 {
        let pad = libm::fabs(lo).max(1.0);
        return Some((lo - pad, hi + pad));
    }
    let pad = (hi - lo) * 0.08;
    Some((lo - pad, hi + pad))
}

/// A function's graph as lines in pixels (fractions kept; the app clips them to the
/// graph), broken where it has no value or jumps (an asymptote).
pub fn polylines(f: &dyn Fn(f64) -> f64, v: &View, w: i32, h: i32) -> Vec<Vec<(f64, f64)>> {
    let mut out: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut cur: Vec<(f64, f64)> = Vec::new();
    let mut prev: Option<(f64, f64)> = None; // (x, y)
    let lim = 4.0 * h as f64; // far outside is drawn as far outside
    for c in 0..w {
        let x = v.x_at(c as f64, w);
        let y = f(x);
        if !y.is_finite() {
            if cur.len() > 1 {
                out.push(core::mem::take(&mut cur));
            }
            cur.clear();
            prev = None;
            continue;
        }
        let py = v.py(y, h).clamp(-lim, lim + h as f64);
        if let Some((x0, y0)) = prev {
            let py0 = v.py(y0, h);
            if libm::fabs(py - py0) > h as f64 {
                // a steep stretch or a jump: it is joined only if halfway lies between
                let ym = f((x0 + x) / 2.0);
                let between = ym.is_finite() && ym >= y0.min(y) && ym <= y0.max(y);
                if !between {
                    if cur.len() > 1 {
                        out.push(core::mem::take(&mut cur));
                    }
                    cur.clear();
                }
            }
        }
        cur.push((c as f64, py));
        prev = Some((x, y));
    }
    if cur.len() > 1 {
        out.push(cur);
    } else if cur.len() == 1 {
        out.push(cur); // a single point
    }
    out
}

/// A line cut to the rectangle 0..w, 0..h (Liang-Barsky); None when it is all outside.
pub fn clip(x0: f64, y0: f64, x1: f64, y1: f64, w: f64, h: f64) -> Option<(f64, f64, f64, f64)> {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let mut t0: f64 = 0.0;
    let mut t1: f64 = 1.0;
    for (p, q) in [(-dx, x0), (dx, w - 1.0 - x0), (-dy, y0), (dy, h - 1.0 - y0)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
        }
    }
    if t0 > t1 {
        return None;
    }
    Some((x0 + t0 * dx, y0 + t0 * dy, x0 + t1 * dx, y0 + t1 * dy))
}

// ---- Finding things ----

const SAMPLES: usize = 400;

fn bisect(f: &dyn Fn(f64) -> f64, mut a: f64, mut b: f64) -> f64 {
    let mut fa = f(a);
    for _ in 0..100 {
        let m = (a + b) / 2.0;
        let fm = f(m);
        if fm == 0.0 || (b - a) <= 1e-15 * (1.0 + libm::fabs(m)) {
            return m;
        }
        if (fm < 0.0) == (fa < 0.0) {
            a = m;
            fa = fm;
        } else {
            b = m;
        }
    }
    (a + b) / 2.0
}

/// The x in [a, b] where `g` is lowest (golden section).
fn golden_min(g: &dyn Fn(f64) -> f64, mut a: f64, mut b: f64) -> f64 {
    let r = 0.618_033_988_749_895;
    let mut c = b - r * (b - a);
    let mut d = a + r * (b - a);
    let (mut gc, mut gd) = (g(c), g(d));
    for _ in 0..120 {
        if (b - a) <= 1e-13 * (1.0 + libm::fabs(a) + libm::fabs(b)) {
            break;
        }
        if gc < gd {
            b = d;
            d = c;
            gd = gc;
            c = b - r * (b - a);
            gc = g(c);
        } else {
            a = c;
            c = d;
            gc = gd;
            d = a + r * (b - a);
            gd = g(d);
        }
    }
    (a + b) / 2.0
}

fn samples(f: &dyn Fn(f64) -> f64, a: f64, b: f64) -> Vec<(f64, f64)> {
    (0..=SAMPLES).map(|k| a + (b - a) * k as f64 / SAMPLES as f64).map(|x| (x, f(x))).collect()
}

/// A number near a whole one, or a simple fraction of it, made exact (0.9999999 → 1).
fn tidy(x: f64, span: f64) -> f64 {
    let r = libm::round(x);
    if libm::fabs(x - r) < 1e-9 * span.max(1.0) {
        return r;
    }
    x
}

fn dedupe(mut xs: Vec<f64>, span: f64) -> Vec<f64> {
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(core::cmp::Ordering::Equal));
    xs.dedup_by(|a, b| libm::fabs(*a - *b) < span * 1e-7);
    xs
}

/// Where f is zero in [a, b], left to right (crossings and touchings; not jumps across
/// an asymptote).
pub fn zeros(f: &dyn Fn(f64) -> f64, a: f64, b: f64) -> Vec<f64> {
    let s = samples(f, a, b);
    let scale = s.iter().filter(|p| p.1.is_finite()).map(|p| libm::fabs(p.1)).fold(0.0, f64::max).max(1e-12);
    let span = b - a;
    let mut out = Vec::new();
    for i in 0..s.len() {
        let (x, y) = s[i];
        if !y.is_finite() {
            continue;
        }
        if y == 0.0 {
            out.push(x);
            continue;
        }
        if let Some(&(x1, y1)) = s.get(i + 1) {
            if y1.is_finite() && y1 != 0.0 && (y < 0.0) != (y1 < 0.0) {
                let r = bisect(f, x, x1);
                let fr = f(r);
                // a sign change across a jump leaves f large where it "crosses"
                if fr.is_finite() && libm::fabs(fr) <= 1e-6 * libm::fabs(y).max(libm::fabs(y1)).max(1.0) {
                    out.push(r);
                }
                continue;
            }
        }
        // touching zero without crossing: a low point of |f| that reaches 0
        if i > 0 && i + 1 < s.len() {
            let (y0, y2) = (s[i - 1].1, s[i + 1].1);
            if y0.is_finite() && y2.is_finite() && (y0 < 0.0) == (y < 0.0) && (y2 < 0.0) == (y < 0.0) && libm::fabs(y) <= libm::fabs(y0) && libm::fabs(y) < libm::fabs(y2) {
                let g = |t: f64| libm::fabs(f(t));
                let m = golden_min(&g, s[i - 1].0, s[i + 1].0);
                if g(m) <= 1e-10 * scale {
                    out.push(m);
                }
            }
        }
    }
    dedupe(out.into_iter().map(|x| tidy(x, span)).collect(), span)
}

/// The highest points (`highest`) or lowest points of f inside (a, b): (x, y), left to right.
pub fn extremes(f: &dyn Fn(f64) -> f64, a: f64, b: f64, highest: bool) -> Vec<(f64, f64)> {
    let sign = if highest { -1.0 } else { 1.0 };
    let g = |x: f64| {
        let y = f(x);
        if y.is_finite() {
            sign * y
        } else {
            f64::INFINITY
        }
    };
    let s: Vec<(f64, f64)> = samples(&g, a, b);
    let span = b - a;
    let mut out = Vec::new();
    for i in 1..s.len() - 1 {
        let (y0, y1, y2) = (s[i - 1].1, s[i].1, s[i + 1].1);
        if y1.is_finite() && y0.is_finite() && y2.is_finite() && y1 <= y0 && y1 <= y2 && (y1 < y0 || y1 < y2) {
            let m = golden_min(&g, s[i - 1].0, s[i + 1].0);
            let ym = f(m);
            // not the edge of a jump: neighbours close to it
            let near = libm::fabs(sign * ym - y1) <= (libm::fabs(y0 - y1) + libm::fabs(y2 - y1)) * 2.0 + 1e-12;
            if ym.is_finite() && near {
                out.push(tidy(m, span));
            }
        }
    }
    dedupe(out, span).into_iter().map(|x| (x, f(x))).collect()
}

/// Where f and g meet in [a, b]: (x, y).
pub fn meets(f: &dyn Fn(f64) -> f64, g: &dyn Fn(f64) -> f64, a: f64, b: f64) -> Vec<(f64, f64)> {
    let d = |x: f64| f(x) - g(x);
    zeros(&d, a, b).into_iter().map(|x| (x, f(x))).collect()
}

/// The area under f from a to b (below the axis counts against it): adaptive Simpson.
pub fn integral(f: &dyn Fn(f64) -> f64, a: f64, b: f64) -> f64 {
    fn simpson(_f: &dyn Fn(f64) -> f64, a: f64, b: f64, fa: f64, fm: f64, fb: f64) -> f64 {
        (b - a) / 6.0 * (fa + 4.0 * fm + fb)
    }
    #[allow(clippy::too_many_arguments)]
    fn step(f: &dyn Fn(f64) -> f64, a: f64, b: f64, fa: f64, fm: f64, fb: f64, whole: f64, eps: f64, depth: u32) -> f64 {
        let m = (a + b) / 2.0;
        let (lm, rm) = ((a + m) / 2.0, (m + b) / 2.0);
        let (flm, frm) = (f(lm), f(rm));
        let left = simpson(f, a, m, fa, flm, fm);
        let right = simpson(f, m, b, fm, frm, fb);
        let both = left + right;
        if depth == 0 || libm::fabs(both - whole) <= 15.0 * eps {
            return both + (both - whole) / 15.0;
        }
        step(f, a, m, fa, flm, fm, left, eps / 2.0, depth - 1) + step(f, m, b, fm, frm, fb, right, eps / 2.0, depth - 1)
    }
    if a == b {
        return 0.0;
    }
    let (fa, fb, fm) = (f(a), f(b), f((a + b) / 2.0));
    if !(fa.is_finite() && fb.is_finite() && fm.is_finite()) {
        return f64::NAN;
    }
    // in pieces, so a narrow bump is not missed
    let n = 16;
    let mut total = 0.0;
    for k in 0..n {
        let (x0, x1) = (a + (b - a) * k as f64 / n as f64, a + (b - a) * (k + 1) as f64 / n as f64);
        let (f0, f1, fmid) = (f(x0), f(x1), f((x0 + x1) / 2.0));
        let piece = step(f, x0, x1, f0, fmid, f1, simpson(f, x0, x1, f0, fmid, f1), 1e-10, 40);
        if !piece.is_finite() {
            return f64::NAN;
        }
        total += piece;
    }
    total
}

/// The slope of f at x (a five-point difference); NaN where it has none.
pub fn slope(f: &dyn Fn(f64) -> f64, x: f64) -> f64 {
    let h = 1e-3 * libm::fabs(x).max(1.0);
    let (a, b, c, d) = (f(x - 2.0 * h), f(x - h), f(x + h), f(x + 2.0 * h));
    let s = (a - 8.0 * b + 8.0 * c - d) / (12.0 * h);
    // a corner (|x| at 0): the two sides disagree
    let left = (f(x) - b) / h;
    let right = (c - f(x)) / h;
    if libm::fabs(left - right) > 1e-2 * (1.0 + libm::fabs(left) + libm::fabs(right)) {
        return f64::NAN;
    }
    s
}

// ---- The file ----

#[derive(Clone, Debug, PartialEq)]
pub struct Doc {
    /// The functions as written, and whether each is drawn.
    pub text: [String; FUNCS],
    pub on: [bool; FUNCS],
    pub view: View,
    pub angle: Angle,
    pub grid: bool,
    /// The table's first x and its step.
    pub table: (f64, f64),
}

impl Doc {
    pub fn new(w: i32, h: i32) -> Doc {
        Doc {
            text: Default::default(),
            on: [true; FUNCS],
            view: View::standard(w, h),
            angle: Angle::Radians,
            grid: false,
            table: (0.0, 1.0),
        }
    }
}

pub fn parse_doc(text: &str, w: i32, h: i32) -> Doc {
    let mut d = Doc::new(w, h);
    for line in text.lines() {
        let l = line.trim();
        let (k, rest) = l.split_once(' ').unwrap_or((l, ""));
        let nums: Vec<f64> = rest.split_whitespace().filter_map(|n| n.parse().ok()).collect();
        match k {
            "window" if nums.len() == 4 => {
                let v = View { xmin: nums[0], xmax: nums[1], ymin: nums[2], ymax: nums[3] };
                if v.valid() {
                    d.view = v;
                }
            }
            "angle" => d.angle = if rest.trim() == "degrees" { Angle::Degrees } else { Angle::Radians },
            "grid" => d.grid = rest.trim() == "yes",
            "table" if nums.len() == 2 && nums[1] != 0.0 => d.table = (nums[0], nums[1]),
            _ => {
                if let Some(n) = k.strip_prefix('y').and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..=FUNCS).contains(n)) {
                    let (state, f) = rest.split_once(' ').unwrap_or((rest, ""));
                    d.on[n - 1] = state != "off";
                    d.text[n - 1] = f.trim().to_string();
                }
            }
        }
    }
    d
}

pub fn doc_text(d: &Doc) -> String {
    let mut s = String::new();
    for k in 0..FUNCS {
        if !d.text[k].trim().is_empty() {
            s.push_str(&format!("y{} {} {}\n", k + 1, if d.on[k] { "on" } else { "off" }, d.text[k].trim()));
        }
    }
    let v = &d.view;
    s.push_str(&format!("window {} {} {} {}\n", v.xmin, v.xmax, v.ymin, v.ymax));
    s.push_str(if d.angle == Angle::Degrees { "angle degrees\n" } else { "angle radians\n" });
    s.push_str(if d.grid { "grid yes\n" } else { "grid no\n" });
    s.push_str(&format!("table {} {}\n", d.table.0, d.table.1));
    s
}
