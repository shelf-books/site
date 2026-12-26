// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env,
    fmt::Write as _,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
};

const PAGES: [&str; 12] = [
    "Cargo.toml",
    "src/about.rs",
    "src/names",
    "src/openapi.json",
    "src/pages",
    "src/pages.rs",
    "src/sitemap.rs",
    "src/texts",
    "src/texts.rs",
    "src/views.rs",
    "static",
    "templates",
];
const COMPRESSED: [&str; 3] = ["css", "js", "svg"];

fn main() {
    write_texts();
    println!("cargo::rerun-if-changed=src/build.rs");
    println!("cargo::rustc-env=PAGES_HASH={}", pages_hash());
    let output = Path::new(&env::var("OUT_DIR").unwrap()).join("assets");
    fs::create_dir_all(&output).unwrap();

    let mut sources = BTreeMap::new();
    for entry in fs::read_dir("static").unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        sources.insert(name, fs::read(&path).unwrap());
    }
    let names = hashed_names(&sources);

    let mut code = String::from("pub static ASSETS: &[Asset] = &[\n");
    let mut constants = String::new();
    for (name, source) in &sources {
        let hashed = &names[name];
        let content = rewritten(name, source, &names);
        let file = output.join(hashed);
        fs::write(&file, &content).unwrap();
        let extension = name.rsplit('.').next().unwrap();
        let encoded = |suffix: &str, encode: fn(&[u8]) -> Vec<u8>| {
            if !COMPRESSED.contains(&extension) {
                return "None".to_string();
            }
            let path = output.join(format!("{hashed}.{suffix}"));
            fs::write(&path, encode(&content)).unwrap();
            format!("Some(include_bytes!({path:?}))")
        };
        let brotli = encoded("br", brotli);
        let gzip = encoded("gz", gzip);
        writeln!(
            code,
            "    Asset {{ name: {hashed:?}, extension: {extension:?}, \
             plain: include_bytes!({file:?}), brotli: {brotli}, gzip: {gzip} }},"
        )
        .unwrap();
        if name.starts_with("art_") {
            continue;
        }
        let constant = name.to_uppercase().replace('.', "_");
        writeln!(constants, "pub const {constant}: &str = \"/assets/{hashed}\";")
            .unwrap();
    }
    code += "];\n";
    fs::write(output.join("assets.rs"), code + &constants).unwrap();
}

fn write_texts() {
    let files = fs::read_dir("src/texts").unwrap().map(|entry| entry.unwrap().path());
    let files = files.map(|path| {
        let code = path.file_stem().unwrap().to_str().unwrap();
        let names = Path::new("src/names").join(path.file_name().unwrap());
        let [texts, names] = [&path, &names].map(|path| path.canonicalize().unwrap());
        format!("    ({code:?}, include_str!({texts:?}), include_str!({names:?})),\n")
    });
    let files: String = files.collect();
    let code = format!("static FILES: &[(&str, &str, &str)] = &[\n{files}];\n");
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("texts.rs"), code).unwrap();
}

/// Changes when the pages can look different, so that only then they are purged.
fn pages_hash() -> String {
    let mut hash = Sha256::new();
    for path in PAGES {
        println!("cargo::rerun-if-changed={path}");
        let path = Path::new(path);
        let mut files = vec![path.to_path_buf()];
        if path.is_dir() {
            let entries = fs::read_dir(path).unwrap();
            files = entries.map(|entry| entry.unwrap().path()).collect();
            files.sort();
        }
        let shown = |file: &&PathBuf| file.is_file() && !file.ends_with("tests.rs");
        for file in files.iter().filter(shown) {
            hash.update(file.to_str().unwrap());
            hash.update(fs::read(file).unwrap());
        }
    }
    hex(&hash.finalize()[..8])
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hashed_names(sources: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, String> {
    let mut names: BTreeMap<String, String> =
        sources.keys().map(|name| (name.clone(), name.clone())).collect();
    loop {
        let next: BTreeMap<String, String> = sources
            .iter()
            .map(|(name, source)| {
                let hash = Sha256::digest(rewritten(name, source, &names));
                let hash = hex(&hash[..6]);
                let (stem, extension) = name.split_once('.').unwrap();
                (name.clone(), format!("{stem}.{hash}.{extension}"))
            })
            .collect();
        if next == names {
            return names;
        }
        names = next;
    }
}

fn rewritten(name: &str, source: &[u8], names: &BTreeMap<String, String>) -> Vec<u8> {
    let extension = name.rsplit('.').next().unwrap();
    if !COMPRESSED.contains(&extension) {
        return source.to_vec();
    }
    let mut text = String::from_utf8(source.to_vec()).unwrap();
    for (plain, hashed) in names {
        text = text.replace(&format!("/assets/{plain}"), &format!("/assets/{hashed}"));
    }
    text.into_bytes()
}

fn brotli(content: &[u8]) -> Vec<u8> {
    let mut output = Vec::new();
    let mut writer = brotli::CompressorWriter::new(&mut output, 4096, 11, 22);
    writer.write_all(content).unwrap();
    drop(writer);
    output
}

fn gzip(content: &[u8]) -> Vec<u8> {
    let mut encoder =
        flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(content).unwrap();
    encoder.finish().unwrap()
}
