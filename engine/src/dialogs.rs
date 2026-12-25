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
/// Answers a page, or names what only WebView2 can do.
pub fn show(
    window: &Window,
    corner: euclid::Vector2D<i32, DevicePixel>,
    control: EmbedderControl,
) -> Option<&'static str> {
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
                menu(window, list.position().min + corner, &lines).and_then(|i| match &list.items()[i] {
                    ContextMenuItem::Item { action, .. } => Some(*action),
                    ContextMenuItem::Separator => None,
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
        EmbedderControl::SimpleDialog(SimpleDialog::Prompt(dialog)) => {
            dialog.dismiss();
            return Some("Answering this question");
        }
        EmbedderControl::FilePicker(picker) => {
            picker.dismiss();
            return Some("Choosing files");
        }
        EmbedderControl::ColorPicker(picker) => {
            picker.submit();
            return Some("Choosing a colour");
        }
        _ => {}
    }
    None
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
