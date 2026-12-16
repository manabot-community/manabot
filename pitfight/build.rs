use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=data/printings.tsv");
    let mut data = Vec::new();
    let mut last = 0;
    for line in include_str!("data/printings.tsv").lines() {
        let (printing, oracle) = line.split_once('\t').unwrap();
        let parse = |s: &str| u128::from_str_radix(&s.replace('-', ""), 16).unwrap();
        let key = parse(printing);
        assert!(key > last, "duplicate or unordered printing {printing}");
        last = key;
        data.extend(key.to_be_bytes());
        data.extend(parse(oracle).to_be_bytes());
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("printings.bin"),
        data,
    )
    .unwrap();
}
