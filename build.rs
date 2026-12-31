fn main() {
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
