//! Packs the third-party notices (600 KB of text) for About → Licences, to a twelfth of their
//! size: the web app's one file has a size limit.

use std::path::Path;

fn main() {
    let notices = "../../THIRD-PARTY-NOTICES.txt";
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed={notices}");
    let text = std::fs::read(notices).expect("THIRD-PARTY-NOTICES.txt is in the repository");
    let packed = miniz_oxide::deflate::compress_to_vec_zlib(&text, 9);
    let out = std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR");
    std::fs::write(Path::new(&out).join("notices.z"), packed).expect("OUT_DIR can be written to");
}
