// Developed by @davdxpx
//! What the window asks the system: its theme, its animation setting, whether the window is in front, the title bar's colours, links.

use slint::Color;
use slint::winit_030::{WinitWindowAccessor, winit};

/// Whether the system shows apps dark.
pub fn dark(window: &slint::Window) -> bool {
    window
        .with_winit_window(|w| w.theme() == Some(winit::window::Theme::Dark))
        .unwrap_or(false)
}

/// Whether the window is in front.
pub fn in_front(window: &slint::Window) -> bool {
    window.with_winit_window(|w| w.has_focus()).unwrap_or(true)
}

/// Windows' "Show animations" setting; elsewhere always on.
pub fn animations() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
        };
        let mut on: i32 = 1;
        // SAFETY: the call writes one BOOL into `on`
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
        on != 0
    }
    #[cfg(not(windows))]
    true
}

/// The title bar in the window's own colours (Windows 11; older ones keep theirs).
pub fn colour_title_bar(window: &slint::Window, background: Color, text: Color) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Graphics::Dwm::{
            DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute,
        };
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        window.with_winit_window(|w| {
            let Ok(handle) = w.window_handle() else {
                return;
            };
            let RawWindowHandle::Win32(h) = handle.as_raw() else {
                return;
            };
            for (attribute, c) in [(DWMWA_CAPTION_COLOR, background), (DWMWA_TEXT_COLOR, text)] {
                let value: u32 = c.red() as u32 | (c.green() as u32) << 8 | (c.blue() as u32) << 16;
                // SAFETY: the window is alive while winit lends it; the attribute takes one COLORREF
                unsafe {
                    DwmSetWindowAttribute(
                        h.hwnd.get() as _,
                        attribute as u32,
                        (&raw const value).cast(),
                        4,
                    )
                };
            }
        });
    }
    #[cfg(not(windows))]
    let _ = (window, background, text);
}

/// Opens a link in the browser.
pub fn open(url: &str) {
    #[cfg(windows)]
    let opener = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
    #[cfg(not(windows))]
    let opener = std::process::Command::new("xdg-open").arg(url).spawn();
    let _ = opener;
}
