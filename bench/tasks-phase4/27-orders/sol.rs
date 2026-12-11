use std::collections::HashMap;
use std::fmt::Write;

fn money(c: i64) -> String {
    format!("{}.{:02}", c / 100, c % 100)
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut lines = input.lines().skip(2);
    let mut products: HashMap<&str, (&str, &str, i64)> = HashMap::new();
    for line in lines.by_ref() {
        if line == "orders" {
            break;
        }
        let mut f = line.split(',');
        let (id, name, cat, price) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
        products.insert(id, (name, cat, price.parse().unwrap()));
    }
    let mut cats: HashMap<&str, (i64, i64)> = HashMap::new();
    let mut months: HashMap<&str, (i64, i64)> = HashMap::new();
    let mut custs: HashMap<&str, (i64, i64)> = HashMap::new();
    let mut units: HashMap<&str, i64> = HashMap::new();
    for line in lines.skip(1) {
        if line.is_empty() {
            continue;
        }
        let mut f = line.split(',');
        f.next();
        let (cust, pid, qty, date) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
        let &(_, cat, price) = &products[pid];
        let q: i64 = qty.parse().unwrap();
        let rev = q * price;
        let c = cats.entry(cat).or_default();
        c.0 += rev;
        c.1 += q;
        let m = months.entry(&date[..7]).or_default();
        m.0 += rev;
        m.1 += 1;
        let c = custs.entry(cust).or_default();
        c.0 += rev;
        c.1 += 1;
        *units.entry(pid).or_default() += q;
    }
    let mut out = String::from("categories\n");
    let mut v: Vec<_> = cats.into_iter().collect();
    v.sort_unstable_by(|a, b| b.1 .0.cmp(&a.1 .0).then(a.0.cmp(b.0)));
    for (c, (rev, q)) in v {
        writeln!(out, "{c} {} {q}", money(rev)).unwrap();
    }
    out.push_str("months\n");
    let mut v: Vec<_> = months.into_iter().collect();
    v.sort_unstable();
    for (m, (rev, n)) in v {
        writeln!(out, "{m} {} {n}", money(rev)).unwrap();
    }
    out.push_str("top customers\n");
    let mut v: Vec<_> = custs.into_iter().collect();
    v.sort_unstable_by(|a, b| b.1 .0.cmp(&a.1 .0).then(a.0.cmp(b.0)));
    for (c, (rev, n)) in v.into_iter().take(5) {
        writeln!(out, "{c} {} {n}", money(rev)).unwrap();
    }
    out.push_str("top products\n");
    let mut v: Vec<_> = units.into_iter().collect();
    v.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    for (p, q) in v.into_iter().take(5) {
        writeln!(out, "{p} {q} {}", products[p].0).unwrap();
    }
    print!("{out}");
}
