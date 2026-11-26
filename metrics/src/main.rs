use std::path::Path;
use std::process::ExitCode;

use keel_metrics::error::Error;
use keel_metrics::report::{analyze, render_detail};

const USAGE: &str = "keel-metrics <dir> [--detail] | --version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("keel-metrics: {e}");
            ExitCode::from(e.exit_code() as u8)
        }
    }
}

fn run(args: &[&str]) -> Result<String, Error> {
    match args {
        ["--version"] => Ok(format!("keel-metrics {}\n", env!("CARGO_PKG_VERSION"))),
        [dir] => {
            let analysis = analyze(Path::new(dir))?;
            let json = serde_json::to_string(&analysis.metrics).expect("metrics serialize");
            Ok(format!("{json}\n"))
        }
        [dir, "--detail"] | ["--detail", dir] => Ok(render_detail(&analyze(Path::new(dir))?)),
        _ => Err(Error::Usage(USAGE.to_string())),
    }
}
