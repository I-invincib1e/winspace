#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod desktop;

#[cfg(all(windows, feature = "assistant"))]
mod assistant;

#[cfg(any(windows, test))]
mod skin;

#[cfg(windows)]
fn main() -> std::io::Result<()> {
    desktop::run()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("INV Island requires Windows. Run cargo test --lib for the portable model.");
    std::process::ExitCode::FAILURE
}
