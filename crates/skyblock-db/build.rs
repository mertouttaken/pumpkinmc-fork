#[allow(
    clippy::print_stdout,
    reason = "Cargo reads build instructions from stdout"
)]
fn main() {
    println!("cargo:rerun-if-changed=migrations");
}
