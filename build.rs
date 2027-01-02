fn main() {
    // Without this file the blocker misses ads inside pages, such as YouTube's, and says nothing.
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let scriptlets = out.ancestors().find(|p| p.ends_with("build")).unwrap().with_file_name("ubo-scriptlets.json");
    println!("cargo:rerun-if-changed={}", scriptlets.display());
    if !scriptlets.is_file() {
        println!("cargo:warning=No ubo-scriptlets.json beside the program, so YouTube will show ads. Run scripts\\get-ubo.ps1.");
    }
    println!("cargo:rerun-if-changed=assets/searchit.ico");
    println!("cargo:rerun-if-changed=assets/searchit.manifest");
    winresource::WindowsResource::new()
        .set_manifest(include_str!("assets/searchit.manifest"))
        .set_icon("assets/searchit.ico")
        .set("FileDescription", "SearchIt")
        .set("ProductName", "SearchIt")
        .compile()
        .expect("Could not embed the SearchIt icon");
}
