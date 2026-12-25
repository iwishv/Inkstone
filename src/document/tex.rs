// Supported TeX subset: preserve the entire original when a command is unknown.
#[derive(Debug, Default)]
pub struct Atom {
    pub symbol: String,
    pub body: Vec<Atom>,
    pub upper: Vec<Atom>,
    pub lower: Vec<Atom>,
    pub denominator: Vec<Atom>,
    pub bold: bool,
    pub hat: bool,
}
struct Parser<'a> {
    rest: &'a str,
}
impl Parser<'_> {
    fn next(&mut self) -> Option<char> {
        let c = self.rest.chars().next()?;
        self.rest = &self.rest[c.len_utf8()..];
        Some(c)
    }
    fn group(&mut self, d: usize) -> Option<Vec<Atom>> {
        self.rest = self.rest.trim_start();
        if d > 24 {
            return None;
        }
        if self.rest.starts_with('{') {
            self.next()?;
            self.sequence(d + 1)
        } else {
            Some(vec![self.atom(d + 1)?])
        }
    }
    fn sequence(&mut self, d: usize) -> Option<Vec<Atom>> {
        let mut out: Vec<Atom> = Vec::new();
        loop {
            self.rest = self.rest.trim_start();
            match self.rest.chars().next() {
                None => return (d == 0).then_some(out),
                Some('}') => {
                    self.next();
                    return (d > 0).then_some(out);
                }
                Some(c @ ('^' | '_')) => {
                    self.next();
                    let a = out.last_mut()?;
                    let slot = if c == '^' { &mut a.upper } else { &mut a.lower };
                    if !slot.is_empty() {
                        return None;
                    }
                    *slot = self.group(d)?;
                }
                _ => out.push(self.atom(d)?),
            }
        }
    }
    fn atom(&mut self, d: usize) -> Option<Atom> {
        if d > 24 {
            return None;
        }
        let mut a = Atom::default();
        match self.next()? {
            '{' => a.body = self.sequence(d + 1)?,
            '}' | '_' | '^' => return None,
            '\\' => {
                let len = self
                    .rest
                    .bytes()
                    .take_while(u8::is_ascii_alphabetic)
                    .count();
                if len == 0 {
                    a.symbol = match self.next()? {
                        ',' => " ".into(),
                        ';' | ' ' => " ".into(),
                        c @ ('{' | '}' | '%' | '_' | '$') => c.to_string(),
                        _ => return None,
                    };
                    return Some(a);
                }
                let cmd = &self.rest[..len];
                self.rest = &self.rest[len..];
                match cmd {
                    "mathbf" | "boldsymbol" | "mathrm" | "hat" | "widehat" => {
                        a.body = self.group(d)?;
                        a.bold = matches!(cmd, "mathbf" | "boldsymbol");
                        a.hat = matches!(cmd, "hat" | "widehat");
                    }
                    "text" | "operatorname" => {
                        let (part, rest) =
                            self.rest.trim_start().strip_prefix('{')?.split_once('}')?;
                        if part.contains('{') {
                            return None;
                        }
                        a.symbol = part.to_string();
                        self.rest = rest;
                    }
                    "frac" | "dfrac" | "tfrac" => {
                        a.body = self.group(d)?;
                        a.denominator = self.group(d)?;
                    }
                    "sqrt" => {
                        a.symbol = "√".into();
                        a.body = self.group(d)?;
                    }
                    _ => {
                        a.symbol = match cmd {
                            "sum" => "∑",
                            "prod" => "∏",
                            "int" => "∫",
                            "pi" => "π",
                            "alpha" => "α",
                            "beta" => "β",
                            "gamma" => "γ",
                            "delta" => "δ",
                            "theta" => "θ",
                            "lambda" => "λ",
                            "sigma" => "σ",
                            "omega" => "ω",
                            "Delta" => "Δ",
                            "circ" => "∘",
                            "cdot" => "·",
                            "times" => "×",
                            "otimes" => "⊗",
                            "odot" => "⊙",
                            "infty" => "∞",
                            "le" | "leq" => "≤",
                            "ge" | "geq" => "≥",
                            "neq" => "≠",
                            "ll" => "≪",
                            "gg" => "≫",
                            "in" => "∈",
                            "approx" => "≈",
                            "to" => "→",
                            "pm" => "±",
                            "quad" => " ",
                            "qquad" => "  ",
                            "ldots" => "…",
                            "left" | "right" => "",
                            "sin" => "sin",
                            "cos" => "cos",
                            "log" => "log",
                            "exp" => "exp",
                            _ => return None,
                        }
                        .into()
                    }
                }
            }
            c => a.symbol = c.to_string(),
        }
        Some(a)
    }
}
pub fn parse(s: &str) -> Option<Vec<Atom>> {
    if s.len() > 8192 {
        return None;
    }
    Parser { rest: s }.sequence(0)
}
pub fn plain(atoms: &[Atom]) -> String {
    let mut s = String::new();
    for a in atoms {
        s.push_str(&a.symbol);
        if !a.denominator.is_empty() {
            s.push('(')
        }
        s.push_str(&plain(&a.body));
        if a.hat {
            s.push('\u{302}')
        }
        if !a.denominator.is_empty() {
            s.push_str(")/(");
            s.push_str(&plain(&a.denominator));
            s.push(')')
        }
        for (items, sign, alphabet, map) in [
            (&a.lower, '_', "0123456789+-=()irxt", "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ᵢᵣₓₜ"),
            (&a.upper, '^', "0123456789+-=()nk", "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿᵏ"),
        ] {
            let text = plain(items);
            let converted: Option<String> = text
                .chars()
                .map(|c| map.chars().nth(alphabet.find(c)?))
                .collect();
            if let Some(value) = converted {
                s.push_str(&value)
            } else {
                s.push(sign);
                s.push('(');
                s.push_str(&text);
                s.push(')')
            }
        }
    }
    s
}
