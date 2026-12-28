//! Compiles the kernel part with clang. Only for Linux: elsewhere this crate
//! is just its parsers.

include!("../bpf-build.rs");

fn main() {
    build("bpf/sluice.bpf.c");
}
