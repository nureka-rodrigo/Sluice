//! Compiles the kernel part with clang. Only for Linux: elsewhere this crate
//! is just its parsers.

use std::path::PathBuf;
use std::process::Command;

const SOURCE: &str = "bpf/sluice.bpf.c";

fn main() {
    println!("cargo:rerun-if-changed={SOURCE}");
    println!("cargo:rerun-if-env-changed=CLANG");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("sluice.bpf.o");
    let clang = std::env::var("CLANG").unwrap_or_else(|_| "clang".to_owned());
    let mut command = Command::new(&clang);
    command.args(["-target", "bpf", "-O2", "-g", "-Wall", "-Werror"]);
    // Debian and Ubuntu keep <asm/types.h> in a folder named for the machine,
    // which clang does not look in when it builds for BPF.
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let headers = format!("/usr/include/{arch}-linux-gnu");
    if std::path::Path::new(&headers).is_dir() {
        command.arg(format!("-I{headers}"));
    }
    command.args(["-c", SOURCE, "-o"]).arg(&out);
    match command.status() {
        Ok(status) if status.success() => {}
        Ok(status) => panic!(
            "{clang} could not build {SOURCE} ({status}). It needs the headers of libbpf \
             (libbpf-dev on Debian and Ubuntu, libbpf-devel on Fedora)"
        ),
        Err(e) => panic!("could not run {clang} ({e}). Install clang to build Sluice on Linux"),
    }
}
