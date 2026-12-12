//! CLI control. Same sorted lap summaries on the agreed three-column dialect.
use std::{collections::HashMap, fmt::Write, path::PathBuf};

#[derive(Default)]
struct Car {
    lap: i64,
    count: i64,
    best: i64,
    total: i64,
}

fn quoted(out: &mut String, value: &str) {
    out.push('"');
    for c in value.chars() {
        match c {
            '\\' | '"' => {
                out.push('\\');
                out.push(c);
            }
            '\0'..='\u{1f}' => write!(out, "\\u{:04x}", u32::from(c)).unwrap(),
            _ => out.push(c),
        }
    }
    out.push('"');
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(std::env::args_os().nth(1).ok_or("missing path")?);
    let text = std::fs::read_to_string(&path)?;
    let mut lines = text.lines();
    if lines.next() != Some("car,lap,ms") {
        return Err("invalid header".into());
    }
    let mut cars = HashMap::<&str, Car>::new();
    for line in lines {
        let mut fields = line.split(',');
        let name = fields.next().ok_or("missing car")?;
        let lap = fields.next().ok_or("missing lap")?.parse::<i64>()?;
        let ms = fields.next().ok_or("missing time")?.parse::<i64>()?;
        if fields.next().is_some()
            || name.is_empty()
            || name.trim() != name
            || name.contains('"')
            || !(1..=86_400_000).contains(&ms)
        {
            return Err("invalid lap".into());
        }
        let row = cars.entry(name).or_default();
        if row.lap >= lap {
            return Err("duplicate or reversed lap".into());
        }
        row.lap = lap;
        row.best = if row.count == 0 { ms } else { row.best.min(ms) };
        row.total = row.total.checked_add(ms).ok_or("time overflow")?;
        row.count += 1;
    }
    if cars.is_empty() {
        return Err("empty input".into());
    }
    let mut rows = cars.into_iter().collect::<Vec<_>>();
    rows.sort_unstable_by_key(|(name, car)| (car.best, *name));
    let mut out = String::from("{\"file\":");
    quoted(
        &mut out,
        path.file_name()
            .ok_or("file name")?
            .to_str()
            .ok_or("not UTF-8")?,
    );
    out.push_str(",\"results\":[");
    for (i, (name, row)) in rows.into_iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"car\":");
        quoted(&mut out, name);
        write!(
            out,
            ",\"laps\":{},\"best_ms\":{},\"mean_ms\":{}}}",
            row.count,
            row.best,
            row.total / row.count
        )?;
    }
    out.push_str("]}");
    println!("{out}");
    Ok(())
}
