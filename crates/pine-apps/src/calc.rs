//! Calculator: a key-by-key expression pad with a live answer, history and a
//! scientific row, plus `eval` for Joy ("what's 15% of 80").
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Calc {
    pub expr: String,
    /// The previous expression, shown small above the answer after "=".
    pub last: String,
    pub history: Vec<(String, String)>,
    pub sci: bool,
    #[serde(skip)]
    just_eval: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CalcView {
    pub expr: String,
    /// Live answer while typing, or the result after "=".
    pub preview: String,
    pub last: String,
    pub error: bool,
    pub sci: bool,
    pub history: Vec<(String, String)>,
}

const OPS: &[char] = &['+', '−', '×', '÷', '^'];

impl Calc {
    pub fn press(&mut self, key: &str) {
        let fresh = std::mem::take(&mut self.just_eval);
        match key {
            "C" | "AC" => { self.expr.clear(); self.last.clear() }
            "⌫" | "back" => { self.expr.pop(); }
            "sci" => { self.sci = !self.sci; self.just_eval = fresh }
            "=" => {
                if self.expr.is_empty() { return }
                match eval(&self.expr) {
                    Ok(v) => {
                        let r = format_num(v);
                        self.history.insert(0, (self.expr.clone(), r.clone()));
                        self.history.truncate(12);
                        self.last = format!("{} =", self.expr);
                        self.expr = r;
                        self.just_eval = true;
                    }
                    Err(_) => self.just_eval = false,
                }
            }
            "±" => {
                if let Some(inner) = self.expr.strip_prefix("−(").and_then(|e| e.strip_suffix(')')) {
                    self.expr = inner.to_string();
                } else if !self.expr.is_empty() {
                    self.expr = format!("−({})", self.expr);
                }
            }
            "clear-history" => self.history.clear(),
            k => {
                let k = match k { "-" => "−", "*" | "x" => "×", "/" => "÷", "sqrt" => "√", "pi" => "π", o => o };
                let is_op = k.len() <= 3 && k.chars().count() == 1 && OPS.contains(&k.chars().next().unwrap());
                if fresh && !is_op && k != "%" && k != "x²" { self.expr.clear(); self.last.clear() }
                if is_op {
                    // Replace a trailing operator instead of stacking them (but allow "×−").
                    if let Some(c) = self.expr.chars().last() {
                        if OPS.contains(&c) && !(k == "−" && c != '−') { self.expr.pop(); }
                    } else if k != "−" { return }
                    self.expr.push_str(k);
                } else if k == "x²" {
                    self.expr.push_str("^2");
                } else if ["sin", "cos", "tan", "ln", "log", "√"].contains(&k) {
                    self.expr.push_str(k);
                    self.expr.push('(');
                } else if k == "." {
                    // One decimal point per number.
                    let tail: String = self.expr.chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
                    if tail.contains('.') { return }
                    if tail.is_empty() { self.expr.push('0') }
                    self.expr.push('.');
                } else {
                    self.expr.push_str(k);
                }
            }
        }
    }

    pub fn view(&self) -> CalcView {
        let (preview, error) = if self.expr.is_empty() { ("0".into(), false) } else if self.just_eval {
            (self.expr.clone(), false)
        } else {
            match eval(&self.expr) {
                Ok(v) => (format_num(v), false),
                Err(_) if self.expr.ends_with(OPS) || self.expr.ends_with('(') => (String::new(), false),
                Err(e) => (e, true),
            }
        };
        CalcView { expr: if self.just_eval { String::new() } else { self.expr.clone() }, preview, last: self.last.clone(), error, sci: self.sci, history: self.history.clone() }
    }
}

pub fn format_num(v: f64) -> String {
    if v == 0.0 { return "0".into() }
    if v.fract() == 0.0 && v.abs() < 1e15 { return group(&format!("{}", v as i64)) }
    if v.abs() >= 1e15 || v.abs() < 1e-6 { return format!("{v:.6e}").replace("e", "×10^") }
    let s = format!("{:.10}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    match s.split_once('.') { Some((i, f)) => format!("{}.{f}", group(i)), None => group(s) }
}

fn group(int: &str) -> String {
    let (sign, digits) = if let Some(d) = int.strip_prefix('-') { ("−", d) } else { ("", int) };
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 { out.push(',') }
        out.push(c);
    }
    format!("{sign}{out}")
}

#[derive(Debug, Clone, PartialEq)]
enum Tok { Num(f64), Op(char), LP, RP, Id(String) }

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() || c == ',' && i > 0 && cs[i - 1].is_ascii_digit() { i += 1; continue }
        if c.is_ascii_digit() || c == '.' {
            let st = i;
            while i < cs.len() && (cs[i].is_ascii_digit() || cs[i] == '.' || cs[i] == ',' && cs.get(i + 1).is_some_and(char::is_ascii_digit)) { i += 1 }
            let n: String = cs[st..i].iter().filter(|c| **c != ',').collect();
            out.push(Tok::Num(n.parse().map_err(|_| format!("'{n}' isn't a number"))?));
            continue;
        }
        if c.is_alphabetic() && c != 'π' && c != '×' {
            let st = i;
            while i < cs.len() && cs[i].is_alphabetic() { i += 1 }
            let w: String = cs[st..i].iter().collect::<String>().to_lowercase();
            if w == "x" { out.push(Tok::Op('*')) } else if w == "of" { out.push(Tok::Op('*')) } else { out.push(Tok::Id(w)) }
            continue;
        }
        out.push(match c {
            '+' => Tok::Op('+'),
            '-' | '−' | '–' => Tok::Op('-'),
            '*' | '×' | '·' => Tok::Op('*'),
            '/' | '÷' => Tok::Op('/'),
            '^' => Tok::Op('^'),
            '%' => Tok::Op('%'),
            '!' => Tok::Op('!'),
            '√' => Tok::Id("sqrt".into()),
            'π' => Tok::Id("pi".into()),
            '(' | '[' => Tok::LP,
            ')' | ']' => Tok::RP,
            '=' | '?' => { i += 1; continue }
            o => return Err(format!("I don't know '{o}'")),
        });
        i += 1;
    }
    Ok(out)
}

struct P { t: Vec<Tok>, i: usize }

impl P {
    fn peek(&self) -> Option<&Tok> { self.t.get(self.i) }
    fn eat(&mut self, t: &Tok) -> bool { if self.peek() == Some(t) { self.i += 1; true } else { false } }

    /// sum := term (('+'|'-') term)*   with "200 + 10%" meaning 220.
    fn sum(&mut self) -> Result<f64, String> {
        let (mut v, _) = self.term()?;
        loop {
            let op = match self.peek() { Some(Tok::Op(c @ ('+' | '-'))) => *c, _ => return Ok(v) };
            self.i += 1;
            let (r, pct) = self.term()?;
            let r = if pct { v * r } else { r };
            v = if op == '+' { v + r } else { v - r };
        }
    }

    /// term := unary (('*'|'/'|implicit) unary)*; returns whether it was a lone percentage.
    fn term(&mut self) -> Result<(f64, bool), String> {
        let (mut v, mut pct) = self.unary()?;
        loop {
            match self.peek() {
                Some(Tok::Op('*')) => { self.i += 1; v *= self.unary()?.0 }
                Some(Tok::Op('/')) => {
                    self.i += 1;
                    let d = self.unary()?.0;
                    if d == 0.0 { return Err("Can't divide by zero".into()) }
                    v /= d
                }
                Some(Tok::LP | Tok::Id(_) | Tok::Num(_)) => v *= self.unary()?.0,
                _ => return Ok((v, pct)),
            }
            pct = false;
        }
    }

    fn unary(&mut self) -> Result<(f64, bool), String> {
        if self.eat(&Tok::Op('-')) { let (v, p) = self.unary()?; return Ok((-v, p)) }
        if self.eat(&Tok::Op('+')) { return self.unary() }
        self.power()
    }

    fn power(&mut self) -> Result<(f64, bool), String> {
        let (b, pct) = self.postfix()?;
        if self.eat(&Tok::Op('^')) { let e = self.unary()?.0; return Ok((b.powf(e), false)) }
        Ok((b, pct))
    }

    fn postfix(&mut self) -> Result<(f64, bool), String> {
        let mut v = self.primary()?;
        let mut pct = false;
        loop {
            if self.eat(&Tok::Op('%')) { v /= 100.0; pct = true; continue }
            if self.eat(&Tok::Op('!')) {
                if v < 0.0 || v.fract() != 0.0 || v > 170.0 { return Err("Factorial needs a whole number up to 170".into()) }
                v = (1..=v as u64).map(|x| x as f64).product();
                continue;
            }
            return Ok((v, pct));
        }
    }

    fn primary(&mut self) -> Result<f64, String> {
        match self.t.get(self.i).cloned() {
            Some(Tok::Num(n)) => { self.i += 1; Ok(n) }
            Some(Tok::LP) => {
                self.i += 1;
                let v = self.sum()?;
                self.eat(&Tok::RP); // a missing ")" at the end is fine
                Ok(v)
            }
            Some(Tok::Id(id)) => {
                self.i += 1;
                match id.as_str() {
                    "pi" => return Ok(std::f64::consts::PI),
                    "e" => return Ok(std::f64::consts::E),
                    _ => {}
                }
                let x = if self.peek() == Some(&Tok::LP) { self.primary()? } else { self.power()?.0 };
                let deg = x.to_radians();
                Ok(match id.as_str() {
                    "sqrt" | "root" => { if x < 0.0 { return Err("No square root of a negative number".into()) } x.sqrt() }
                    // Degrees, like a pocket calculator.
                    "sin" => round_trig(deg.sin()),
                    "cos" => round_trig(deg.cos()),
                    "tan" => round_trig(deg.tan()),
                    "ln" => { if x <= 0.0 { return Err("ln needs a positive number".into()) } x.ln() }
                    "log" => { if x <= 0.0 { return Err("log needs a positive number".into()) } x.log10() }
                    "abs" => x.abs(),
                    other => return Err(format!("I don't know '{other}'")),
                })
            }
            Some(Tok::RP) => Err("Unexpected ')'".into()),
            Some(Tok::Op(c)) => Err(format!("Unexpected '{c}'")),
            None => Err("Incomplete".into()),
        }
    }
}

fn round_trig(v: f64) -> f64 { let r = (v * 1e12).round() / 1e12; if r == -0.0 { 0.0 } else { r } }

/// Evaluate an expression: + − × ÷ ^ % ! ( ), sqrt/√, sin/cos/tan (degrees), ln, log, π, e.
pub fn eval(s: &str) -> Result<f64, String> {
    let t = lex(s)?;
    if t.is_empty() { return Err("Nothing to calculate".into()) }
    let mut p = P { t, i: 0 };
    let v = p.sum()?;
    if p.i != p.t.len() { return Err("That doesn't look like math".into()) }
    if v.is_nan() { return Err("Not a number".into()) }
    if v.is_infinite() { return Err("Too big".into()) }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn math() {
        assert_eq!(eval("2+3×4").unwrap(), 14.0);
        assert_eq!(eval("(2+3)*4").unwrap(), 20.0);
        assert_eq!(eval("200+10%").unwrap(), 220.0);
        assert_eq!(eval("15% of 80").unwrap(), 12.0);
        assert_eq!(eval("2^10").unwrap(), 1024.0);
        assert_eq!(eval("−3^2").unwrap(), -9.0);
        assert_eq!(eval("√(16)+sin(30)").unwrap(), 4.5);
        assert_eq!(eval("2π").unwrap(), 2.0 * std::f64::consts::PI);
        assert_eq!(eval("5!").unwrap(), 120.0);
        assert_eq!(eval("1,250 * 2").unwrap(), 2500.0);
        assert!(eval("1/0").is_err());
        assert!(eval("hello").is_err());
        assert_eq!(format_num(1234567.5), "1,234,567.5");
        assert_eq!(format_num(0.1 + 0.2), "0.3");
        assert_eq!(format_num(-42.0), "−42");
    }

    #[test]
    fn keypad() {
        let mut c = Calc::default();
        for k in ["1", "2", "+", "×", "3", "="] { c.press(k) }
        assert_eq!(c.view().preview, "36");
        c.press("+"); c.press("4");
        assert_eq!(c.view().preview, "40");
        c.press("C");
        for k in [".", "5", ".", "5"] { c.press(k) }
        assert_eq!(c.expr, "0.55");
        c.press("=");
        c.press("7");
        assert_eq!(c.expr, "7", "typing a digit after = starts over");
    }
}
