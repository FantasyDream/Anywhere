#[path = "build_support/feature_catalog.rs"]
mod feature_catalog;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let output = std::path::PathBuf::from(std::env::var("OUT_DIR")?);
    println!("cargo:rerun-if-changed=src/features");
    println!("cargo:rerun-if-changed=build_support/feature_catalog.rs");
    let sources = feature_catalog::discover(&root)?;
    feature_catalog::write_or_check(
        &output.join("builtin_feature_catalog.rs"),
        &feature_catalog::render(&sources),
        false,
    )?;
    let directory = root.join("resources/application-history");
    println!("cargo:rerun-if-changed=resources/application-history");
    let mut packages: Vec<_> = std::fs::read_dir(directory)?.collect::<Result<_, _>>()?;
    packages.sort_by_key(|entry| entry.file_name());
    let mut embedded =
        String::from("const BUNDLED_HISTORY_SOURCES: &[(&str, Option<&str>)] = &[\n");
    for package in packages {
        if !package.file_type()?.is_dir() {
            continue;
        }
        // Cargo may reuse the output after the checkout has moved.
        let name = package
            .file_name()
            .into_string()
            .map_err(|_| "invalid history package name")?;
        let resource = |file: &str| {
            let path = format!("/resources/application-history/{name}/{file}");
            format!(r#"include_str!(concat!(env!("CARGO_MANIFEST_DIR"), {path:?}))"#)
        };
        let manifest = resource("source.json");
        let script = if package.path().join("transform.js").is_file() {
            format!("Some({})", resource("transform.js"))
        } else {
            "None".into()
        };
        embedded.push_str(&format!("({manifest}, {script}),\n"));
    }
    embedded.push_str("];\n");
    std::fs::write(output.join("history_sources.rs"), embedded)?;
    Ok(())
}
