use std::collections::HashMap;
use std::fmt::Write;

#[derive(Clone, Copy)]
enum Op {
    Push(i64),
    Pop,
    Dup,
    Swap,
    Over,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Lt,
    Gt,
    Eq,
    Load(usize),
    Store(usize),
    Jmp(usize),
    Jz(usize),
    Jnz(usize),
    Call(usize),
    Ret,
    Print,
    Halt,
}

fn floor_div(a: i64, b: i64) -> i64 {
    let q = a / b;
    if a % b != 0 && ((a < 0) != (b < 0)) {
        q - 1
    } else {
        q
    }
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut labels: HashMap<&str, usize> = HashMap::new();
    let mut lines: Vec<(&str, &str)> = Vec::new();
    for line in input.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_suffix(':') {
            labels.insert(name, lines.len());
            continue;
        }
        lines.push(line.split_once(' ').unwrap_or((line, "")));
    }
    let reg = |a: &str| a[1..].parse::<usize>().unwrap();
    let prog: Vec<Op> = lines
        .iter()
        .map(|&(op, a)| match op {
            "push" => Op::Push(a.parse().unwrap()),
            "pop" => Op::Pop,
            "dup" => Op::Dup,
            "swap" => Op::Swap,
            "over" => Op::Over,
            "add" => Op::Add,
            "sub" => Op::Sub,
            "mul" => Op::Mul,
            "div" => Op::Div,
            "mod" => Op::Mod,
            "lt" => Op::Lt,
            "gt" => Op::Gt,
            "eq" => Op::Eq,
            "load" => Op::Load(reg(a)),
            "store" => Op::Store(reg(a)),
            "jmp" => Op::Jmp(labels[a]),
            "jz" => Op::Jz(labels[a]),
            "jnz" => Op::Jnz(labels[a]),
            "call" => Op::Call(labels[a]),
            "ret" => Op::Ret,
            "print" => Op::Print,
            "halt" => Op::Halt,
            _ => panic!("unknown instruction {op}"),
        })
        .collect();

    let mut stack: Vec<i64> = Vec::with_capacity(64);
    let mut regs = [0i64; 16];
    let mut calls: Vec<usize> = Vec::new();
    let mut out = String::new();
    let (mut pc, mut steps) = (0usize, 0u64);
    macro_rules! binop {
        ($f:expr) => {{
            let b = stack.pop().unwrap();
            let a = stack.last_mut().unwrap();
            *a = $f(*a, b);
        }};
    }
    while pc < prog.len() {
        let op = prog[pc];
        pc += 1;
        steps += 1;
        match op {
            Op::Push(v) => stack.push(v),
            Op::Pop => {
                stack.pop();
            }
            Op::Dup => stack.push(*stack.last().unwrap()),
            Op::Swap => {
                let n = stack.len();
                stack.swap(n - 1, n - 2);
            }
            Op::Over => stack.push(stack[stack.len() - 2]),
            Op::Add => binop!(|a: i64, b: i64| a + b),
            Op::Sub => binop!(|a: i64, b: i64| a - b),
            Op::Mul => binop!(|a: i64, b: i64| a * b),
            Op::Div => binop!(floor_div),
            Op::Mod => binop!(|a: i64, b: i64| a - floor_div(a, b) * b),
            Op::Lt => binop!(|a: i64, b: i64| (a < b) as i64),
            Op::Gt => binop!(|a: i64, b: i64| (a > b) as i64),
            Op::Eq => binop!(|a: i64, b: i64| (a == b) as i64),
            Op::Load(r) => stack.push(regs[r]),
            Op::Store(r) => regs[r] = stack.pop().unwrap(),
            Op::Jmp(t) => pc = t,
            Op::Jz(t) => {
                if stack.pop().unwrap() == 0 {
                    pc = t;
                }
            }
            Op::Jnz(t) => {
                if stack.pop().unwrap() != 0 {
                    pc = t;
                }
            }
            Op::Call(t) => {
                calls.push(pc);
                pc = t;
            }
            Op::Ret => pc = calls.pop().unwrap(),
            Op::Print => writeln!(out, "{}", stack.pop().unwrap()).unwrap(),
            Op::Halt => break,
        }
    }
    writeln!(out, "steps {steps}").unwrap();
    print!("{out}");
}
