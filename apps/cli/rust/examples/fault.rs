//! A hook whose decision fails as its argument says: it must exit 2. For `apps/cli/test/hook-limits.test.ts`.

use blockodile::agents::Agent;

fn deeper(n: u64) -> u64 {
    std::hint::black_box(if n == u64::MAX { 0 } else { deeper(n + 1) + 1 })
}

fn main() {
    blockodile::crash::fail_closed();
    let fault = std::env::args().nth(1);
    let code = blockodile::hook::guarded(Agent::ClaudeCode, move || match fault.as_deref() {
        Some("stack") => Ok(deeper(0).to_string()),
        _ => panic!("a bug"),
    });
    std::process::exit(code);
}
