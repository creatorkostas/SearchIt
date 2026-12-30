//! Windows' own menus and message boxes for what a page asks the user.
use servo::*;
use windows::{
    Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::*,
        UI::{Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
    },
    core::HSTRING,
};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};

pub fn hwnd(window: &Window) -> HWND {
    match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => HWND(h.hwnd.get() as _),
        _ => HWND::default(),
    }
}
/// Windows gives a click on a child window no keyboard focus by itself.
pub fn focus(window: &Window) {
    unsafe {
        let _ = SetFocus(Some(hwnd(window)));
    }
}
/// Moves the window below SearchIt's interface, and cuts away what lies between its pages.
pub fn place(window: &Window, above: Option<i64>, all: DeviceIntRect, pages: &[DeviceIntRect]) {
    let window = hwnd(window);
    let above = above.map(|w| HWND(w as isize as _));
    unsafe {
        let shape = (pages.len() > 1).then(|| {
            let shape = CreateRectRgn(0, 0, 0, 0);
            for r in pages {
                let part = CreateRectRgn(r.min.x, r.min.y, r.max.x, r.max.y);
                CombineRgn(Some(shape), Some(shape), Some(part), RGN_OR);
                let _ = DeleteObject(part.into());
            }
            shape
        });
        SetWindowRgn(window, shape, true);
        let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        let (x, y, w, h) = (all.min.x, all.min.y, all.width(), all.height());
        let _ = SetWindowPos(window, above, x, y, w, h, how);
    }
}
/// Shows (text, enabled, checked) lines, where no text is a separator. Returns the chosen one.
fn menu(window: &Window, at: DeviceIntPoint, lines: &[(String, bool, bool)]) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (i, (text, enabled, checked)) in lines.iter().enumerate() {
            let mut look = MF_STRING;
            if text.is_empty() {
                look = MF_SEPARATOR;
            }
            if !enabled {
                look |= MF_GRAYED;
            }
            if *checked {
                look |= MF_CHECKED;
            }
            let text = HSTRING::from(text.replace('&', "&&"));
            let _ = AppendMenuW(menu, look, i + 1, &text);
        }
        let mut at = POINT { x: at.x, y: at.y };
        let _ = ClientToScreen(hwnd(window), &mut at);
        let how = TPM_RETURNCMD | TPM_NONOTIFY;
        let chosen = TrackPopupMenu(menu, how, at.x, at.y, None, hwnd(window), None);
        let _ = DestroyMenu(menu);
        usize::try_from(chosen.0).ok()?.checked_sub(1)
    }
}
fn ask(window: &Window, text: &str, buttons: MESSAGEBOX_STYLE) -> bool {
    let text = HSTRING::from(text);
    let title = HSTRING::from("This page says");
    unsafe { MessageBoxW(Some(hwnd(window)), &text, &title, buttons) == IDOK }
}
fn files(window: &Window, picker: &FilePicker) -> Option<Vec<std::path::PathBuf>> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
    use windows_sys::Win32::{
        System::Com::CoTaskMemFree,
        UI::{Controls::Dialogs::*, Shell::*},
    };
    let owner = hwnd(window).0;
    let mut buffer = vec![0u16; 65536];
    if picker.select_directory() {
        let title = HSTRING::from(
            "Choose a folder to upload. This shares all files inside it with the page.",
        );
        let mut name = [0u16; 260];
        // SAFETY: all buffers live through this modal call. Free the PIDL
        // allocated by the shell even when it has no filesystem path.
        unsafe {
            let dialog = BROWSEINFOW {
                hwndOwner: owner,
                pszDisplayName: name.as_mut_ptr(),
                lpszTitle: title.as_ptr(),
                ulFlags: BIF_RETURNONLYFSDIRS,
                ..std::mem::zeroed()
            };
            let item = SHBrowseForFolderW(&dialog);
            if item.is_null() {
                return None;
            }
            let ok = SHGetPathFromIDListEx(item, buffer.as_mut_ptr(), buffer.len() as u32, 0);
            CoTaskMemFree(item.cast());
            if ok == 0 {
                return None;
            }
        }
    } else {
        let patterns = picker
            .filter_patterns()
            .iter()
            .filter(|p| {
                !p.0.is_empty() && p.0.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.')
            })
            .map(|p| format!("*.{}", p.0))
            .collect::<Vec<_>>()
            .join(";");
        let mut filter = String::new();
        if !patterns.is_empty() {
            filter = format!("Accepted files\0{patterns}\0");
        }
        filter.push_str("All files\0*.*\0\0");
        let filter: Vec<u16> = filter.encode_utf16().collect();
        // SAFETY: zero is the default for unused dialog fields. Windows writes
        // at most nMaxFile code units into the live selection buffer.
        unsafe {
            let mut dialog = OPENFILENAMEW {
                lStructSize: size_of::<OPENFILENAMEW>() as u32,
                hwndOwner: owner,
                lpstrFilter: filter.as_ptr(),
                lpstrFile: buffer.as_mut_ptr(),
                nMaxFile: buffer.len() as u32,
                Flags: OFN_EXPLORER
                    | OFN_NOCHANGEDIR
                    | OFN_FILEMUSTEXIST
                    | OFN_PATHMUSTEXIST
                    | if picker.allow_select_multiple() {
                        OFN_ALLOWMULTISELECT
                    } else {
                        0
                    },
                ..std::mem::zeroed()
            };
            if GetOpenFileNameW(&mut dialog) == 0 {
                return None;
            }
        }
    }
    // Explorer returns a single full path, or a folder followed by basenames.
    let mut parts = buffer
        .split(|c| *c == 0)
        .take_while(|s| !s.is_empty())
        .map(|s| PathBuf::from(OsString::from_wide(s)));
    let first = parts.next()?;
    let paths: Vec<_> = parts.map(|name| first.join(name)).collect();
    Some(if paths.is_empty() { vec![first] } else { paths })
}

/// Answers native menus and dialogs. Text prompts go to the shell.
pub fn show(window: &Window, corner: euclid::Vector2D<i32, DevicePixel>, control: EmbedderControl) {
    match control {
        EmbedderControl::SelectElement(mut list) => {
            let chosen = list.selected_options();
            let (mut lines, mut ids) = (vec![], vec![]);
            let mut add = |o: &SelectElementOption, inside: bool| {
                let text = format!("{}{} ", if inside { "    " } else { "" }, o.label);
                lines.push((text, !o.is_disabled, chosen.contains(&o.id)));
                ids.push(o.id);
            };
            for entry in list.options() {
                match entry {
                    SelectElementOptionOrOptgroup::Option(o) => add(o, false),
                    SelectElementOptionOrOptgroup::Optgroup { label, options } => {
                        add(
                            &SelectElementOption {
                                id: usize::MAX,
                                label: label.clone(),
                                is_disabled: true,
                            },
                            false,
                        );
                        options.iter().for_each(|o| add(o, true));
                    }
                }
            }
            let place = list.position();
            let at = DeviceIntPoint::new(place.min.x, place.max.y) + corner;
            if let Some(i) = menu(window, at, &lines) {
                let mut now = list.selected_options();
                if !list.allow_select_multiple() {
                    now = vec![ids[i]];
                } else if now.contains(&ids[i]) {
                    now.retain(|o| *o != ids[i]);
                } else {
                    now.push(ids[i]);
                }
                list.select(now);
            }
            list.submit();
        }
        EmbedderControl::ContextMenu(list) => {
            let lines = list.items().iter().map(|i| match i {
                ContextMenuItem::Item { label, enabled, .. } => (label.clone(), *enabled, false),
                ContextMenuItem::Separator => (String::new(), true, false),
            });
            let lines = lines.collect::<Vec<_>>();
            let action =
                menu(window, list.position().min + corner, &lines).and_then(|i| {
                    match &list.items()[i] {
                        ContextMenuItem::Item { action, .. } => Some(*action),
                        ContextMenuItem::Separator => None,
                    }
                });
            match action {
                Some(action) => list.select(action),
                None => list.dismiss(),
            }
        }
        EmbedderControl::SimpleDialog(SimpleDialog::Alert(dialog)) => {
            ask(window, dialog.message(), MB_OK);
            dialog.confirm();
        }
        EmbedderControl::SimpleDialog(SimpleDialog::Confirm(dialog)) => {
            if ask(window, dialog.message(), MB_OKCANCEL) {
                dialog.confirm();
            } else {
                dialog.dismiss();
            }
        }
        EmbedderControl::FilePicker(mut picker) => {
            if let Some(paths) = files(window, &picker) {
                picker.select(&paths);
                picker.submit();
            } else {
                picker.dismiss();
            }
        }
        EmbedderControl::ColorPicker(mut picker) => {
            use windows_sys::Win32::UI::Controls::Dialogs::*;
            let mut palette = [0u32; 16];
            // SAFETY: the color chooser borrows the palette only during the call.
            unsafe {
                let mut dialog = CHOOSECOLORW {
                    lStructSize: size_of::<CHOOSECOLORW>() as u32,
                    hwndOwner: hwnd(window).0,
                    rgbResult: picker
                        .current_color()
                        .map_or(0, |c| u32::from_le_bytes([c.red, c.green, c.blue, 0])),
                    lpCustColors: palette.as_mut_ptr(),
                    Flags: CC_FULLOPEN | CC_RGBINIT,
                    ..std::mem::zeroed()
                };
                if ChooseColorW(&mut dialog) != 0 {
                    let [red, green, blue, _] = dialog.rgbResult.to_le_bytes();
                    picker.select(Some(RgbColor { red, green, blue }));
                }
            }
            picker.submit();
        }
        _ => {}
    }
}
/// The icon of a site as a PNG file.
pub fn png(icon: &Image) -> Option<Vec<u8>> {
    let mut data = icon.data().to_vec();
    match icon.format {
        PixelFormat::RGBA8 => {}
        PixelFormat::BGRA8 => data.chunks_exact_mut(4).for_each(|p| p.swap(0, 2)),
        _ => return None,
    }
    let size = (icon.width * icon.height * 4) as usize;
    let image = image::RgbaImage::from_raw(icon.width, icon.height, data.get(..size)?.to_vec())?;
    let image = image::imageops::thumbnail(&image, icon.width.min(32), icon.height.min(32));
    let mut out = std::io::Cursor::new(vec![]);
    image.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}
