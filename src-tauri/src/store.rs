//! Persisted client state: server config, favorites and named channel lists.
//!
//! These commands are thin wrappers around `tauri-plugin-store`; keeping them
//! out of `main` makes the store files they own easy to find.

use tauri::command;
use tauri_plugin_store::StoreExt;

use crate::api_types::{Favorite, ServerConfig};
use crate::provider::normalize_base_url;
use crate::Result;

#[command]
pub async fn save_server_config(config: ServerConfig, app: tauri::AppHandle) -> Result<()> {
    let mut config = config;
    config.url = normalize_base_url(&config.url)?;
    config.username = config.username.trim().to_string();

    let store = app.store("config.json").map_err(|e| e.to_string())?;
    store.set("server", serde_json::to_value(config)?);
    store.save().map_err(|e| e.to_string())?;
    Ok(())
}

#[command]
pub async fn load_server_config(app: tauri::AppHandle) -> Result<Option<ServerConfig>> {
    let store = app.store("config.json").map_err(|e| e.to_string())?;
    if let Some(value) = store.get("server") {
        let config: ServerConfig = serde_json::from_value(value.clone())?;
        // Treat an incomplete config as "not configured" so the UI opens the
        // settings modal instead of trying to request an invalid URL.
        if config.url.trim().is_empty()
            || config.username.trim().is_empty()
            || config.password.is_empty()
        {
            Ok(None)
        } else {
            Ok(Some(config))
        }
    } else {
        Ok(None)
    }
}

#[command]
pub async fn load_favorites(app: tauri::AppHandle) -> Result<Vec<Favorite>> {
    let store = app.store("favorites.json").map_err(|e| e.to_string())?;
    if let Some(value) = store.get("favorites") {
        serde_json::from_value(value.clone())
            .map_err(|e| format!("Failed to parse favorites: {}", e).into())
    } else {
        Ok(Vec::new())
    }
}

#[command]
pub async fn save_favorites(favorites: Vec<Favorite>, app: tauri::AppHandle) -> Result<()> {
    let store = app.store("favorites.json").map_err(|e| e.to_string())?;
    store.set("favorites", serde_json::to_value(favorites)?);
    store.save().map_err(|e| e.to_string())?;
    Ok(())
}

// Generic named channel lists (e.g. "nba"). Each list lives in its own
// store file so it can be managed independently from the main favorites.
#[command]
pub async fn load_channel_list(name: String, app: tauri::AppHandle) -> Result<Vec<Favorite>> {
    let store = app
        .store(format!("{}.json", name))
        .map_err(|e| e.to_string())?;
    if let Some(value) = store.get("channels") {
        serde_json::from_value(value.clone())
            .map_err(|e| format!("Failed to parse channel list: {}", e).into())
    } else {
        Ok(Vec::new())
    }
}

#[command]
pub async fn save_channel_list(
    name: String,
    channels: Vec<Favorite>,
    app: tauri::AppHandle,
) -> Result<()> {
    let store = app
        .store(format!("{}.json", name))
        .map_err(|e| e.to_string())?;
    store.set("channels", serde_json::to_value(channels)?);
    store.save().map_err(|e| e.to_string())?;
    Ok(())
}

#[command]
pub async fn save_theme(theme_id: String, app: tauri::AppHandle) -> Result<()> {
    let store = app.store("config.json").map_err(|e| e.to_string())?;
    store.set("theme", serde_json::to_value(theme_id)?);
    store.save().map_err(|e| e.to_string())?;
    Ok(())
}

#[command]
pub async fn load_theme(app: tauri::AppHandle) -> Result<Option<String>> {
    let store = app.store("config.json").map_err(|e| e.to_string())?;
    if let Some(value) = store.get("theme") {
        serde_json::from_value(value.clone())
            .map_err(|e| format!("Failed to parse theme: {}", e).into())
    } else {
        Ok(None)
    }
}
