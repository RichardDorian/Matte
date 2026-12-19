//! A catalogue's plural rule: the C expression of its `Plural-Forms`
//! header (`n > 1`, `n==1 ? 0 : n%10>=2 && ... ? 1 : 2`), giving the
//! index of the form to use for `n`.

/// A parsed rule.
#[derive(Debug, Clone, PartialEq)]
pub enum Rule {
    N,
    Num(i64),
    Not(Box<Rule>),
    Bin(Op, Box<Rule>, Box<Rule>),
    If(Box<Rule>, Box<Rule>, Box<Rule>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

impl Rule {
    /// Parse `text`; `None` if it isn't a rule.
    pub fn parse(text: &str) -> Option<Rule> {
        let mut p = Parser {
            s: text.as_bytes(),
            i: 0,
        };
        let r = p.ternary()?;
        p.space();
        (p.i == p.s.len()).then_some(r)
    }

    /// The form's index for `n`.
    pub fn eval(&self, n: i64) -> i64 {
        match self {
            Rule::N => n,
            Rule::Num(v) => *v,
            Rule::Not(a) => (a.eval(n) == 0) as i64,
            Rule::If(c, a, b) => {
                if c.eval(n) != 0 {
                    a.eval(n)
                } else {
                    b.eval(n)
                }
            }
            Rule::Bin(op, a, b) => {
                let (a, b) = (a.eval(n), b.eval(n));
                match op {
                    Op::Or => (a != 0 || b != 0) as i64,
                    Op::And => (a != 0 && b != 0) as i64,
                    Op::Eq => (a == b) as i64,
                    Op::Ne => (a != b) as i64,
                    Op::Lt => (a < b) as i64,
                    Op::Le => (a <= b) as i64,
                    Op::Gt => (a > b) as i64,
                    Op::Ge => (a >= b) as i64,
                    Op::Add => a.wrapping_add(b),
                    Op::Sub => a.wrapping_sub(b),
                    Op::Mul => a.wrapping_mul(b),
                    Op::Div => a.checked_div(b).unwrap_or(0),
                    Op::Rem => a.checked_rem(b).unwrap_or(0),
                }
            }
        }
    }
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn space(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    /// Take `tok` if it comes next (after spaces).
    fn eat(&mut self, tok: &str) -> bool {
        self.space();
        if self.s[self.i..].starts_with(tok.as_bytes()) {
            self.i += tok.len();
            true
        } else {
            false
        }
    }

    fn ternary(&mut self) -> Option<Rule> {
        let c = self.binary(0)?;
        if !self.eat("?") {
            return Some(c);
        }
        let a = self.ternary()?;
        if !self.eat(":") {
            return None;
        }
        let b = self.ternary()?;
        Some(Rule::If(Box::new(c), Box::new(a), Box::new(b)))
    }

    /// Operators by precedence, loosest first. Two-character ones are
    /// tried before their one-character prefixes.
    const LEVELS: &'static [&'static [(&'static str, Op)]] = &[
        &[("||", Op::Or)],
        &[("&&", Op::And)],
        &[("==", Op::Eq), ("!=", Op::Ne)],
        &[("<=", Op::Le), (">=", Op::Ge), ("<", Op::Lt), (">", Op::Gt)],
        &[("+", Op::Add), ("-", Op::Sub)],
        &[("*", Op::Mul), ("/", Op::Div), ("%", Op::Rem)],
    ];

    fn binary(&mut self, level: usize) -> Option<Rule> {
        let Some(ops) = Self::LEVELS.get(level) else {
            return self.unary();
        };
        let mut left = self.binary(level + 1)?;
        'more: loop {
            for (tok, op) in ops.iter() {
                // `!` alone is unary, not the start of `!=` here.
                if self.eat(tok) {
                    let right = self.binary(level + 1)?;
                    left = Rule::Bin(*op, Box::new(left), Box::new(right));
                    continue 'more;
                }
            }
            return Some(left);
        }
    }

    fn unary(&mut self) -> Option<Rule> {
        if self.eat("!") {
            return Some(Rule::Not(Box::new(self.unary()?)));
        }
        if self.eat("(") {
            let r = self.ternary()?;
            return self.eat(")").then_some(r);
        }
        if self.eat("n") {
            return Some(Rule::N);
        }
        self.space();
        let start = self.i;
        while self.s.get(self.i).is_some_and(u8::is_ascii_digit) {
            self.i += 1;
        }
        std::str::from_utf8(&self.s[start..self.i])
            .ok()?
            .parse()
            .ok()
            .map(Rule::Num)
    }
}

#[cfg(test)]
mod tests {
    use super::Rule;

    fn forms(rule: &str, ns: &[i64]) -> Vec<i64> {
        let r = Rule::parse(rule).unwrap_or_else(|| panic!("parse {rule}"));
        ns.iter().map(|&n| r.eval(n)).collect()
    }

    #[test]
    fn english_and_french() {
        assert_eq!(forms("n != 1", &[0, 1, 2]), [1, 0, 1]);
        assert_eq!(forms("(n > 1)", &[0, 1, 2]), [0, 0, 1]);
        assert_eq!(forms("0", &[0, 1, 5]), [0, 0, 0]);
    }

    #[test]
    fn polish_has_three_forms() {
        let pl = "(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2)";
        assert_eq!(
            forms(pl, &[1, 2, 4, 5, 12, 21, 22, 25, 112, 122]),
            [0, 1, 1, 2, 2, 2, 1, 2, 2, 1]
        );
    }

    #[test]
    fn not_and_garbage() {
        assert_eq!(forms("!(n == 1)", &[1, 3]), [0, 1]);
        assert_eq!(Rule::parse("n >"), None);
        assert_eq!(Rule::parse("n ? 1"), None);
        assert_eq!(Rule::parse("n 1"), None);
    }
}
