// Give both executables the same Windows shell identity before creating windows.
pub fn set() {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(id: *const u16) -> i32;
    }
    // SAFETY: w! supplies a static, null-terminated UTF-16 string.
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(windows::core::w!("SearchIt.Browser").as_ptr());
    }
}
