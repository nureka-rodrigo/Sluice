//! Which package a program is from, and whether its file is still the one that
//! came with it: what Linux has in place of a publisher's signature. What only
//! reads text builds on every system, for its tests.

/// The app store a program is from. Their folders belong to the system, which
/// checks what goes into them.
fn from_store(path: &str) -> Option<String> {
    let name = |folder: &str| {
        let (name, rest) = path.strip_prefix(folder)?.split_once('/')?;
        (!name.is_empty() && !rest.is_empty()).then(|| name.to_owned())
    };
    name("/snap/")
        .map(|name| format!("the Snap {name}"))
        .or_else(|| name("/var/lib/flatpak/app/").map(|name| format!("the Flatpak {name}")))
}

/// Whether `path` is on another computer, by the text of
/// `/proc/self/mountinfo`. Looking at the file itself could wait for it.
fn is_remote(mounts: &str, path: &str) -> bool {
    const REMOTE: [&str; 9] = [
        "nfs", "nfs4", "cifs", "smb3", "smbfs", "ceph", "9p", "afs", "autofs",
    ];
    let holds = |at: &str| {
        at == "/"
            || path
                .strip_prefix(at)
                .is_some_and(|rest| rest.starts_with('/'))
    };
    mounts
        .lines()
        .filter_map(|line| {
            let (mount, source) = line.split_once(" - ")?;
            // Spaces are written as `\040`.
            let at = mount.split(' ').nth(4)?.replace("\\040", " ");
            holds(&at).then(|| (at.len(), source.split(' ').next().unwrap_or_default()))
        })
        // Of two at one place the later one is on top.
        .max_by_key(|(length, _)| *length)
        .is_some_and(|(_, kind)| {
            // `fuse.sshfs` and the like, but not a disk that FUSE reads.
            REMOTE.contains(&kind) || (kind.starts_with("fuse.") && !kind.contains("ntfs"))
        })
}

/// The package in what `dpkg-query -S` prints: `name: /path`, or several names
/// with commas.
fn owner_in(output: &str) -> Option<&str> {
    let line = output
        .lines()
        .find(|line| !line.starts_with("diversion ") && line.contains(": /"))?;
    line.split(": /").next()?.split(',').next()
}

/// The checksum of `path` in a list of `<sum>  <path without the first slash>`.
fn sum_in<'a>(list: &'a str, path: &str) -> Option<&'a str> {
    let path = path.strip_prefix('/')?;
    list.lines()
        .filter_map(|line| line.split_once("  "))
        .find(|(_, of)| *of == path)
        .map(|(sum, _)| sum)
}

/// `path` as packages may have it: from before `/bin` and `/lib` moved into
/// `/usr`.
fn spellings(path: &str) -> Vec<&str> {
    let moved = ["/usr/bin/", "/usr/sbin/", "/usr/lib/", "/usr/lib64/"];
    let old = path
        .strip_prefix("/usr")
        .filter(|_| moved.iter().any(|folder| path.starts_with(folder)));
    std::iter::once(path).chain(old).collect()
}

#[cfg(target_os = "linux")]
pub use here::{is_here, verify};

#[cfg(target_os = "linux")]
mod here {
    use std::path::Path;
    use std::process::{Command, Stdio};

    use super::{from_store, is_remote, owner_in, spellings, sum_in};
    use crate::signature::{Checked, Signature};

    pub fn is_here(path: &str) -> bool {
        path.starts_with('/')
            && std::fs::read_to_string("/proc/self/mountinfo")
                .is_ok_and(|mounts| !is_remote(&mounts, path))
    }

    /// What a command prints, also when it fails: some of what was asked for
    /// may be missing. `None` when it cannot run.
    fn output(program: &str, args: &[&str]) -> Option<String> {
        let done = Command::new(program)
            .args(args)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output()
            .ok()?;
        Some(String::from_utf8_lossy(&done.stdout).into_owned())
    }

    /// The checksum that `md5sum` and its relatives print for one file.
    fn sum(program: &str, path: &str) -> Option<String> {
        let printed = output(program, &["--", path])?;
        // A backslash stands before one whose path has odd characters in it.
        let sum = printed.trim_start_matches('\\').split(' ').next()?;
        (!sum.is_empty()).then(|| sum.to_owned())
    }

    pub fn verify(path: &Path) -> Checked {
        let Some(path) = path.to_str() else {
            return Signature::Unknown.into();
        };
        if let Some(store) = from_store(path) {
            return Checked {
                signature: Signature::Signed,
                by: Some(store),
            };
        }
        let checked = if Path::new("/var/lib/dpkg/status").exists() {
            dpkg(path)
        } else {
            rpm(path)
        };
        checked.unwrap_or_else(|| Signature::Unknown.into())
    }

    /// What is known of a program from a package, by the checksum its file
    /// should have and the one it has.
    fn from_package(name: &str, should: Option<&str>, has: Option<&str>) -> Checked {
        let signature = match (should, has) {
            (Some(should), Some(has)) if should != has => Signature::Broken,
            // It cannot be read.
            (Some(_), None) => Signature::Unknown,
            _ => Signature::Signed,
        };
        Checked {
            by: (signature == Signature::Signed).then(|| format!("the package {name}")),
            signature,
        }
    }

    fn dpkg(path: &str) -> Option<Checked> {
        // These would be searched for as a pattern.
        if path.contains(['*', '?', '[', '\\']) {
            return None;
        }
        let spellings = spellings(path);
        let args: Vec<&str> = ["-S", "--"].into_iter().chain(spellings.clone()).collect();
        let found = output("dpkg-query", &args)?;
        let Some(package) = owner_in(&found) else {
            return Some(Signature::Unsigned.into());
        };
        let name = package.split(':').next().unwrap_or(package);
        // Some packages have no list, and some files are not in it.
        let list = [package, name].iter().find_map(|name| {
            std::fs::read_to_string(format!("/var/lib/dpkg/info/{name}.md5sums")).ok()
        });
        let should = list
            .as_deref()
            .and_then(|list| spellings.iter().find_map(|path| sum_in(list, path)));
        let has = should.and_then(|_| sum("md5sum", path));
        Some(from_package(name, should, has.as_deref()))
    }

    fn rpm(path: &str) -> Option<Checked> {
        let ask = |format: &str| output("rpm", &["-qf", "--qf", format, "--", path]);
        // One that no package has is named in an error, on the same output.
        let about = ask("package\t%{NAME}\t%{FILEDIGESTALGO}\n")?;
        let Some(about) = about.lines().find_map(|l| l.strip_prefix("package\t")) else {
            return Some(Signature::Unsigned.into());
        };
        let (name, algorithm) = about.split_once('\t')?;
        let list = ask("[%{FILEDIGESTS}  %{FILENAMES}\n]")?;
        let should = list
            .lines()
            .filter_map(|line| line.split_once("  "))
            .find(|(sum, of)| *of == path && !sum.is_empty())
            .map(|(sum, _)| sum);
        // The numbers that OpenPGP has for them.
        let program = match algorithm {
            "1" | "(none)" => "md5sum",
            "8" => "sha256sum",
            "10" => "sha512sum",
            _ => return Some(from_package(name, None, None)),
        };
        let has = should.and_then(|_| sum(program, path));
        Some(from_package(name, should, has.as_deref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stores_are_known_by_their_folder() {
        let store = |path| from_store(path);
        assert_eq!(
            store("/snap/firefox/current/usr/lib/firefox/firefox").as_deref(),
            Some("the Snap firefox")
        );
        assert_eq!(
            store("/var/lib/flatpak/app/org.gimp.GIMP/current/active/files/bin/gimp").as_deref(),
            Some("the Flatpak org.gimp.GIMP")
        );
        // Anyone can make this one.
        assert_eq!(store("/home/a/.local/share/flatpak/app/x/files/x"), None);
        assert_eq!(store("/snap/firefox"), None);
        assert_eq!(store("/usr/bin/curl"), None);
    }

    #[test]
    fn what_is_on_another_computer_is_known_without_looking() {
        let mounts = "22 1 8:2 / / rw,relatime shared:1 - ext4 /dev/sda2 rw\n\
                      90 22 0:50 / /home/a/net\\040work rw - cifs //nas/files rw\n\
                      91 22 0:51 / /mnt/far rw - fuse.sshfs me@far:/ rw\n\
                      92 22 0:52 / /mnt/usb rw - fuseblk /dev/sdb1 rw\n";
        for (path, remote) in [
            ("/usr/bin/curl", false),
            ("/home/a/net work/tool", true),
            ("/home/a/net workshop/tool", false),
            ("/mnt/far/tool", true),
            ("/mnt/usb/tool", false),
        ] {
            assert_eq!(is_remote(mounts, path), remote, "{path}");
        }
    }

    #[test]
    fn the_owner_is_the_first_package_that_has_the_file() {
        assert_eq!(owner_in("curl: /usr/bin/curl\n"), Some("curl"));
        assert_eq!(
            owner_in("libc6:amd64, libc6:i386: /usr/lib/ld.so\n"),
            Some("libc6:amd64")
        );
        let diverted =
            "diversion by dash from: /bin/sh\ndiversion by dash to: /bin/sh.x\ndash: /bin/sh\n";
        assert_eq!(owner_in(diverted), Some("dash"));
        assert_eq!(owner_in(""), None);
    }

    #[test]
    fn a_checksum_is_that_of_the_whole_path() {
        let list = "aa  usr/bin/curl\nbb  usr/bin/curl-config\n";
        assert_eq!(sum_in(list, "/usr/bin/curl"), Some("aa"));
        assert_eq!(sum_in(list, "/bin/curl"), None);
        assert_eq!(spellings("/usr/bin/curl"), ["/usr/bin/curl", "/bin/curl"]);
        assert_eq!(spellings("/usr/share/a/b"), ["/usr/share/a/b"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_program_of_this_system_is_told_from_one_of_our_own() {
        use crate::signature::Signature;
        // One that this kind of system always has, and its package.
        let (path, by) = if std::path::Path::new("/var/lib/dpkg/status").exists() {
            ("/usr/bin/apt-get", "the package apt")
        } else {
            ("/usr/bin/rpm", "the package rpm")
        };
        let system = verify(std::path::Path::new(path));
        assert_eq!(system.signature, Signature::Signed, "{system:?}");
        assert_eq!(system.by.as_deref(), Some(by));
        let own = std::env::current_exe().unwrap();
        assert!(is_here(own.to_str().unwrap()));
        assert_eq!(verify(&own).signature, Signature::Unsigned);
    }
}
