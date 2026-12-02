use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=../DESIGN.md");
    let design = fs::read_to_string("../DESIGN.md").expect("read DESIGN.md");
    let mut source = String::new();
    let mut lines = design.lines();
    assert!(lines.any(|line| line == "colors:"), "colors section");
    for line in lines.take_while(|line| line.starts_with("  ")) {
        let (name, value) = line.trim().split_once(": ").expect("color token");
        let rgb = u32::from_str_radix(value.trim_matches('"').trim_start_matches('#'), 16)
            .expect("hex color");
        let colorref = ((rgb & 0xff) << 16) | (rgb & 0xff00) | (rgb >> 16);
        source.push_str(&format!(
            "pub const {}: u32 = {colorref:#08x};\n",
            name.replace('-', "_").to_uppercase()
        ));
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("colors.rs"),
        source,
    )
    .expect("write Windows tokens");
}
