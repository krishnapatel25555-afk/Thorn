//! Bounded JSON reader for the stdio editor protocol. Unused JSON values
//! are still parsed completely so we can safely skip unfamiliar LSP fields.
use std::collections::BTreeMap;
#[derive(Debug)]
pub enum Json {
    Object(BTreeMap<String, Json>),
    Array(Vec<Json>),
    Text(String),
    Number(String),
    Other,
}
impl Json {
    pub fn get(&self, k: &str) -> Option<&Self> {
        if let Self::Object(m) = self {
            m.get(k)
        } else {
            None
        }
    }
    pub fn text(&self) -> Option<&str> {
        if let Self::Text(s) = self {
            Some(s)
        } else {
            None
        }
    }
    pub fn integer(&self) -> Option<i32> {
        if let Self::Number(n) = self {
            n.parse().ok()
        } else {
            None
        }
    }
    pub fn list(&self) -> Option<&[Json]> {
        if let Self::Array(v) = self {
            Some(v)
        } else {
            None
        }
    }
}
pub fn quote(s: &str) -> String {
    let mut text = String::new();
    thorn::diag::json_string(&mut text, s);
    text
}
pub fn parse(s: &str) -> Option<Json> {
    let mut p = Reader(s);
    let v = p.value(0)?;
    p.ws();
    p.0.is_empty().then_some(v)
}
struct Reader<'a>(&'a str);
impl Reader<'_> {
    fn ws(&mut self) {
        self.0 = self.0.trim_start_matches([' ', '\t', '\r', '\n']);
    }
    fn eat(&mut self, token: &str) -> bool {
        if let Some(rest) = self.0.strip_prefix(token) {
            self.0 = rest;
            true
        } else {
            false
        }
    }
    fn next(&mut self) -> Option<char> {
        let c = self.0.chars().next()?;
        self.0 = &self.0[c.len_utf8()..];
        Some(c)
    }
    fn code(&mut self) -> Option<u32> {
        let mut value = 0;
        for _ in 0..4 {
            value = value * 16 + self.next()?.to_digit(16)?;
        }
        Some(value)
    }
    fn string(&mut self) -> Option<String> {
        if !self.eat("\"") {
            return None;
        }
        let mut out = String::new();
        loop {
            let c = match self.next()? {
                '"' => return Some(out),
                '\0'..='\x1f' => return None,
                '\\' => match self.next()? {
                    c @ ('"' | '\\' | '/') => c,
                    'b' => '\x08',
                    'f' => '\x0c',
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    'u' => {
                        let mut n = self.code()?;
                        if (0xd800..=0xdbff).contains(&n) {
                            if !self.eat("\\u") {
                                return None;
                            }
                            let b = self.code()?;
                            if !(0xdc00..=0xdfff).contains(&b) {
                                return None;
                            }
                            n = 0x10000 + (n - 0xd800) * 1024 + (b - 0xdc00);
                        }
                        char::from_u32(n)?
                    }
                    _ => return None,
                },
                c => c,
            };
            out.push(c);
        }
    }
    fn digits(&mut self) -> Option<()> {
        let len = self.0.len();
        self.0 = self.0.trim_start_matches(|c: char| c.is_ascii_digit());
        (self.0.len() != len).then_some(())
    }
    fn value(&mut self, d: usize) -> Option<Json> {
        if d > 64 {
            return None;
        }
        self.ws();
        if self.eat("{") {
            self.ws();
            let mut m = BTreeMap::new();
            if !self.eat("}") {
                loop {
                    self.ws();
                    let name = self.string()?;
                    self.ws();
                    if !self.eat(":") || m.insert(name, self.value(d + 1)?).is_some() {
                        return None;
                    }
                    self.ws();
                    if self.eat("}") {
                        break;
                    }
                    if !self.eat(",") {
                        return None;
                    }
                }
            }
            return Some(Json::Object(m));
        }
        if self.eat("[") {
            self.ws();
            let mut v = vec![];
            if !self.eat("]") {
                loop {
                    v.push(self.value(d + 1)?);
                    self.ws();
                    if self.eat("]") {
                        break;
                    }
                    if !self.eat(",") {
                        return None;
                    }
                }
            }
            return Some(Json::Array(v));
        }
        if self.0.starts_with('"') {
            return self.string().map(Json::Text);
        }
        if self.eat("true") || self.eat("false") || self.eat("null") {
            return Some(Json::Other);
        }
        let start = self.0;
        self.eat("-");
        if !self.eat("0") {
            self.digits()?
        }
        if self.eat(".") {
            self.digits()?;
        }
        if self.eat("e") || self.eat("E") {
            if !self.eat("-") {
                self.eat("+");
            }
            self.digits()?;
        }
        Some(Json::Number(start[..start.len() - self.0.len()].to_owned()))
    }
}

#[test]
fn json_framing_values() {
    let s = r#"{"uri":"file:///a\u0020\uD83C\uDFC1.th","id":-12,"values":[12.32e-5,1,0,null,false,true,"\\"]}"#;
    let v = parse(s).unwrap();
    assert_eq!(v.get("uri").unwrap().text(), Some("file:///a 🏁.th"));
    assert_eq!(v.get("id").unwrap().integer(), Some(-12));
    for bad in [
        r#""\uDC10""#,
        r#""\uD800""#,
        r#"{"k":0,"k":1}"#,
        "{",
        "[1,]",
        "1e-",
        "0 true",
        "000",
    ] {
        assert!(parse(bad).is_none());
    }
}
