fn main() {
    println!("cargo:rerun-if-changed=../../include/izc.h"); let mut c = cc::Build::new(); if std::env::var("CARGO_CFG_FUZZING").is_ok() { c.compiler("clang").flag("-fsanitize=address").flag("-fsanitize-coverage=inline-8bit-counters,pc-table"); }
    c.file("../../src/izc.c").include("../../include").define("IZC_ASSERT(x)", "((x) ? (void)0 : abort())").opt_level(3).warnings(false).compile("izc")
}
