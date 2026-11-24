//! Embeds everything under `static/` into the binary, and bundles `static/widgets/*.js` and
//! `*.css` into one `widgets.js` and `widgets.css`, so adding a widget needs no list to update.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "woff2" => "font/woff2",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let stat = root.join("static");
    println!("cargo:rerun-if-changed=static");

    let mut files = Vec::new();
    walk(&stat, &mut files);

    // One bundle for the widget renderers, in name order.
    let mut bundle = String::from("// Generated from static/widgets/*.js by build.rs\n");
    let mut widget_files: Vec<_> = files
        .iter()
        .filter(|p| {
            p.parent() == Some(&stat.join("widgets")) && p.extension().is_some_and(|e| e == "js")
        })
        .cloned()
        .collect();
    widget_files.sort();
    for p in &widget_files {
        println!("cargo:rerun-if-changed={}", p.display());
        let _ = writeln!(
            bundle,
            "\n// --- {} ---",
            p.file_name().unwrap().to_string_lossy()
        );
        bundle.push_str(&fs::read_to_string(p).unwrap());
    }
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    fs::write(out.join("widgets.js"), &bundle).unwrap();

    // Widget styles, likewise: static/widgets/*.css into one widgets.css.
    let mut css = String::from("/* Generated from static/widgets/*.css by build.rs */\n");
    for p in files.iter().filter(|p| {
        p.parent() == Some(&stat.join("widgets")) && p.extension().is_some_and(|e| e == "css")
    }) {
        let _ = writeln!(
            css,
            "\n/* --- {} --- */",
            p.file_name().unwrap().to_string_lossy()
        );
        css.push_str(&fs::read_to_string(p).unwrap());
    }
    fs::write(out.join("widgets.css"), &css).unwrap();

    let mut code = String::from("pub const ASSETS: &[Asset] = &[\n");
    for p in &files {
        println!("cargo:rerun-if-changed={}", p.display());
        let rel = p
            .strip_prefix(&stat)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel.starts_with("widgets/") || rel.ends_with(".DS_Store") {
            continue;
        }
        let _ = writeln!(
            code,
            "    Asset {{ path: {rel:?}, content_type: {:?}, body: include_bytes!({:?}) }},",
            content_type(&rel),
            p.display().to_string()
        );
    }
    let _ = writeln!(
        code,
        "    Asset {{ path: \"widgets.js\", content_type: \"text/javascript; charset=utf-8\", body: include_bytes!({:?}) }},",
        out.join("widgets.js").display().to_string()
    );
    let _ = writeln!(
        code,
        "    Asset {{ path: \"widgets.css\", content_type: \"text/css; charset=utf-8\", body: include_bytes!({:?}) }},",
        out.join("widgets.css").display().to_string()
    );
    code.push_str("];\n");
    fs::write(out.join("assets.rs"), code).unwrap();
}
