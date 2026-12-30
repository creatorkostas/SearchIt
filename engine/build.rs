fn main() {
    winresource::WindowsResource::new()
        .set("FileDescription", "SearchIt Servo renderer")
        .set("ProductName", "SearchIt")
        .compile()
        .expect("compile Servo executable resources");
}
