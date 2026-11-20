//! Tells the build whether the screens are built, so that a release binary embeds
//! them and a checkout without them still compiles.

use std::path::Path;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(has_dist)");
    println!("cargo::rerun-if-changed=../../web/dist/index.html");
    if Path::new("../../web/dist/index.html").exists() {
        println!("cargo::rustc-cfg=has_dist");
    }
}
