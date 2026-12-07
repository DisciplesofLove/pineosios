//! The PineOS shell window. Talks to `pineos daemon` over the bus.
//!   pine-shell              360x720 window (desktop development)
//!   PINEOS_FULLSCREEN=1     fill the screen (on the phone)

use dioxus::desktop::{Config, LogicalSize, WindowBuilder};
use pine_shell::app::{set_bus, App, UnixBus};
use std::sync::Arc;

fn main() {
    set_bus(Arc::new(UnixBus));
    let full = std::env::var("PINEOS_FULLSCREEN").is_ok();
    let mut win = WindowBuilder::new().with_title("PineOS").with_inner_size(LogicalSize::new(360.0, 720.0));
    if full { win = win.with_decorations(false).with_maximized(true) }
    dioxus::LaunchBuilder::desktop()
        .with_cfg(Config::new().with_window(win).with_menu(None).with_background_color((6, 7, 26, 255)))
        .launch(App);
}
