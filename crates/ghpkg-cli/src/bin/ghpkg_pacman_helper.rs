//! Narrow privileged Polkit helper binary for `ghpkg`.
//!
//! Only executes validated `/usr/bin/pacman` operations scoped by
//! [`ghpkg_core::helper_policy`].

#![forbid(unsafe_code)]

use std::env;
use std::process::{Command, ExitCode};

use ghpkg_core::helper_policy::parse_and_validate;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let action = match parse_and_validate(&args) {
        Ok(valid) => valid,
        Err(msg) => {
            eprintln!("ghpkg-pacman-helper: {msg}");
            return ExitCode::from(2);
        }
    };

    let status = Command::new("/usr/bin/pacman")
        .env("LC_ALL", "C")
        .args(action.pacman_args())
        .status();

    match status {
        Ok(st) => {
            let code = st.code().and_then(|c| u8::try_from(c).ok()).unwrap_or(1);
            ExitCode::from(code)
        }
        Err(err) => {
            eprintln!("ghpkg-pacman-helper: failed to execute /usr/bin/pacman: {err}");
            ExitCode::FAILURE
        }
    }
}
