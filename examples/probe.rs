use tao::{
    event::Event,
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use webview2_com::{
    Microsoft::Web::WebView2::Win32::*, ProfileAddBrowserExtensionCompletedHandler, take_pwstr,
};
use windows_core::{HSTRING, Interface, PWSTR};
use wry::{WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let events = EventLoopBuilder::<bool>::with_user_event().build();
    let win = WindowBuilder::new().with_visible(false).build(&events)?;
    let mut ctx = wry::WebContext::new(Some(std::env::current_dir()?.join("target/probe")));
    let page = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_browser_extensions_enabled(true)
        .build(&win)?;
    let proxy = events.create_proxy();
    let core = page.webview();
    unsafe {
        let profile = page
            .webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile7>()?;
        let path = std::env::current_dir()?.join("target/ubo/uBlock0.chromium");
        profile.AddBrowserExtension(
            &HSTRING::from(path.as_path()),
            &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |hr, ext| {
                eprintln!("Extension registration {hr:?}");
                if ext.is_none() {
                    let _ = proxy.send_event(false);
                }
                if let Some(ext) = ext {
                    let mut id = PWSTR::null();
                    ext.Id(&mut id)?;
                    let id = take_pwstr(id);
                    let mut enabled = windows_core::BOOL::default();
                    ext.IsEnabled(&mut enabled)?;
                    eprintln!("ID {id}, enabled {enabled:?}");
                    core.Navigate(&HSTRING::from(format!(
                        "chrome-extension://{id}/dashboard.html"
                    )))?;
                    let p = proxy.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(3));
                        let _ = p.send_event(true);
                    });
                }
                Ok(())
            })),
        )?;
    }
    let p = events.create_proxy();

    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(true) => {
                let p = p.clone();
                let js = "({title:document.title, lists:chrome.extension.getBackgroundPage().µBlock.selectedFilterLists})";
                page.evaluate_script_with_callback(js, move |result| {
                    eprintln!("{result}");
                    let _ = p.send_event(false);
                }).unwrap();
            }
            Event::UserEvent(false) => *flow=ControlFlow::Exit,
            _ => {}
        }
    })
}
