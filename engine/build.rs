fn main() {
    // Use the compact Windows segment heap for the engine only.
    winresource::WindowsResource::new()
        .set_manifest(include_str!("engine.manifest"))
        .compile()
        .expect("compile Servo executable resources");
}
