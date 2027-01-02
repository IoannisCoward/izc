#!/bin/bash
# Lines of C and Rust that no comparison runs: what may differ unseen. Needs clang, and nightly Rust of the same LLVM. Takes seconds for each test, or 3.
unset SECONDS; export SECONDS=${1:-3}; cd "$(dirname "$0")" && export CARGO_BUILD_TARGET=$(rustc -vV | sed -n 's/host: //p') T=${CARGO_TARGET_DIR:-$PWD/target}/coverage
runtime=$(clang --print-libgcc-file-name --rtlib=compiler-rt | sed 's/builtins/profile/')
missed() {  # name, files
    local run=$(cargo +nightly test --release --target-dir $T/$1 --no-run 2>&1 | sed -n 's/.*same.rs (\(.*\))/\1/p') x=$T/$1; rm -f $x.*
    LLVM_PROFILE_FILE=$x.raw $run --test-threads 1 > $x.log || { cat $x.log; exit 1; }; llvm-profdata merge $x.raw -o $x.data
    llvm-cov show $run -instr-profile=$x.data "${@:2}" | grep -E '^ +[0-9]+\| +0\||^/' | grep -vE '\| +0\|[ })]*$' > $x.txt
}
RUSTFLAGS=-Cinstrument-coverage missed rust $(realpath ../src/*.rs ../src/known/*.rs) &
CC=clang CFLAGS='-fprofile-instr-generate -fcoverage-mapping' RUSTFLAGS="-Clink-args=-u__llvm_profile_runtime -Clink-arg=$runtime -Clink-arg=-lc" missed c $(realpath ../../include/izc.h) & wait; cat $T/c.txt $T/rust.txt
