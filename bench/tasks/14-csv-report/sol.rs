use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

#[derive(Default)]
struct Region<'a> {
    cents: i64,
    units: i64,
    products: BTreeMap<&'a str, i64>,
}

fn parse_cents(price: &str) -> i64 {
    let (whole, fraction) = price.split_once('.').unwrap_or((price, ""));
    let fraction = format!("{fraction:0<2}");
    whole.parse::<i64>().unwrap() * 100 + fraction.parse::<i64>().unwrap()
}

fn main() {
    let input = std::io::read_to_string(std::io::stdin()).unwrap();
    let mut regions: HashMap<&str, Region> = HashMap::new();
    for line in input.lines().skip(1).filter(|line| !line.is_empty()) {
        let mut fields = line.split(',');
        let name = fields.next().unwrap();
        let product = fields.next().unwrap();
        let units: i64 = fields.next().unwrap().parse().unwrap();
        let cents = units * parse_cents(fields.next().unwrap());
        let region = regions.entry(name).or_default();
        region.cents += cents;
        region.units += units;
        *region.products.entry(product).or_default() += cents;
    }
    let mut ranked: Vec<(&str, Region)> = regions.into_iter().collect();
    ranked.sort_unstable_by_key(|(name, region)| (Reverse(region.cents), *name));
    let mut out = String::new();
    for (name, region) in &ranked {
        let top = region
            .products
            .iter()
            .max_by_key(|&(product, &cents)| (cents, Reverse(*product)))
            .unwrap()
            .0;
        writeln!(
            out,
            "{name} {}.{:02} {} {top}",
            region.cents / 100,
            region.cents % 100,
            region.units
        )
        .unwrap();
    }
    print!("{out}");
}
