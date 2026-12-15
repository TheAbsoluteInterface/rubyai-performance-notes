//! `ruby-notes` — desktop app + headless CLI for the Ruby Notes vault engine.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = ruby_notes::cli::run(args);
    std::process::exit(code);
}
