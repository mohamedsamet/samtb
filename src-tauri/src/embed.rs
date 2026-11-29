//! Embeds mpv's video output inside the Tauri window on X11.
//!
//! mpv supports rendering into an existing X11 window via `--wid`. We create
//! a child window of the main Tauri window, position it over the player panel,
//! and hand its XID to mpv. From the user's perspective the video plays inside
//! the app instead of in a separate floating window.
//!
//! On non-Linux platforms (or Wayland) embedding is skipped and mpv falls back
//! to its own window.

use serde::Deserialize;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct EmbedRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

struct EmbeddedWindow {
    #[cfg(target_os = "linux")]
    connection: x11rb::rust_connection::RustConnection,
    #[cfg(target_os = "linux")]
    window: u32,
    #[cfg(target_os = "linux")]
    parent: u32,
    #[cfg(target_os = "linux")]
    root: u32,
    #[cfg(target_os = "linux")]
    fullscreen: bool,
    rect: EmbedRect,
}

static EMBEDDED: Mutex<Option<EmbeddedWindow>> = Mutex::new(None);

#[cfg(target_os = "linux")]
fn parent_xid(app: &tauri::AppHandle) -> Result<u32, String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use tauri::Manager;

    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;
    let handle = window
        .window_handle()
        .map_err(|e| format!("window handle unavailable: {}", e))?;
    match handle.as_raw() {
        RawWindowHandle::Xlib(h) => Ok(h.window as u32),
        RawWindowHandle::Xcb(h) => Ok(h.window.get()),
        _ => Err("window is not an X11 window (Wayland?)".to_string()),
    }
}

/// Create (or reposition) the embedded video window.
/// Returns the X11 window ID as a string suitable for mpv's `--wid` option.
#[cfg(target_os = "linux")]
#[tauri::command]
pub fn embed_prepare(app: tauri::AppHandle, rect: EmbedRect) -> Result<String, String> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::*;
    use x11rb::COPY_DEPTH_FROM_PARENT;

    let parent = parent_xid(&app)?;
    let mut guard = EMBEDDED.lock().map_err(|_| "embed lock poisoned".to_string())?;

    let need_create = match guard.as_ref() {
        Some(existing) => existing.parent != parent,
        None => true,
    };

    if need_create {
        *guard = None;
        let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
        let root = conn
            .setup()
            .roots
            .get(screen as usize)
            .ok_or_else(|| "no X11 screen".to_string())?
            .root;
        let wid = conn.generate_id().map_err(|e| e.to_string())?;
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            wid,
            parent,
            rect.x as i16,
            rect.y as i16,
            rect.width as u16,
            rect.height as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new()
                .background_pixel(0)
                .border_pixel(0)
                .override_redirect(1)
                .event_mask(EventMask::EXPOSURE | EventMask::STRUCTURE_NOTIFY),
        )
        .map_err(|e| e.to_string())?;
        conn.map_window(wid).map_err(|e| e.to_string())?;
        conn.flush().map_err(|e| e.to_string())?;
        *guard = Some(EmbeddedWindow {
            connection: conn,
            window: wid,
            parent,
            root,
            fullscreen: false,
            rect,
        });
    } else if let Some(existing) = guard.as_mut() {
        existing
            .connection
            .configure_window(
                existing.window,
                &ConfigureWindowAux::new()
                    .x(rect.x as i32)
                    .y(rect.y as i32)
                    .width(rect.width as u32)
                    .height(rect.height as u32)
                    .stack_mode(StackMode::ABOVE),
            )
            .map_err(|e| e.to_string())?;
        existing.connection.flush().map_err(|e| e.to_string())?;
        existing.rect = rect;
    }

    match guard.as_ref() {
        Some(existing) => Ok(existing.window.to_string()),
        None => Err("failed to create embedded window".to_string()),
    }
}

/// Move/resize the embedded window (call on window resize).
#[cfg(target_os = "linux")]
#[tauri::command]
pub fn embed_reposition(rect: EmbedRect) -> Result<(), String> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::*;

    let mut guard = EMBEDDED.lock().map_err(|_| "embed lock poisoned".to_string())?;
    if let Some(existing) = guard.as_mut() {
        // Don't move the window while it's in fullscreen mode.
        if existing.fullscreen {
            return Ok(());
        }
        existing
            .connection
            .configure_window(
                existing.window,
                &ConfigureWindowAux::new()
                    .x(rect.x as i32)
                    .y(rect.y as i32)
                    .width(rect.width as u32)
                    .height(rect.height as u32)
                    .stack_mode(StackMode::ABOVE),
            )
            .map_err(|e| e.to_string())?;
        existing.connection.flush().map_err(|e| e.to_string())?;
        existing.rect = rect;
    }
    Ok(())
}

/// Toggle fullscreen by reparenting the embedded window to the X11 root and
/// resizing it to cover the whole screen. mpv's own `fullscreen` property does
/// not work with `--wid` (mpv doesn't own a top-level window), so we drive the
/// X11 window directly instead.
#[cfg(target_os = "linux")]
#[tauri::command]
pub fn embed_fullscreen(enabled: bool) -> Result<(), String> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::*;

    let mut guard = EMBEDDED.lock().map_err(|_| "embed lock poisoned".to_string())?;
    let Some(existing) = guard.as_mut() else {
        return Ok(());
    };
    if existing.fullscreen == enabled {
        return Ok(());
    }

    if enabled {
        let screen = existing
            .connection
            .setup()
            .roots
            .first()
            .ok_or_else(|| "no X11 screen".to_string())?;
        let width = screen.width_in_pixels as u32;
        let height = screen.height_in_pixels as u32;
        let root = existing.root;

        // Reparent to root (X11 unmaps the window on reparent), then resize and
        // map it above everything else.
        existing
            .connection
            .reparent_window(existing.window, root, 0, 0)
            .map_err(|e| e.to_string())?;
        existing
            .connection
            .configure_window(
                existing.window,
                &ConfigureWindowAux::new()
                    .x(0)
                    .y(0)
                    .width(width)
                    .height(height)
                    .stack_mode(StackMode::ABOVE),
            )
            .map_err(|e| e.to_string())?;
        existing
            .connection
            .map_window(existing.window)
            .map_err(|e| e.to_string())?;
        existing.fullscreen = true;
    } else {
        // Reparent back into the Tauri window and restore the player rect.
        let (parent, rect) = (existing.parent, existing.rect);
        existing
            .connection
            .reparent_window(existing.window, parent, rect.x as i16, rect.y as i16)
            .map_err(|e| e.to_string())?;
        existing
            .connection
            .configure_window(
                existing.window,
                &ConfigureWindowAux::new()
                    .x(rect.x as i32)
                    .y(rect.y as i32)
                    .width(rect.width)
                    .height(rect.height)
                    .stack_mode(StackMode::ABOVE),
            )
            .map_err(|e| e.to_string())?;
        existing
            .connection
            .map_window(existing.window)
            .map_err(|e| e.to_string())?;
        existing.fullscreen = false;
    }
    existing.connection.flush().map_err(|e| e.to_string())?;
    Ok(())
}

/// Hide and unmap the embedded window.
#[cfg(target_os = "linux")]
#[tauri::command]
pub fn embed_hide() -> Result<(), String> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::*;

    let mut guard = EMBEDDED.lock().map_err(|_| "embed lock poisoned".to_string())?;
    if let Some(existing) = guard.take() {
        let _ = existing.connection.unmap_window(existing.window);
        let _ = existing.connection.destroy_window(existing.window);
        let _ = existing.connection.flush();
    }
    Ok(())
}

/// Non-Linux stub so the app still compiles everywhere.
#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub fn embed_prepare(_app: tauri::AppHandle, _rect: EmbedRect) -> Result<String, String> {
    Ok(String::new())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub fn embed_reposition(_rect: EmbedRect) -> Result<(), String> {
    Ok(())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub fn embed_hide() -> Result<(), String> {
    Ok(())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub fn embed_fullscreen(_enabled: bool) -> Result<(), String> {
    Ok(())
}

/// Return the current embedded window ID, if any.
pub fn current_wid() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let guard = EMBEDDED.lock().ok()?;
        guard.as_ref().map(|w| w.window.to_string())
    }
    #[cfg(not(target_os = "linux"))]
    None
}
