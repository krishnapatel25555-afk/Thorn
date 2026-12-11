use std::collections::HashMap;
use std::fmt::Write;

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    counts: [u64; 7], // objects arrays strings numbers true false null
    sum: i64,
    keys: HashMap<String, u64>,
    strings: u64,
    longest: (u64, u64),
}

impl Parser<'_> {
    fn ws(&mut self) {
        while matches!(self.s.get(self.i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    /// A string starting at the opening quote; the decoded text when `keep`, and its length in
    /// characters.
    fn string(&mut self, keep: bool) -> (String, u64) {
        self.i += 1;
        let mut text = Vec::new();
        let mut chars = 0;
        loop {
            let c = self.s[self.i];
            match c {
                b'"' => {
                    self.i += 1;
                    break;
                }
                b'\\' => {
                    let e = self.s[self.i + 1];
                    self.i += 2;
                    let ch = match e {
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let hex = std::str::from_utf8(&self.s[self.i..self.i + 4]).unwrap();
                            self.i += 4;
                            char::from_u32(u32::from_str_radix(hex, 16).unwrap()).unwrap()
                        }
                        other => other as char,
                    };
                    if keep {
                        let mut buf = [0; 4];
                        text.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                    }
                    chars += 1;
                }
                _ => {
                    if keep {
                        text.push(c);
                    }
                    chars += u64::from(c & 0xc0 != 0x80);
                    self.i += 1;
                }
            }
        }
        (String::from_utf8(text).unwrap(), chars)
    }

    /// One value; returns its depth.
    fn value(&mut self) -> u32 {
        self.ws();
        match self.s[self.i] {
            b'{' => {
                self.counts[0] += 1;
                self.i += 1;
                let mut depth = 0;
                self.ws();
                if self.s[self.i] == b'}' {
                    self.i += 1;
                    return 1;
                }
                loop {
                    self.ws();
                    let (key, _) = self.string(true);
                    *self.keys.entry(key).or_insert(0) += 1;
                    self.ws();
                    self.i += 1; // ':'
                    depth = depth.max(self.value());
                    self.ws();
                    let c = self.s[self.i];
                    self.i += 1;
                    if c == b'}' {
                        return depth + 1;
                    }
                }
            }
            b'[' => {
                self.counts[1] += 1;
                self.i += 1;
                let mut depth = 0;
                self.ws();
                if self.s[self.i] == b']' {
                    self.i += 1;
                    return 1;
                }
                loop {
                    depth = depth.max(self.value());
                    self.ws();
                    let c = self.s[self.i];
                    self.i += 1;
                    if c == b']' {
                        return depth + 1;
                    }
                }
            }
            b'"' => {
                self.counts[2] += 1;
                self.strings += 1;
                let (_, n) = self.string(false);
                if n > self.longest.0 {
                    self.longest = (n, self.strings);
                }
                0
            }
            b't' => {
                self.counts[4] += 1;
                self.i += 4;
                0
            }
            b'f' => {
                self.counts[5] += 1;
                self.i += 5;
                0
            }
            b'n' => {
                self.counts[6] += 1;
                self.i += 4;
                0
            }
            _ => {
                self.counts[3] += 1;
                let start = self.i;
                self.i += 1;
                while self.s.get(self.i).is_some_and(u8::is_ascii_digit) {
                    self.i += 1;
                }
                let text = std::str::from_utf8(&self.s[start..self.i]).unwrap();
                self.sum += text.parse::<i64>().unwrap();
                0
            }
        }
    }
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut p = Parser {
        s: input.as_bytes(),
        i: 0,
        counts: [0; 7],
        sum: 0,
        keys: HashMap::new(),
        strings: 0,
        longest: (0, 0),
    };
    let depth = p.value();
    let mut out = String::new();
    let names = ["objects", "arrays", "strings", "numbers", "true", "false", "null"];
    for (name, n) in names.iter().zip(p.counts) {
        writeln!(out, "{name} {n}").unwrap();
    }
    writeln!(out, "sum {}\ndepth {depth}\nkeys {}", p.sum, p.keys.len()).unwrap();
    let mut keys: Vec<(&String, &u64)> = p.keys.iter().collect();
    keys.sort_unstable_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (k, n) in keys.into_iter().take(5) {
        writeln!(out, "{k} {n}").unwrap();
    }
    writeln!(out, "longest {} {}", p.longest.0, p.longest.1).unwrap();
    print!("{out}");
}
