mod git;
mod pr;
mod qa;
mod requirements;
mod terminal_pr;

fn main() {
    if !std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--terminal-pr")
    {
        eprintln!("Use blockodile herdr to run PR actions.");
        std::process::exit(2);
    }
    if let Err(why) = terminal_pr::run(&std::env::args().skip(2).collect::<Vec<_>>()) {
        eprintln!("{why}");
        std::process::exit(1);
    }
}
