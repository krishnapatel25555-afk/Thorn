//! The project ABI has no raw Thorn pointer type. Only generated wrappers call
//! the private primitives, and native code is type-checked in a second C unit.
use crate::diag::{ModuleFile, ProjectSources};
use crate::types::Ty;
use std::fmt::Write;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Abi {
    Int,
    Float,
    Bool,
    Text,
    /// The C producer owns the storage until Thorn copies and releases it.
    TextResult,
}

impl Abi {
    pub fn scalar(self) -> Ty {
        match self {
            Self::Int => Ty::INT,
            Self::Float => Ty::FLOAT,
            Self::Bool => Ty::BOOL,
            Self::Text => Ty::STR,
            Self::TextResult => unreachable!("result only"),
        }
    }
    fn parse(t: &str, output: bool) -> Result<Self, String> {
        match (t,output){
            ("int",_)=>Ok(Self::Int),("float",_)=>Ok(Self::Float),("bool",_)=>Ok(Self::Bool),
            ("str",false)=>Ok(Self::Text),("str!str",true)=>Ok(Self::TextResult),
            _=>Err(format!("unsupported C binding type {t:?}; use int, float, bool, str input or str!str result")),
        }
    }
    fn c(self) -> &'static str {
        match self {
            Self::Int => "int64_t",
            Self::Float => "double",
            Self::Bool => "bool",
            Self::Text => "ThornView",
            Self::TextResult => "ThornResult",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Binding {
    pub primitive: String,
    pub symbol: String,
    pub args: Vec<Abi>,
    pub output: Abi,
    pub host: bool,
}

impl ProjectSources {
    /// Only the application manifest may opt into local C. System primitives
    /// are generated from a separate, compiler-owned declaration list.
    pub fn bind(&mut self, declarations: &str, host: bool) -> Result<(), String> {
        let module = if host { "std._host" } else { "native" };
        let prefix = if host { "th_host" } else { "th_user" };
        let mut text = String::new();
        for (n, raw) in declarations.lines().enumerate() {
            let line = raw.split('#').next().unwrap().trim();
            if line.is_empty() {
                continue;
            }
            let err = || {
                format!(
                    "invalid native signature on line {}: expected name(int,str):int",
                    n + 1
                )
            };
            let (name, tail) = line.split_once('(').ok_or_else(err)?;
            let (params, result) = tail.split_once("):").ok_or_else(err)?;
            if !name.starts_with(|c: char| c.is_ascii_lowercase())
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            {
                return Err(err());
            }
            let mut names = vec![];
            let mut types = vec![];
            let mut args = vec![];
            if !params.is_empty() {
                for (i, ty) in params.split(',').enumerate() {
                    if i >= 32 {
                        return Err("C bindings support at most 32 arguments".into());
                    }
                    args.push(Abi::parse(ty, false)?);
                    names.push(format!("p{i}"));
                    types.push(format!("p{i}:{ty}"));
                }
            }
            let primitive = format!("{module}._call_{name}");
            if self.bindings.iter().any(|b| b.primitive == primitive) {
                return Err(format!("duplicate C binding {name}"));
            }
            self.bindings.push(Binding {
                primitive,
                symbol: format!("{prefix}_{name}"),
                args,
                output: Abi::parse(result, true)?,
                host,
            });
            writeln!(
                text,
                "{name}({}):{result}=_call_{name}({})",
                types.join(","),
                names.join(",")
            )
            .unwrap();
        }
        if text.is_empty() {
            return Err("empty native signature list".into());
        }
        self.modules.insert(
            module.into(),
            ModuleFile {
                path: PathBuf::from(if host {
                    "<std>/host.abi"
                } else {
                    "native/bridge.abi"
                }),
                text,
            },
        );
        Ok(())
    }
    pub fn header(&self) -> String {
        let mut text = include_str!("../runtime/thorn_abi.h").to_owned();
        for b in &self.bindings {
            let params = if b.args.is_empty() {
                "void".into()
            } else {
                b.args.iter().map(|a| a.c()).collect::<Vec<_>>().join(", ")
            };
            writeln!(text, "{} {}({params});", b.output.c(), b.symbol).unwrap();
        }
        text
    }
}
