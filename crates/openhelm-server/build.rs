fn main() {
    if std::path::Path::new("../../frontend/dist/openhelm/browser").exists() {
        println!("cargo:rerun-if-changed=../../frontend/dist/openhelm/browser");
    }
}
