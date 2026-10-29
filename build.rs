//! Generate a deterministic embedded-asset table only for full distribution builds.

use std::{
    env,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_EMBED_UI");
    if env::var_os("CARGO_FEATURE_EMBED_UI").is_none() {
        return Ok(());
    }
    println!("cargo:rerun-if-changed=ui/dist");
    let root = Path::new("ui/dist").canonicalize().map_err(|_| {
        io::Error::other(
            "embedded UI is missing; run `npm ci --prefix ui && npm run build --prefix ui` first",
        )
    })?;
    if !root.join("index.html").is_file() {
        return Err(io::Error::other(
            "ui/dist/index.html is missing; run `npm run build --prefix ui`",
        )
        .into());
    }
    let mut files = Vec::new();
    collect(&root, &mut files)?;
    files.sort();
    let mut table = String::from("static ASSETS: &[(&str, &[u8])] = &[\n");
    for file in files {
        let relative = file
            .strip_prefix(&root)?
            .to_string_lossy()
            .replace('\\', "/");
        writeln!(
            table,
            "({relative:?}, include_bytes!({:?})),",
            file.to_string_lossy()
        )?;
    }
    table.push_str("];\n");
    fs::write(Path::new(&env::var("OUT_DIR")?).join("ui_assets.rs"), table)?;
    Ok(())
}

fn collect(directory: &Path, output: &mut Vec<PathBuf>) -> io::Result<()> {
    for item in fs::read_dir(directory)? {
        let item = item?;
        let kind = item.file_type()?;
        if kind.is_symlink() {
            return Err(io::Error::other(
                "UI distribution must not contain symbolic links",
            ));
        }
        if kind.is_dir() {
            collect(&item.path(), output)?;
        } else if kind.is_file() {
            output.push(item.path());
        }
    }
    Ok(())
}
