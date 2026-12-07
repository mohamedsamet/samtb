mod api_types;
mod catalog;
mod embed;
mod error;
mod http;
mod matcher;
mod mpv;
mod probe;
mod provider;
mod schedule;
mod store;
mod transcode;

pub(crate) use error::{AppError, Result};

use api_types::ServerConfig;
use std::sync::{Arc, Mutex};
use tauri::{command, Manager};
use transcode::TranscodeServer;

pub(crate) const BROWSER_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

/// App version from the crate metadata, exposed to the UI.
#[tauri::command]
fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Refresh the full catalog once per day and return the added/dropped diff.
/// `force` re-fetches even when today's refresh already succeeded.
#[command]
async fn refresh_catalog(
    config: ServerConfig,
    force: bool,
    app: tauri::AppHandle,
) -> Result<catalog::DataDiffReport> {
    catalog::refresh_catalog(&config, &app, force).await
}

/// Persisted diff reports and snapshot totals for the Data Changes view.
#[command]
async fn load_catalog_data(app: tauri::AppHandle) -> Result<catalog::CatalogView> {
    catalog::load_catalog_data(&app)
}

/// Today's football fixtures (league, teams, kick-off), scraped from LiveOnSat.
#[command]
async fn get_today_football() -> Result<schedule::Schedule> {
    schedule::fetch_schedule(schedule::FOOTBALL_URL).await
}

/// NBA fixtures, scraped from LiveOnSat. The page covers several weeks; the UI
/// keeps today and tomorrow in the viewer's timezone.
#[command]
async fn get_nba_schedule() -> Result<schedule::Schedule> {
    schedule::fetch_schedule(schedule::NBA_URL).await
}

/// Initialize structured logging once, at process start. `RUST_LOG` overrides
/// the default; without it the app logs at info and noisy dependencies stay at
/// warn.
fn init_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("iptv_app=info,warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .compact()
        .init();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_tracing();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Arc::new(Mutex::new(None::<TranscodeServer>)))
        .manage(mpv::MpvState::default())
        .manage(catalog::RefreshLock(tokio::sync::Mutex::new(())))
        .manage(matcher::MatcherCache::default())
        .setup(|app| {
            // Wait a minute before the first check so it does not compete with
            // the burst of requests the UI makes while loading; check hourly
            // thereafter. The backend itself only fetches once per UTC day.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let start = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
                let mut ticker =
                    tokio::time::interval_at(start, std::time::Duration::from_secs(3600));
                loop {
                    ticker.tick().await;
                    let config = match store::load_server_config(handle.clone()).await {
                        Ok(Some(config)) => config,
                        _ => continue,
                    };
                    if let Err(e) = catalog::refresh_catalog(&config, &handle, false).await {
                        tracing::error!(error = %e, "scheduled catalog refresh failed");
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_version,
            store::save_server_config,
            store::load_server_config,
            refresh_catalog,
            load_catalog_data,
            get_today_football,
            get_nba_schedule,
            matcher::set_matcher_streams,
            matcher::match_fixture_channels,
            store::load_favorites,
            store::save_favorites,
            store::load_channel_list,
            store::save_channel_list,
            store::save_theme,
            store::load_theme,
            probe::probe_media_duration,
            probe::probe_stream_info,
            provider::test_connection,
            provider::get_categories,
            provider::get_vod_categories,
            provider::get_series_categories,
            provider::get_streams,
            provider::get_all_live_streams,
            provider::get_all_vod_streams,
            provider::get_all_series_streams,
            provider::get_vod_streams,
            provider::get_series_streams,
            provider::get_series_info,
            provider::get_stream_url,
            provider::get_vod_url,
            provider::get_series_url,
            transcode::get_transcode_url,
            mpv::mpv_available,
            mpv::mpv_start,
            mpv::mpv_stop,
            mpv::mpv_command,
            mpv::mpv_get_property,
            mpv::mpv_set_property,
            embed::embed_prepare,
            embed::embed_reposition,
            embed::embed_hide,
            embed::embed_fullscreen
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        // Make sure the external mpv process never outlives the app.
        if matches!(
            event,
            tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
        ) {
            if let Some(state) = app_handle.try_state::<mpv::MpvState>() {
                if let Ok(mut guard) = state.lock() {
                    mpv::stop_for_exit(&mut guard);
                }
            }
        }
    });
}

fn main() {
    run();
}
