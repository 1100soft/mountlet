//! Command line options. Without one of them, the app starts.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::Path;
use std::process::exit;

fn main() {
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let mut path = |name: &str| {
            arguments.next().unwrap_or_else(|| {
                eprintln!("usage: mountlet {argument} <{name}>");
                exit(2)
            })
        };
        match argument.as_str() {
            "--version" => {
                println!("Mountlet {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--license-diagnostics" => {
                if let Err(error) = mountlet::write_license_diagnostics(Path::new(&path("path"))) {
                    eprintln!("{error}");
                    exit(1);
                }
                return;
            }
            // Tests of installed packages on Windows start the app through Explorer, which
            // does not pass on changes of the environment. So this option sets the variable
            // that `startup_smoke.rs` reads.
            "--startup-smoke" => {
                std::env::set_var("MOUNTLET_STARTUP_SMOKE", path("marker-path"));
            }
            _ => {}
        }
    }
    mountlet::run();
}
