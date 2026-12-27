//! `cargo run -p sl-csharp` writes the generated files of `sdk/csharp`.
//! `cargo run -p sl-csharp -- samples <file>` writes what `sdk/csharp/Tests` compares with.
fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [command, path] = args.as_slice() {
        assert_eq!(command, "samples");
        return std::fs::write(path, sl_csharp::samples(20));
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../sdk/csharp");
    for (path, text) in sl_csharp::files() {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, text)?;
    }
    Ok(())
}
