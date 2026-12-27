use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

// Without a cap a hostile word could take all memory, and the system would end the hook: an allow.
const MAX_MEMORY: usize = 1024 * 1024 * 1024;

/// The system's allocator, with a cap: past it an allocation fails, which aborts (see `crash`).
struct Capped;

static USED: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static ALLOCATOR: Capped = Capped;

// SAFETY: every call goes to `System` as it came, or fails with null, which the contract allows.
unsafe impl GlobalAlloc for Capped {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if USED.fetch_add(layout.size(), Relaxed) + layout.size() > MAX_MEMORY {
            USED.fetch_sub(layout.size(), Relaxed);
            return std::ptr::null_mut();
        }
        // SAFETY: the caller's contract is `System`'s.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        USED.fetch_sub(layout.size(), Relaxed);
        // SAFETY: `ptr` came from `System` with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if USED.fetch_add(size, Relaxed) + size > MAX_MEMORY {
            USED.fetch_sub(size, Relaxed);
            return std::ptr::null_mut();
        }
        USED.fetch_sub(layout.size(), Relaxed);
        // SAFETY: the caller's contract is `System`'s.
        unsafe { System.realloc(ptr, layout, size) }
    }
}

fn main() {
    // Before anything else: a hook that ends any other way than 0 or 2 is an allow.
    blockodile::crash::fail_closed();
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let arg = |i: usize| args.get(i).map(String::as_str);
    let code = if arg(0) == Some("hook") {
        blockodile::hook::hook(arg(1), arg(2))
    } else {
        let name = arg(0).unwrap_or("");
        let _ = writeln!(
            std::io::stderr(),
            "blockodile: \"{name}\" is not in the Rust version yet."
        );
        2
    };
    std::process::exit(code);
}
