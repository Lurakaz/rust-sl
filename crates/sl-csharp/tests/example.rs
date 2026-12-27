//! The example in C# has to do the same as the one in Rust.
#[path = "../../../plugins/example/tests/check/mod.rs"]
mod check;

#[test]
#[ignore = "needs `dotnet pack sdk/csharp/Sdk` and `dotnet build sdk/csharp/Example` before"]
fn the_server_loads_and_runs_the_example_in_csharp() {
    check::works(concat!(env!("CARGO_MANIFEST_DIR"), "/../../sdk/csharp/Example/bin/Example.wasm").as_ref());
}
