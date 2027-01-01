//! Read-only check for the game window. Never activate, resize or hide a
//! foreign window. A Java process may own a console and several utility windows.
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetClientRect, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible,
    },
};

struct Search {
    pid: u32,
    found: bool,
}

fn graphics_class(class: &[u16]) -> bool {
    ["GLFW", "LWJGL", "SunAwtFrame", "SDL_app"]
        .iter()
        .any(|name| {
            class
                .iter()
                .copied()
                .take(name.len())
                .eq(name.encode_utf16())
        })
}

#[expect(
    unsafe_code,
    reason = "The Windows enumeration callback uses a borrowed context pointer"
)]
unsafe extern "system" fn inspect(window: HWND, context: LPARAM) -> i32 {
    // SAFETY: EnumWindows runs the callback synchronously and sequentially.
    // game_window_visible provides a valid, exclusive Search until it returns.
    let search = unsafe { &mut *(context as *mut Search) };
    let mut pid = 0;
    let mut rect = RECT::default();
    let mut class = [0u16; 64];
    // SAFETY: Windows supplied the handle. Each output points to live writable
    // storage. A closing window yields a failed query, treated as not ready.
    let plausible = unsafe {
        GetWindowThreadProcessId(window, &raw mut pid) != 0
            && pid == search.pid
            && IsWindowVisible(window) != 0
            && IsIconic(window) == 0
            && GetClientRect(window, &raw mut rect) != 0
            && rect.right >= 200
            && rect.bottom >= 120
            && GetClassNameW(window, class.as_mut_ptr(), 64) > 0
    };
    search.found = plausible && graphics_class(&class);
    i32::from(!search.found)
}

/// Whether this launch's JVM already has a visible, non-minimized game surface.
#[must_use]
#[expect(
    unsafe_code,
    reason = "Synchronous EnumWindows uses an LPARAM for its caller's state"
)]
pub fn game_window_visible(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let mut search = Search { pid, found: false };
    // SAFETY: inspect matches WNDENUMPROC. The local context remains live
    // during the synchronous enumeration. No handle or pointer is retained.
    unsafe { EnumWindows(Some(inspect), (&raw mut search) as LPARAM) };
    search.found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_graphics_window_counts() {
        for name in ["GLFW30", "GLFW", "LWJGL", "SunAwtFrame", "SDL_app"] {
            assert!(graphics_class(&name.encode_utf16().collect::<Vec<_>>()));
        }
        for name in ["", "ConsoleWindowClass", "SunAwtDialog", "#32770"] {
            assert!(!graphics_class(&name.encode_utf16().collect::<Vec<_>>()));
        }
        assert!(!game_window_visible(0));
        assert!(!game_window_visible(std::process::id()));
    }
}
