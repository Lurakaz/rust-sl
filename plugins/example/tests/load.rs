//! Loads the library like the server does.
mod check;

use std::path::PathBuf;

/// Cargo builds the cdylib along with this test, but does not say where.
fn library() -> PathBuf {
    let name = format!("{}example{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    let exe = std::env::current_exe().unwrap();
    // target/debug/build/example/<hash>/out/load-<hash>, or target/debug/deps/load-<hash>
    // for older versions of Cargo.
    let mut found: Vec<PathBuf> = vec![exe.with_file_name(&name)];
    let units = exe.ancestors().nth(3).and_then(|d| d.read_dir().ok()).into_iter().flatten().flatten();
    found.extend(units.map(|u| u.path().join("out").join(&name)));
    let built = |p: &PathBuf| p.metadata().and_then(|m| m.modified()).ok();
    found.into_iter().filter(|p| p.exists()).max_by_key(built).expect("the cdylib of the example")
}

#[test]
fn the_server_loads_and_runs_the_example() {
    check::works(&library());
}
