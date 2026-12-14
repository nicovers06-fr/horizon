//! An original, non-game diagnostic for a separate Android/Bionic process.
use std::io::{self, Write};
use std::process::ExitCode;
use std::time::Duration;

#[cfg(any(target_os = "linux", target_os = "android"))]
unsafe extern "C" {
    fn getppid() -> i32;
    fn getpagesize() -> i32;
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let Some(mode) = args.next() else {
        return ExitCode::from(64);
    };
    if args.next().is_some() {
        return ExitCode::from(64);
    }
    match mode.to_str() {
        Some("probe") | Some("fail") => {
            // SAFETY: POSIX getppid/getpagesize take no arguments and have no side effects.
            let (parent, page_size) = unsafe { (getppid(), getpagesize()) };
            if writeln!(
                io::stdout().lock(),
                "HORIZON_PROBE_V1 {} {parent} {page_size}",
                std::process::id()
            )
            .is_err()
            {
                return ExitCode::from(74);
            }
            if mode == "fail" {
                ExitCode::from(19)
            } else {
                ExitCode::SUCCESS
            }
        }
        Some("timeout") => {
            std::thread::sleep(Duration::from_secs(30));
            ExitCode::from(70)
        }
        _ => ExitCode::from(64),
    }
}
