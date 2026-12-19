//! Programs a test needs from its host. A test whose program is missing
//! prints why and returns, unless `SCRYNE_TEST_REQUIRE` names that program:
//! then it fails, so a runner that installs the program cannot skip the test
//! without anyone noticing.

/// The variable naming the programs that must be present, separated by
/// commas or whitespace: `sshd`, `podman`, `docker`, `node`, `bash`,
/// `shellcheck`, `pwsh`, and the preview tools `pdftoppm`, `pdfinfo`,
/// `ffmpeg` and `ffprobe`.
pub const VARIABLE: &str = "SCRYNE_TEST_REQUIRE";

/// Whether `SCRYNE_TEST_REQUIRE` names `program`.
pub fn required(program: &str) -> bool {
    std::env::var(VARIABLE).is_ok_and(|list| names(&list, program))
}

/// Whether `list` names `program`.
fn names(list: &str, program: &str) -> bool {
    list.split(|c: char| c == ',' || c.is_whitespace()).any(|name| name == program)
}

/// What a test does when `program`, or something its run of `program`
/// needs, is missing: why it skips, or why it fails when it is required.
fn verdict(required: bool, test: &str, program: &str, why: &str) -> Result<String, String> {
    if required {
        Err(format!("{test} needs {program}, which {VARIABLE} requires: {why}"))
    } else {
        Ok(format!("skipped {test}: {why}"))
    }
}

/// Prints why `test` skips; panics instead when `SCRYNE_TEST_REQUIRE` names
/// `program`. The caller returns after it.
pub fn skip(test: &str, program: &str, why: &str) {
    match verdict(required(program), test, program, why) {
        Ok(skipped) => {
            println!("{skipped}");
            eprintln!("{skipped}");
        }
        Err(failed) => panic!("{failed}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_names_programs_by_comma_or_whitespace() {
        assert!(names("sshd", "sshd"));
        assert!(names("node, sshd,podman docker", "podman"));
        assert!(names("node\tdocker", "docker"));
        assert!(!names("", "sshd"));
        assert!(!names("sshd-extra", "sshd"), "whole names only");
        assert!(!names("node", "nod"));
    }

    #[test]
    fn a_missing_program_skips_unless_it_is_required() {
        assert_eq!(
            verdict(false, "ssh_route", "sshd", "no sshd on this host"),
            Ok("skipped ssh_route: no sshd on this host".into())
        );
        let failed = verdict(true, "ssh_route", "sshd", "no sshd on this host").unwrap_err();
        assert!(failed.contains("SCRYNE_TEST_REQUIRE") && failed.contains("no sshd on this host"), "{failed}");
    }
}
