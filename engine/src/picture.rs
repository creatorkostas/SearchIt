//! A topmost window mirrors the actual Media Foundation player. No second
//! navigation, access to the page's cookies, or script access to video pixels.
use super::*;
use servo_media_mediafoundation::Picture;
use std::sync::Arc;
use windows::Win32::Graphics::Gdi::*;
use winit::window::WindowLevel;

pub struct Player {
    pub id: u64,
    pub source: Arc<Picture>,
    window: Window,
    automatic: bool,
}

impl App {
    pub fn close_picture(&self, id: u64) {
        self.picture.borrow_mut().take_if(|p| p.id == id);
    }

    pub fn picture(&self, events: &ActiveEventLoop, page: &Page, automatic: bool, on: bool) {
        let id = page.id;
        let mut current = self.picture.borrow_mut();
        if automatic && !on {
            current.take_if(|p| p.id == id && p.automatic);
            return;
        }
        if current.as_ref().is_some_and(|p| p.id == id) {
            if !automatic {
                current.take();
            }
            return;
        }
        let proxy = self.proxy.clone();
        let Some(source) = page.media.get().unwrap().picture(automatic, move || {
            let _ = proxy.send_event(Event::Picture(id));
        }) else {
            if !automatic {
                emit(id, json!({"toolError":"No video is ready on this page"}));
            }
            return;
        };
        let attrs = Window::default_attributes()
            .with_title("SearchIt · Picture in picture")
            .with_inner_size(dpi::LogicalSize::new(384, 216))
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_active(false);
        let Ok(window) = events.create_window(attrs) else {
            emit(id, json!({"toolError":"Could not open the video window"}));
            return;
        };
        *current = Some(Player {
            id,
            source,
            window,
            automatic,
        });
    }
}

impl Shell {
    pub fn picture_event(&self, id: WindowId, event: &WindowEvent) -> bool {
        let mut current = self.app.picture.borrow_mut();
        let Some(player) = current.as_ref().filter(|p| p.window.id() == id) else {
            return false;
        };
        match event {
            WindowEvent::CloseRequested => {
                current.take();
            }
            WindowEvent::KeyboardInput { event, .. } if event.physical_key == KeyCode::Escape => {
                current.take();
            }
            WindowEvent::RedrawRequested => player.paint(),
            WindowEvent::Resized(_) => player.window.request_redraw(),
            _ => {}
        }
        true
    }
}

impl Player {
    pub fn redraw(&self) {
        self.window.request_redraw();
    }
    fn paint(&self) {
        let Some(frame) = self.source.frame() else {
            return;
        };
        let pixels = frame.get_data();
        let (w, h) = (frame.get_width(), frame.get_height());
        let size = self.window.inner_size();
        let (width, height) = (size.width as i32, size.height as i32);
        if w <= 0
            || h <= 0
            || width <= 0
            || height <= 0
            || pixels.len() != w as usize * h as usize * 4
        {
            return;
        }
        let scale = (width as f64 / w as f64).min(height as f64 / h as f64);
        let (dw, dh) = (
            (w as f64 * scale).round() as i32,
            (h as f64 * scale).round() as i32,
        );
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let hwnd = Some(dialogs::hwnd(&self.window));
        // SAFETY: the live frame owns exactly w*h top-down BGRA pixels and
        // the window and DC stay valid until the synchronous copy returns.
        unsafe {
            let dc = GetDC(hwnd);
            if dc.is_invalid() {
                return;
            }
            let (x, y) = ((width - dw) / 2, (height - dh) / 2);
            if x > 0 {
                let _ = PatBlt(dc, 0, 0, x, height, BLACKNESS);
                let _ = PatBlt(dc, x + dw, 0, width - x - dw, height, BLACKNESS);
            }
            if y > 0 {
                let _ = PatBlt(dc, 0, 0, width, y, BLACKNESS);
                let _ = PatBlt(dc, 0, y + dh, width, height - y - dh, BLACKNESS);
            }
            StretchDIBits(
                dc,
                x,
                y,
                dw,
                dh,
                0,
                0,
                w,
                h,
                Some(pixels.as_ptr().cast()),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            ReleaseDC(hwnd, dc);
        }
    }
}
