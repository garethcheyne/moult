//! Whether the person at the PC is busy, for work and questions that can wait.

use std::time::Duration;

/// How long since anyone used the keyboard or mouse. Zero if Windows doesn't say.
#[cfg(windows)]
pub fn idle() -> Duration {
    use windows_sys::Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `last` has its size set and outlives the call.
    let now = unsafe {
        if GetLastInputInfo(&mut last) == 0 {
            return Duration::ZERO;
        }
        GetTickCount()
    };
    // Both start again from 0 every 49 days.
    Duration::from_millis(u64::from(now.wrapping_sub(last.dwTime)))
}

/// Whether a small window would be unwelcome: a game, a film or a presentation fills the screen.
#[cfg(windows)]
pub fn full_screen() -> bool {
    use windows_sys::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_APP, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    let mut state = 0;
    // SAFETY: `state` outlives the call.
    let ok = unsafe { SHQueryUserNotificationState(&mut state) } == 0;
    ok && [
        QUNS_APP,
        QUNS_BUSY,
        QUNS_PRESENTATION_MODE,
        QUNS_RUNNING_D3D_FULL_SCREEN,
    ]
    .contains(&state)
}

#[cfg(not(windows))]
pub fn idle() -> Duration {
    Duration::ZERO
}
#[cfg(not(windows))]
pub fn full_screen() -> bool {
    false
}
