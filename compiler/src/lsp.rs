//! An LSP 3.17 stdio server: full-text sync, project diagnostics, formatting
//! and document symbols. Editor requests never compile or execute a program.
mod json;
use crate::{formatter, project};
use json::{quote, Json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thorn::diag::{Diag, DiagnosticCode, Source};
use thorn::Options;

fn frame(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "invalid language-server frame");
    let mut size = None;
    let mut available = 8192u64;
    loop {
        let mut header = String::new();
        let n = reader.by_ref().take(available).read_line(&mut header)?;
        if n == 0 && available == 8192 {
            return Ok(None);
        }
        if !header.ends_with("\r\n") {
            return Err(bad());
        }
        available -= n as u64;
        if header == "\r\n" {
            break;
        }
        let (name, value) = header.split_once(':').ok_or_else(bad)?;
        if name.eq_ignore_ascii_case("Content-Length") {
            if size.is_some() {
                return Err(bad());
            }
            size = Some(value.trim().parse::<usize>().map_err(|_| bad())?);
        }
    }
    let size = size.filter(|&s| s <= 8 * 1024 * 1024).ok_or_else(bad)?;
    let mut bytes = vec![0; size];
    reader.read_exact(&mut bytes)?;
    Ok(Some(String::from_utf8(bytes).map_err(|_| bad())?))
}
fn write(out: &mut impl Write, message: &str) -> io::Result<()> {
    write!(out, "Content-Length: {}\r\n\r\n{}", message.len(), message)?;
    out.flush()
}
fn error(id: &str, code: i32, message: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"error":{{"code":{code},"message":{}}}}}"#,
        quote(message)
    )
}

fn local_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let mut chars = rest.strip_prefix("localhost").unwrap_or(rest).bytes();
    let mut bytes = Vec::new();
    while let Some(b) = chars.next() {
        match b {
            b'%' => {
                let hi = char::from(chars.next()?).to_digit(16)?;
                let lo = char::from(chars.next()?).to_digit(16)?;
                bytes.push((hi * 16 + lo) as u8);
            }
            b'#' | b'?' => return None,
            _ => bytes.push(b),
        }
    }
    let path = String::from_utf8(bytes).ok()?;
    if !path.starts_with('/') || path.starts_with("//") || path.contains('\0') {
        return None;
    }
    #[cfg(windows)]
    let path = path[1..].replace('/', "\\");
    let path = PathBuf::from(path);
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    Some(path)
}
fn file_uri(path: &Path) -> String {
    use std::fmt::Write;
    let mut uri = String::from(if cfg!(windows) { "file:///" } else { "file://" });
    let text = path.to_string_lossy();
    #[cfg(windows)]
    let text = text.replace('\\', "/");
    for c in text.bytes() {
        if c.is_ascii_alphanumeric() || b"/:-._~".contains(&c) {
            uri.push(char::from(c))
        } else {
            write!(uri, "%{c:02X}").unwrap();
        }
    }
    uri
}
fn point(text: &str, offset: usize) -> String {
    let mut end = offset.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let before = &text[..end];
    let line = before.matches('\n').count();
    let col = before.rsplit('\n').next().unwrap().encode_utf16().count();
    format!(r#"{{"line":{line},"character":{col}}}"#)
}
fn range(text: &str, lo: usize, hi: usize) -> String {
    format!(
        r#"{{"start":{},"end":{}}}"#,
        point(text, lo),
        point(text, hi)
    )
}
struct Document {
    uri: String,
    text: String,
    crlf: bool,
    version: i32,
}
#[derive(Default)]
struct Session {
    docs: BTreeMap<PathBuf, Document>,
    published: BTreeSet<String>,
    v1: bool,
}
type Problems = BTreeMap<String, BTreeSet<String>>;
fn problem(issues: &mut Problems, uri: &str, code: DiagnosticCode, message: &str, span: String) {
    issues.entry(uri.to_owned()).or_default().insert(format!(
        r#"{{"range":{span},"severity":1,"code":"{}","source":"thorn","message":{}}}"#,
        code.as_str(),
        quote(message)
    ));
}
impl Session {
    fn report(
        &self,
        issues: &mut Problems,
        src: &Source,
        code: DiagnosticCode,
        d: Diag,
        fallback: &str,
    ) {
        let file = src.file_of(d.span.lo);
        let (uri, span) = if file.disk_path.is_absolute() && !file.path.ends_with("<library>") {
            let uri = self
                .docs
                .get(&file.disk_path)
                .map(|d| d.uri.clone())
                .unwrap_or_else(|| file_uri(&file.disk_path));
            (
                uri,
                range(
                    &file.text,
                    (d.span.lo - file.base) as usize,
                    d.span.hi.saturating_sub(file.base) as usize,
                ),
            )
        } else {
            (fallback.to_owned(), range("", 0, 0))
        };
        let mut msg = d.msg;
        if let Some(help) = d.help {
            msg.push_str(": ");
            msg.push_str(&help);
        }
        problem(issues, &uri, code, &msg, span);
    }
    fn check(&self, issues: &mut Problems, mut src: Source, fallback: &str, v1: bool) {
        let result = if v1 {
            thorn::check_library_diagnostic(&mut src).map(|_| ())
        } else {
            thorn::check_source_diagnostic(&mut src, Options { v1: false }).map(|_| ())
        };
        if let Err((code, d)) = result {
            self.report(issues, &src, code, d, fallback)
        }
    }
    fn diagnostics(&mut self, out: &mut impl Write) -> io::Result<()> {
        let mut issues = Problems::new();
        let mut roots: BTreeMap<PathBuf, Vec<&PathBuf>> = BTreeMap::new();
        for (path, doc) in &self.docs {
            issues.entry(doc.uri.clone()).or_default();
            match path.parent().and_then(|dir| project::find_root(dir).ok()) {
                None => self.check(
                    &mut issues,
                    Source::new(path.display().to_string(), doc.text.clone()),
                    &doc.uri,
                    self.v1,
                ),
                Some(root) => roots.entry(root).or_default().push(path),
            }
        }
        for (root, paths) in roots {
            let mut proj = match project::Project::load(root.clone()) {
                Ok(p) => p,
                Err(error) => {
                    for path in paths {
                        problem(
                            &mut issues,
                            &self.docs[path].uri,
                            DiagnosticCode::Read,
                            &error,
                            range("", 0, 0),
                        );
                    }
                    continue;
                }
            };
            for (module, input) in &mut Arc::make_mut(&mut proj.files).modules {
                if module.starts_with("pkg.") || !input.path.is_absolute() {
                    continue;
                }
                if let Some(d) = self.docs.get(&input.path) {
                    input.text = d.text.clone();
                }
            }
            let mut main = proj.main();
            let fallback = &self.docs[paths[0]].uri;
            if let Err((code, d)) = thorn::check_library_diagnostic(&mut main) {
                self.report(&mut issues, &main, code, d, fallback);
            }
            for path in paths {
                if !main.files().iter().any(|f| &f.disk_path == path) {
                    let d = &self.docs[path];
                    self.check(&mut issues, proj.source(path, d.text.clone()), &d.uri, true);
                }
            }
        }
        let now = issues.keys().cloned().collect();
        for old in &self.published {
            issues.entry(old.clone()).or_default();
        }
        for (uri, entries) in issues {
            let values = entries.into_iter().collect::<Vec<_>>().join(",");
            write(
                out,
                &format!(
                    r#"{{"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{{"uri":{},"diagnostics":[{values}]}}}}"#,
                    quote(&uri)
                ),
            )?;
        }
        self.published = now;
        Ok(())
    }
    fn sync(&mut self, method: &str, params: &Json) -> Option<()> {
        let td = params.get("textDocument")?;
        let uri = td.get("uri")?.text()?;
        let path = local_path(uri)?;
        if method == "textDocument/didClose" {
            self.docs.remove(&path);
            return Some(());
        }
        if method == "textDocument/didSave" {
            return Some(());
        }
        let version = td.get("version")?.integer()?;
        let text = if method == "textDocument/didOpen" {
            td.get("text")?.text()?
        } else {
            if version <= self.docs.get(&path)?.version {
                return None;
            }
            let change = params.get("contentChanges")?.list()?.last()?;
            if change.get("range").is_some() {
                return None;
            }
            change.get("text")?.text()?
        };
        self.docs.insert(
            path,
            Document {
                uri: uri.to_owned(),
                text: text.replace("\r\n", "\n"),
                crlf: text.contains("\r\n"),
                version,
            },
        );
        Some(())
    }
    fn request(&self, method: &str, params: &Json) -> Option<String> {
        let uri = params.get("textDocument")?.get("uri")?.text()?;
        let path = local_path(uri)?;
        let doc = self.docs.get(&path)?;
        let text = &doc.text;
        let v1 = self.v1 || project::find_root(path.parent()?).is_ok();
        if method == "textDocument/formatting" {
            let mut result = formatter::compact(text, v1).ok()?;
            if result == *text {
                return Some("[]".into());
            }
            if doc.crlf {
                result = result.replace('\n', "\r\n");
            }
            return Some(format!(
                r#"[{{"range":{},"newText":{}}}]"#,
                range(text, 0, text.len()),
                quote(&result)
            ));
        }
        let ast = thorn::parser::parse(text, v1).ok()?;
        let mut symbols = vec![];
        for (name, kind, s) in ast
            .fns
            .iter()
            .map(|f| (&f.name, 12, f.span))
            .chain(ast.types.iter().map(|t| (&t.name, 23, t.span)))
        {
            symbols.push(format!(
                r#"{{"name":{},"kind":{kind},"location":{{"uri":{},"range":{}}}}}"#,
                quote(name),
                quote(uri),
                range(text, s.lo as usize, s.hi as usize)
            ));
        }
        Some(format!("[{}]", symbols.join(",")))
    }
}

const CAPS: &str = r#"{"capabilities":{"positionEncoding":"utf-16","textDocumentSync":{"openClose":true,"change":1,"save":true},"documentFormattingProvider":true,"documentSymbolProvider":true},"serverInfo":{"name":"thorn"}}"#;
fn serve(input: &mut impl BufRead, out: &mut impl Write, v1: bool) -> io::Result<bool> {
    let mut session = Session {
        v1,
        ..Session::default()
    };
    let (mut initialized, mut shutdown) = (false, false);
    while let Some(body) = frame(input)? {
        let Some(msg) = json::parse(&body) else {
            write(out, &error("null", -32700, "Parse error"))?;
            continue;
        };
        let id = match msg.get("id") {
            Some(Json::Text(s)) => Some(quote(s)),
            Some(v) if v.integer().is_some() => Some(v.integer().unwrap().to_string()),
            None => None,
            _ => {
                write(out, &error("null", -32600, "Invalid id"))?;
                continue;
            }
        };
        let Some(method) = msg.get("method").and_then(Json::text) else {
            write(out, &error("null", -32600, "Invalid request"))?;
            continue;
        };
        if msg.get("jsonrpc").and_then(Json::text) != Some("2.0") {
            write(out, &error("null", -32600, "Expected JSON-RPC 2.0"))?;
            continue;
        }
        let params = msg.get("params").unwrap_or(&Json::Other);
        let Some(id) = id else {
            if method == "exit" {
                return Ok(shutdown);
            }
            if initialized
                && !shutdown
                && matches!(
                    method,
                    "textDocument/didOpen"
                        | "textDocument/didChange"
                        | "textDocument/didSave"
                        | "textDocument/didClose"
                )
                && session.sync(method, params).is_some()
            {
                session.diagnostics(out)?;
            }
            continue;
        };
        let result = match method {
            "initialize" if !initialized => {
                initialized = true;
                CAPS.to_owned()
            }
            _ if !initialized => {
                write(out, &error(&id, -32002, "Server not initialized"))?;
                continue;
            }
            _ if shutdown || method == "initialize" => {
                write(out, &error(&id, -32600, "Invalid server state"))?;
                continue;
            }
            "shutdown" => {
                shutdown = true;
                "null".to_owned()
            }
            "textDocument/formatting" | "textDocument/documentSymbol" => session
                .request(method, params)
                .unwrap_or_else(|| "null".into()),
            _ => {
                write(out, &error(&id, -32601, "Method not found"))?;
                continue;
            }
        };
        write(
            out,
            &format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#),
        )?;
    }
    Ok(shutdown)
}
pub fn run(v1: bool) -> Result<(), String> {
    if !serve(&mut io::stdin().lock(), &mut io::stdout().lock(), v1).map_err(|e| e.to_string())? {
        return Err("language server exited without shutdown".into());
    }
    Ok(())
}
