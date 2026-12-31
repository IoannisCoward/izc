fn main() { println!("cargo:rerun-if-changed=../../include/izc.h"); cc::Build::new().file("../../src/izc.c").include("../../include").opt_level(3).warnings(false).compile("izc") }
