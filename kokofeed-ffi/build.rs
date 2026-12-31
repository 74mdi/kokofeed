// The core's own build id, compiled in so any client can say which core it is running.
//
// A generated library sitting next to fresh UI is the one stale thing a build will happily reuse,
// and the cost of not noticing is a client that describes work which is not in the file it ships.
// The id is the commit the core was built from, with -dirty when the tree had changes.
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../.git/HEAD");
    println!("cargo:rerun-if-changed=src/lib.rs");
    let id = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    let dirty = Command::new("git")
        .args(["status", "--porcelain", "--untracked-files=no"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false);
    let id = if dirty { format!("{id}-dirty") } else { id };
    println!("cargo:rustc-env=KOKOFEED_CORE_BUILD_ID={id}");
}
