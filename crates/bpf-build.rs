// Compiles eBPF programs with clang. Included by the build scripts of the crates that have one.

use std::path::Path;
use std::process::Command;

/// Compiles `source` to `<name>.o` in the output folder, for Linux only.
pub fn build(source: &str) {
    println!("cargo:rerun-if-changed={source}");
    println!("cargo:rerun-if-env-changed=CLANG");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux") {
        return;
    }
    let name = Path::new(source).file_stem().unwrap();
    let out = Path::new(&std::env::var_os("OUT_DIR").unwrap())
        .join(name)
        .with_extension("bpf.o");
    let clang = std::env::var("CLANG").unwrap_or_else(|_| "clang".to_owned());
    let mut command = Command::new(&clang);
    command.args(["-target", "bpf", "-O2", "-g", "-Wall", "-Werror"]);
    // Debian and Ubuntu keep <asm/types.h> in a folder named for the machine,
    // which clang does not look in when it builds for BPF.
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap();
    let headers = format!("/usr/include/{arch}-linux-gnu");
    if Path::new(&headers).is_dir() {
        command.arg(format!("-I{headers}"));
    }
    command.args(["-c", source, "-o"]).arg(&out);
    match command.status() {
        Ok(status) if status.success() => {}
        Ok(status) => panic!(
            "{clang} could not build {source} ({status}). It needs the headers of libbpf \
             (libbpf-dev on Debian and Ubuntu, libbpf-devel on Fedora)"
        ),
        Err(e) => panic!("could not run {clang} ({e}). Install clang to build Sluice on Linux"),
    }
}
