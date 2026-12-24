// What a test needs of the machine (ADR-0066). A test that did not run has no result, and one that returns early is
// counted among those that passed: so what is missing fails the test, and the message says how to get it.
//
// tests/common/mod.rs takes this same file, since the library that the integration tests link is built without
// `cfg(test)`.

use std::process::{Command, Output};

/// Fails the test unless `program` starts. It is started outside the repository, where the fixtures are: the programs
/// of rustup choose their toolchain by the directory, unless `cargo test` has named one.
pub fn needs(program: &str) {
    let started = Command::new(program)
        .arg("--version")
        .current_dir(std::env::temp_dir())
        .output();
    let said = match started {
        Ok(output) if output.status.success() => return,
        Ok(output) => text(&output),
        Err(error) => error.to_string(),
    };
    let remedy = match program {
        "cargo" | "rust-analyzer" => {
            "It is a component of the toolchain that rust-toolchain.toml names: run `rustup component add \
             rust-analyzer` in the repository, and start the tests with `cargo test`."
        }
        _ => "Install it, and start the tests again.",
    };
    panic!("this test needs `{program}`, which does not start: {said}\n{remedy}");
}

/// Runs `test` where a mode is kept to. Root reads a directory whatever its mode says, so as root the test `name` (its
/// whole path) is started once more without that privilege, and that run is the result.
#[cfg(unix)]
pub fn without_roots_access(name: &str, test: impl FnOnce()) {
    const AGAIN: &str = "CODEBASE_TEST_WITHOUT_ROOTS_ACCESS";
    if !reads_a_locked_directory() {
        test();
    } else {
        assert!(
            std::env::var_os(AGAIN).is_none(),
            "a directory of mode 000 can be read without root's access too: the file system of {} does not keep to modes",
            std::env::temp_dir().display()
        );
        let again = Command::new("setpriv")
            .arg("--bounding-set=-dac_override,-dac_read_search")
            .arg(std::env::current_exe().expect("the program of the tests"))
            .args(["--exact", name])
            .env(AGAIN, "1")
            .output()
            .unwrap_or_else(|e| panic!("setpriv: {e}. Start the tests as a user other than root."));
        let said = text(&again);
        assert!(
            again.status.success() && said.contains("test result: ok. 1 passed"),
            "{name}, without root's access:\n{said}"
        );
    }
}

#[cfg(unix)]
fn reads_a_locked_directory() -> bool {
    use std::os::unix::fs::PermissionsExt;
    let mode = |path: &std::path::Path, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod")
    };
    let locked = tempfile::tempdir().expect("tempdir");
    mode(locked.path(), 0o000);
    let read = std::fs::read_dir(locked.path()).is_ok();
    mode(locked.path(), 0o700);
    read
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}
