use std::io::{self, Write};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let mut err = io::stderr();
    let code = tactmap::cli::run(&args, &mut out, &mut err);
    let _ = out.flush();
    std::process::exit(code);
}
