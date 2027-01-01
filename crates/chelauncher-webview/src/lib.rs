//! Windows-only boundary for the `WebView2` memory hint and window handoff.
#![cfg(windows)]

mod game_window;
pub use game_window::game_window_visible;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    ICoreWebView2_19, ICoreWebView2Controller,
};
use windows_core::Interface;

/// Called synchronously in the owning `WebView`'s UI-thread callback. The
/// controller is apartment-bound, borrowed and never sent to another thread.
/// A runtime predating `ICoreWebView2_19` simply ignores this optimization.
#[expect(unsafe_code, reason = "The generated COM accessors have an unsafe ABI")]
pub fn set_inactive(controller: &ICoreWebView2Controller, inactive: bool) {
    let target = if inactive {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    // SAFETY: the live, borrowed controller stays on its owning apartment and
    // returns an owned interface or an HRESULT. No raw pointer escapes the call.
    let Ok(webview) = (unsafe { controller.CoreWebView2() }) else {
        return;
    };
    if let Ok(view) = webview.cast::<ICoreWebView2_19>() {
        // SAFETY: QueryInterface succeeded on the same thread, the receiver is
        // live for the call and target is one of the two SDK-defined constants.
        let _ = unsafe { view.SetMemoryUsageTargetLevel(target) };
    }
}
