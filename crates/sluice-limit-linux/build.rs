//! Compiles the kernel part with clang, only for Linux.

include!("../bpf-build.rs");

fn main() {
    build("bpf/limit.bpf.c");
}
