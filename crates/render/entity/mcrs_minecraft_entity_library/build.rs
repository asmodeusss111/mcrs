#![expect(
    clippy::unwrap_used,
    reason = "a build script has no caller to return an error to"
)]
#![expect(
    clippy::disallowed_methods,
    reason = "a build script reads the variables cargo sets for it"
)]

use std::fmt::Write as _;
use std::path::PathBuf;

const WORKSPACE_ROOT: &str = "../../../..";

const FOLDERS: [&str; 5] = [
    "entity",
    "animations",
    "animation_controllers",
    "geometry",
    "render_controllers",
];

fn main() {
    let root = PathBuf::from(WORKSPACE_ROOT).join("assets/mcrs/entity");
    println!("cargo::rerun-if-changed={}", root.display());
    let mut files = Vec::new();
    for folder in FOLDERS {
        let directory = root.join(folder);
        if !directory.exists() {
            continue;
        }
        for entry in std::fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path
                .extension()
                .is_some_and(|extension| extension == "json")
            {
                let name = path.file_name().unwrap().to_str().unwrap().to_owned();
                files.push((format!("{folder}/{name}"), path));
            }
        }
    }
    files.sort();
    let mut source = format!(
        "pub const REPOSITORY_PACK: [(&str, &str); {}] = [\n",
        files.len()
    );
    for (name, path) in &files {
        writeln!(
            source,
            "    ({name:?}, include_str!({:?})),",
            path.canonicalize().unwrap().display().to_string()
        )
        .unwrap();
    }
    source.push_str("];\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("repository_pack.rs");
    std::fs::write(out, source).unwrap();
}
