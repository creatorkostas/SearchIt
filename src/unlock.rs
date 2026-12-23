//! Asks Windows to confirm who is at the PC before a saved password is shown.
use std::sync::atomic::{AtomicBool, Ordering};
use windows::{
    Security::Credentials::UI::{UserConsentVerificationResult as Answer, UserConsentVerifier},
    Win32::{
        Foundation::*,
        Security::{Authentication::Identity::*, Credentials::*, *},
        System::{Com::CoTaskMemFree, WinRT::IUserConsentVerifierInterop},
    },
    core::{HSTRING, PCWSTR, PWSTR, factory, w},
};
use windows_future::{AsyncStatus, IAsyncOperation};

const WHY: &str = "SearchIt wants to copy a saved password.";
static ASKING: AtomicBool = AtomicBool::new(false);

/// Calls `done` from another thread with whether Windows confirmed the user. A second request
/// while the question is open is ignored.
pub fn ask(owner: isize, done: impl FnOnce(bool) + Send + 'static) {
    if ASKING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let owner = HWND(owner as _);
        let sure = match hello(owner) {
            Ok(Answer::Verified) => true,
            Ok(Answer::Canceled | Answer::RetriesExhausted | Answer::DeviceBusy) => false,
            // Without a PIN, face or fingerprint, Windows can still check the account password.
            _ => password(owner).unwrap_or(false),
        };
        ASKING.store(false, Ordering::SeqCst);
        done(sure);
    });
}
fn hello(owner: HWND) -> windows_core::Result<Answer> {
    let verifier = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
    let asked: IAsyncOperation<Answer> =
        unsafe { verifier.RequestVerificationForWindowAsync(owner, &HSTRING::from(WHY))? };
    settled(&asked)
}
/// Reads the status, because Windows does not always report a cancelled question as completed.
fn settled(asked: &IAsyncOperation<Answer>) -> windows_core::Result<Answer> {
    while asked.Status()? == AsyncStatus::Started {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    asked.GetResults()
}
fn password(owner: HWND) -> windows_core::Result<bool> {
    let text = HSTRING::from(WHY);
    let info = CREDUI_INFOW {
        cbSize: size_of::<CREDUI_INFOW>() as u32,
        hwndParent: owner,
        pszMessageText: PCWSTR(text.as_ptr()),
        pszCaptionText: w!("Enter your Windows password"),
        ..Default::default()
    };
    let mut wrong = 0;
    for _ in 0..3 {
        let (mut package, mut data, mut size) = (0, std::ptr::null_mut(), 0);
        unsafe {
            if CredUIPromptForWindowsCredentialsW(
                Some(&info),
                wrong,
                &mut package,
                None,
                0,
                &mut data,
                &mut size,
                None,
                CREDUIWIN_ENUMERATE_CURRENT_USER,
            ) != 0
            {
                return Ok(false);
            }
            let (mut name, mut typed) = ([0u16; 514], [0u16; 514]);
            let (mut name_len, mut typed_len) = (name.len() as u32, typed.len() as u32);
            let read = CredUnPackAuthenticationBufferW(
                CRED_PACK_PROTECTED_CREDENTIALS,
                data,
                size,
                Some(PWSTR(name.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                Some(PWSTR(typed.as_mut_ptr())),
                &mut typed_len,
            );
            std::ptr::write_bytes(data as *mut u8, 0, size as usize);
            CoTaskMemFree(Some(data));
            let checked = read.and_then(|_| check(PCWSTR(typed.as_ptr())));
            typed.fill(0);
            std::hint::black_box(&typed);
            if checked? {
                return Ok(true);
            }
        }
        wrong = ERROR_LOGON_FAILURE.0;
    }
    Ok(false)
}
/// Whether this is the password of the account SearchIt runs under, whatever name was typed.
unsafe fn check(typed: PCWSTR) -> windows_core::Result<bool> {
    unsafe {
        let mut full = [0u16; 512];
        let mut len = full.len() as u32;
        if !GetUserNameExW(NameSamCompatible, Some(PWSTR(full.as_mut_ptr())), &mut len) {
            return Err(windows_core::Error::from_thread());
        }
        let full = String::from_utf16_lossy(&full[..len as usize]);
        let (domain, user) = full.split_once('\\').unwrap_or((".", &full));
        let mut token = HANDLE::default();
        match LogonUserW(
            &HSTRING::from(user),
            &HSTRING::from(domain),
            typed,
            LOGON32_LOGON_INTERACTIVE,
            LOGON32_PROVIDER_DEFAULT,
            &mut token,
        ) {
            Ok(()) => CloseHandle(token).map(|_| true),
            // Windows refuses this kind of sign-in with a correct but empty password.
            Err(e) => Ok(typed.is_empty() && e.code() == ERROR_ACCOUNT_RESTRICTION.to_hresult()),
        }
    }
}
#[test]
fn wrong_password_is_refused() {
    assert!(!unsafe { check(w!("not the password of this account")) }.unwrap());
}
/// Opens the real prompt, so it only runs when asked for: cargo test cancelled -- --ignored
#[test]
#[ignore]
fn cancelled_question_ends() {
    let owner = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
    let verifier = factory::<UserConsentVerifier, IUserConsentVerifierInterop>().unwrap();
    let asked: IAsyncOperation<Answer> =
        unsafe { verifier.RequestVerificationForWindowAsync(owner, &HSTRING::from(WHY)) }.unwrap();
    let other = asked.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(1));
        other.Cancel().unwrap();
    });
    assert!(!matches!(settled(&asked), Ok(Answer::Verified)));
}
