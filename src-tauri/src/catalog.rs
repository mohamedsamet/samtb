//! Daily catalog snapshots and added/dropped diff reports.
//!
//! The backend owns the snapshot history so the UI stays a thin consumer.
//! A full refresh is attempted a minute after startup (and hourly thereafter);
//! the actual provider fetch only happens once per UTC day unless `force` is
//! requested.

use crate::api_types::{ServerConfig, SeriesStream, Stream, VodStream};
use crate::{api_get, api_url, normalize_base_url, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_store::StoreExt;

const STORE_FILE: &str = "catalog.json";
const SNAPSHOT_KEY: &str = "snapshot";
/// Snapshot used by the current report; lets a same-day manual re-check keep
/// comparing against the previous day instead of erasing today's diff.
const BASELINE_KEY: &str = "baseline";
const REPORTS_KEY: &str = "reports";
pub const REFRESH_EVENT: &str = "catalog-refreshed";
pub const MAX_REPORTS: usize = 30;

/// Serialized access to the refresh routine: the hourly ticker and a manual
/// "Refresh now" click must never fetch the same provider twice at once.
/// Callers queue on the lock and then reuse the report the winner wrote.
pub struct RefreshLock(pub tokio::sync::Mutex<()>);

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogCounts {
    #[serde(default)]
    pub channels: usize,
    #[serde(default)]
    pub movies: usize,
    #[serde(default)]
    pub series: usize,
}

/// Compact identity of a catalog entry. Storing only these fields keeps the
/// snapshot small even for providers with tens of thousands of streams.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogEntry {
    #[serde(default)]
    pub id: i32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub category: String,
    /// Provider-side `added` / `last_modified` value (may be empty).
    #[serde(default)]
    pub date: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogSnapshot {
    /// UTC date (YYYY-MM-DD) the snapshot was taken.
    #[serde(default)]
    pub refreshed_at: String,
    /// Identifies the server the snapshot belongs to; a changed server starts
    /// a new baseline instead of comparing unrelated catalogs.
    #[serde(default)]
    pub server_key: String,
    #[serde(default)]
    pub channels: Vec<CatalogEntry>,
    #[serde(default)]
    pub movies: Vec<CatalogEntry>,
    #[serde(default)]
    pub series: Vec<CatalogEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffItem {
    #[serde(default)]
    pub id: i32,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub category: String,
    /// Date supplied by the provider, when available.
    #[serde(default)]
    pub provider_date: String,
    /// UTC date this change was detected.
    #[serde(default)]
    pub detected_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct KindDiff {
    #[serde(default)]
    pub added: Vec<DiffItem>,
    #[serde(default)]
    pub dropped: Vec<DiffItem>,
}

impl KindDiff {
    pub fn change_count(&self) -> usize {
        self.added.len() + self.dropped.len()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DataDiffReport {
    /// UTC date of the fresh fetch.
    #[serde(default)]
    pub date: String,
    /// UTC date of the snapshot used as comparison baseline.
    #[serde(default)]
    pub previous_date: String,
    /// Full UTC timestamp of the check (YYYY-MM-DDTHH:MM:SS).
    #[serde(default)]
    pub checked_at: String,
    /// First run for this server: no comparison has been made yet.
    #[serde(default)]
    pub baseline: bool,
    #[serde(default)]
    pub totals: CatalogCounts,
    #[serde(default)]
    pub channels: KindDiff,
    #[serde(default)]
    pub movies: KindDiff,
    #[serde(default)]
    pub series: KindDiff,
}

impl DataDiffReport {
    pub fn change_count(&self) -> usize {
        self.channels.change_count() + self.movies.change_count() + self.series.change_count()
    }

}

/// Everything the Data Changes view needs, returned by `load_catalog_data`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CatalogView {
    /// Most recent report first (limited to [`MAX_REPORTS`]).
    #[serde(default)]
    pub reports: Vec<DataDiffReport>,
    #[serde(default)]
    pub last_refresh: String,
    #[serde(default)]
    pub totals: CatalogCounts,
    /// Change count in the most recent report (convenience for the sidebar).
    #[serde(default)]
    pub total_changes: usize,
}

/// Convert a day count since 1970-01-01 into a civil date (UTC).
/// Howard Hinnant's days_from_civil inverse; avoids pulling in a date crate.
fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (
        (y + if m <= 2 { 1 } else { 0 }) as i32,
        m as u32,
        d as u32,
    )
}

fn now_parts() -> (String, String) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let date = format!("{:04}-{:02}-{:02}", year, month, day);
    let stamp = format!(
        "{}T{:02}:{:02}:{:02}",
        date,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    );
    (date, stamp)
}

/// True when no successful refresh has happened today.
pub fn should_refresh(last_refresh: Option<&str>, today: &str) -> bool {
    last_refresh.map_or(true, |value| value != today)
}

/// Pick the snapshot to compare against. On a new day that is the latest
/// snapshot; on a same-day re-check it is the baseline used by today's report,
/// so a manual refresh does not turn today's changes into an empty diff.
pub fn baseline_for_refresh(
    latest: Option<&CatalogSnapshot>,
    previous_baseline: Option<&CatalogSnapshot>,
    today: &str,
    server_key: &str,
) -> Option<CatalogSnapshot> {
    let latest = latest.filter(|snapshot| snapshot.server_key == server_key);
    match latest {
        Some(snapshot) if snapshot.refreshed_at == today => previous_baseline
            .filter(|snapshot| snapshot.server_key == server_key)
            .cloned(),
        other => other.cloned(),
    }
}

fn from_diff_item(entry: &CatalogEntry, detected_at: &str) -> DiffItem {
    DiffItem {
        id: entry.id,
        name: entry.name.clone(),
        category: entry.category.clone(),
        provider_date: entry.date.clone(),
        detected_at: detected_at.to_string(),
    }
}

/// Compare entries by stable provider id, so renames do not appear as a
/// drop + add pair. Results are sorted for a stable UI order.
pub fn diff_entries(
    previous: &[CatalogEntry],
    current: &[CatalogEntry],
    detected_at: &str,
) -> KindDiff {
    let before: HashMap<i32, &CatalogEntry> = previous.iter().map(|e| (e.id, e)).collect();
    let after: HashMap<i32, &CatalogEntry> = current.iter().map(|e| (e.id, e)).collect();

    let mut added: Vec<DiffItem> = after
        .iter()
        .filter(|(id, _)| !before.contains_key(*id))
        .map(|(_, entry)| from_diff_item(entry, detected_at))
        .collect();
    let mut dropped: Vec<DiffItem> = before
        .iter()
        .filter(|(id, _)| !after.contains_key(*id))
        .map(|(_, entry)| from_diff_item(entry, detected_at))
        .collect();

    let sort_items = |items: &mut Vec<DiffItem>| {
        items.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then(a.id.cmp(&b.id))
        });
    };
    sort_items(&mut added);
    sort_items(&mut dropped);
    KindDiff { added, dropped }
}

/// Build a report against a previous snapshot. Pass `None` for a first run.
pub fn build_report_at(
    previous: Option<&CatalogSnapshot>,
    current: &CatalogSnapshot,
    date: &str,
    checked_at: &str,
) -> DataDiffReport {
    let totals = CatalogCounts {
        channels: current.channels.len(),
        movies: current.movies.len(),
        series: current.series.len(),
    };

    match previous {
        None => DataDiffReport {
            date: date.to_string(),
            previous_date: String::new(),
            checked_at: checked_at.to_string(),
            baseline: true,
            totals,
            ..Default::default()
        },
        Some(old) => DataDiffReport {
            date: date.to_string(),
            previous_date: old.refreshed_at.clone(),
            checked_at: checked_at.to_string(),
            baseline: false,
            totals,
            channels: diff_entries(&old.channels, &current.channels, date),
            movies: diff_entries(&old.movies, &current.movies, date),
            series: diff_entries(&old.series, &current.series, date),
        },
    }
}

pub fn build_report(previous: Option<&CatalogSnapshot>, current: &CatalogSnapshot) -> DataDiffReport {
    let (date, checked_at) = now_parts();
    build_report_at(previous, current, &date, &checked_at)
}

/// Insert newest-first, replacing a report for the same day, and keep only
/// the most recent [`MAX_REPORTS`] reports.
pub fn push_report(reports: &mut Vec<DataDiffReport>, report: DataDiffReport, max: usize) {
    reports.retain(|existing| existing.date != report.date);
    reports.insert(0, report);
    if reports.len() > max {
        reports.truncate(max);
    }
}

pub fn snapshot_from_lists(
    channels: Vec<Stream>,
    movies: Vec<VodStream>,
    series: Vec<SeriesStream>,
    refreshed_at: &str,
    server_key: &str,
) -> CatalogSnapshot {
    CatalogSnapshot {
        refreshed_at: refreshed_at.to_string(),
        server_key: server_key.to_string(),
        channels: channels
            .into_iter()
            .map(|s| CatalogEntry {
                id: s.stream_id,
                name: s.name,
                category: s.category_id,
                date: s.added,
            })
            .collect(),
        movies: movies
            .into_iter()
            .map(|s| CatalogEntry {
                id: s.stream_id,
                name: s.name,
                category: s.category_id,
                date: s.added,
            })
            .collect(),
        series: series
            .into_iter()
            .map(|s| CatalogEntry {
                id: s.series_id,
                name: s.name,
                category: s.category_id,
                date: s.last_modified,
            })
            .collect(),
    }
}

fn server_key(config: &ServerConfig) -> Result<String> {
    Ok(format!(
        "{}|{}",
        normalize_base_url(&config.url)?,
        config.username.trim()
    ))
}

/// Fetch all three catalogs. Calls stay sequential: some providers answer
/// parallel bursts with HTTP 461.
async fn fetch_snapshot(config: &ServerConfig, server_key: &str) -> Result<CatalogSnapshot> {
    let (today, _) = now_parts();
    let channels: Vec<Stream> = api_get(&api_url(config, "get_live_streams")?).await?;
    let movies: Vec<VodStream> = api_get(&api_url(config, "get_vod_streams")?).await?;
    let series: Vec<SeriesStream> = api_get(&api_url(config, "get_series")?).await?;
    Ok(snapshot_from_lists(
        channels,
        movies,
        series,
        &today,
        server_key,
    ))
}

fn read_snapshot(store: &tauri_plugin_store::Store<tauri::Wry>) -> Option<CatalogSnapshot> {
    store
        .get(SNAPSHOT_KEY)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
}

fn read_baseline(store: &tauri_plugin_store::Store<tauri::Wry>) -> Option<CatalogSnapshot> {
    store
        .get(BASELINE_KEY)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
}

fn read_reports(store: &tauri_plugin_store::Store<tauri::Wry>) -> Vec<DataDiffReport> {
    store
        .get(REPORTS_KEY)
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default()
}

/// Return the cached report for today when the refresh is already done or
/// another refresh holds the lock.
fn cached_report(
    store: &tauri_plugin_store::Store<tauri::Wry>,
    today: &str,
) -> Option<DataDiffReport> {
    read_reports(store).into_iter().find(|report| report.date == today)
}

/// Refresh the catalog once per day, compute the diff and persist both.
/// `force = true` re-fetches even if today's refresh already succeeded.
pub async fn refresh_catalog(
    config: &ServerConfig,
    app: &AppHandle,
    force: bool,
) -> Result<DataDiffReport> {
    // Wait for an in-flight refresh instead of failing: the hourly ticker and
    // the UI retry loop routinely overlap, and both should get a valid report.
    let lock = app.try_state::<RefreshLock>();
    let _guard = match lock.as_ref() {
        Some(state) => Some(state.0.lock().await),
        None => None,
    };

    let store = app.store(STORE_FILE).map_err(|e| e.to_string())?;
    let (today, _) = now_parts();
    let key = server_key(config)?;
    // Re-read after acquiring the lock: another refresh may have just finished
    // and written today's snapshot and report.
    let latest = read_snapshot(&store);
    let cached = cached_report(&store, &today);
    let up_to_date = latest.as_ref().map_or(false, |s| s.server_key == key)
        && !should_refresh(latest.as_ref().map(|s| s.refreshed_at.as_str()), &today)
        && cached.is_some();
    if !force && up_to_date {
        return Ok(cached.expect("up_to_date requires a cached report"));
    }

    // A snapshot from a different server is never a valid baseline. Snapshots
    // written before `server_key` existed start a new baseline as well.
    let previous = baseline_for_refresh(latest.as_ref(), read_baseline(&store).as_ref(), &today, &key);
    let new_day = latest
        .as_ref()
        .map_or(true, |snapshot| snapshot.refreshed_at != today);

    let snapshot = fetch_snapshot(config, &key).await?;
    let report = build_report(previous.as_ref(), &snapshot);

    let mut reports = read_reports(&store);
    push_report(&mut reports, report.clone(), MAX_REPORTS);
    store.set(
        SNAPSHOT_KEY,
        serde_json::to_value(&snapshot).map_err(|e| e.to_string())?,
    );
    if new_day {
        // Keep the snapshot this report compared against for later same-day
        // re-checks. A null baseline means "first run for this server".
        store.set(
            BASELINE_KEY,
            serde_json::to_value(&previous).map_err(|e| e.to_string())?,
        );
    }
    store.set(
        REPORTS_KEY,
        serde_json::to_value(&reports).map_err(|e| e.to_string())?,
    );
    store.save().map_err(|e| e.to_string())?;

    if let Err(e) = app.emit(REFRESH_EVENT, &report) {
        eprintln!("[catalog] failed to emit refresh event: {e}");
    }
    Ok(report)
}

/// Load persisted reports for the Data Changes view.
pub fn load_catalog_data(app: &AppHandle) -> Result<CatalogView> {
    let store = app.store(STORE_FILE).map_err(|e| e.to_string())?;
    let snapshot = read_snapshot(&store);
    let reports = read_reports(&store);
    let total_changes = reports.first().map_or(0, |report| report.change_count());
    Ok(CatalogView {
        reports,
        total_changes,
        last_refresh: snapshot
            .as_ref()
            .map(|s| s.refreshed_at.clone())
            .unwrap_or_default(),
        totals: snapshot
            .as_ref()
            .map(|s| CatalogCounts {
                channels: s.channels.len(),
                movies: s.movies.len(),
                series: s.series.len(),
            })
            .unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;
    use std::time::{Duration, Instant};

    fn entry(id: i32, name: &str, date: &str) -> CatalogEntry {
        CatalogEntry {
            id,
            name: name.to_string(),
            category: "news".to_string(),
            date: date.to_string(),
        }
    }

    #[test]
    fn civil_from_days_known_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(9_467), (1995, 12, 3));
        assert_eq!(civil_from_days(10_957), (2000, 1, 1));
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    #[test]
    fn daily_refresh_uses_utc_date() {
        assert!(should_refresh(None, "2026-11-29"));
        assert!(should_refresh(Some("2026-11-28"), "2026-11-29"));
        assert!(!should_refresh(Some("2026-11-29"), "2026-11-29"));
    }

    #[test]
    fn same_day_recheck_keeps_the_original_baseline() {
        let yesterday = CatalogSnapshot {
            refreshed_at: "2026-11-28".to_string(),
            server_key: "server".to_string(),
            channels: vec![entry(1, "Old", "")],
            ..Default::default()
        };
        let today = CatalogSnapshot {
            refreshed_at: "2026-11-29".to_string(),
            server_key: "server".to_string(),
            ..Default::default()
        };
        let chosen = baseline_for_refresh(Some(&today), Some(&yesterday), "2026-11-29", "server");
        assert_eq!(chosen.unwrap().refreshed_at, "2026-11-28");

        let next_day = baseline_for_refresh(Some(&today), Some(&yesterday), "2026-11-30", "server");
        assert_eq!(next_day.unwrap().refreshed_at, "2026-11-29");

        let other_server = baseline_for_refresh(Some(&today), Some(&yesterday), "2026-11-29", "other");
        assert!(other_server.is_none());
    }

    #[test]
    fn diff_reports_added_and_dropped_with_dates() {
        let previous = vec![entry(1, "CNN", "2020-01-01"), entry(2, "Old", "2021-02-03")];
        let current = vec![
            entry(2, "Old renamed", "2021-02-03"),
            entry(3, "New", "2026-11-28"),
        ];
        let diff = diff_entries(&previous, &current, "2026-11-29");

        assert_eq!(diff.added.len(), 1);
        assert_eq!(diff.added[0].id, 3);
        assert_eq!(diff.added[0].name, "New");
        assert_eq!(diff.added[0].provider_date, "2026-11-28");
        assert_eq!(diff.added[0].detected_at, "2026-11-29");

        assert_eq!(diff.dropped.len(), 1);
        assert_eq!(diff.dropped[0].id, 1);
        assert_eq!(diff.dropped[0].provider_date, "2020-01-01");
        assert_eq!(diff.dropped[0].detected_at, "2026-11-29");
    }

    #[test]
    fn unchanged_catalog_produces_empty_diff() {
        let same = vec![entry(7, "BBC", "2019-05-05")];
        let diff = diff_entries(&same, &same, "2026-11-29");
        assert!(diff.added.is_empty());
        assert!(diff.dropped.is_empty());
    }

    #[test]
    fn first_snapshot_is_a_baseline_without_false_changes() {
        let snapshot = CatalogSnapshot {
            refreshed_at: "2026-11-29".to_string(),
            server_key: "http://example.com|user".to_string(),
            channels: vec![entry(1, "CNN", "2020-01-01")],
            movies: vec![entry(5, "Movie", "2020-02-02")],
            series: vec![entry(9, "Show", "2020-03-03")],
        };
        let report = build_report_at(None, &snapshot, "2026-11-29", "2026-11-29T08:30:00");
        assert!(report.baseline);
        assert_eq!(report.change_count(), 0);
        assert_eq!(report.totals.channels, 1);
        assert_eq!(report.totals.movies, 1);
        assert_eq!(report.totals.series, 1);
        assert_eq!(report.checked_at, "2026-11-29T08:30:00");
    }

    #[test]
    fn report_compares_all_three_catalogs() {
        let old = CatalogSnapshot {
            refreshed_at: "2026-11-28".to_string(),
            channels: vec![entry(1, "Gone channel", "")],
            movies: vec![entry(2, "Gone movie", "")],
            series: vec![entry(3, "Gone series", "")],
            server_key: "server".to_string(),
        };
        let new = CatalogSnapshot {
            refreshed_at: "2026-11-29".to_string(),
            channels: vec![entry(4, "New channel", "2026-11-29")],
            movies: vec![entry(2, "Gone movie", "")],
            series: vec![entry(3, "Gone series", ""), entry(5, "New series", "")],
            server_key: "server".to_string(),
        };
        let report = build_report_at(Some(&old), &new, "2026-11-29", "2026-11-29T09:00:00");

        assert_eq!(report.previous_date, "2026-11-28");
        assert_eq!(report.channels.added[0].name, "New channel");
        assert_eq!(report.channels.dropped[0].name, "Gone channel");
        assert!(report.movies.added.is_empty());
        assert!(report.movies.dropped.is_empty());
        assert_eq!(report.series.added[0].name, "New series");
        assert_eq!(report.change_count(), 3);
    }

    #[test]
    fn report_history_is_newest_first_deduplicated_and_bounded() {
        let mut reports = Vec::new();
        for day in 1..=5 {
            push_report(
                &mut reports,
                DataDiffReport {
                    date: format!("2026-11-0{}", day),
                    ..Default::default()
                },
                3,
            );
        }
        push_report(
            &mut reports,
            DataDiffReport {
                date: "2026-11-05".to_string(),
                checked_at: "updated".to_string(),
                ..Default::default()
            },
            3,
        );
        assert_eq!(reports.len(), 3);
        assert_eq!(reports[0].date, "2026-11-05");
        assert_eq!(reports[0].checked_at, "updated");
        assert_eq!(reports[2].date, "2026-11-03");
    }

    #[test]
    fn snapshot_from_lists_keeps_provider_dates() {
        let channels = vec![Stream {
            num: 0,
            name: "Live".to_string(),
            stream_type: "live".to_string(),
            stream_id: 12,
            stream_icon: None,
            epg_channel_id: None,
            added: "2026-10-01".to_string(),
            category_id: "4".to_string(),
            custom_sid: None,
            tv_archive: None,
            direct_source: None,
            tv_archive_duration: serde_json::Value::Null,
        }];
        let movies = vec![];
        let series = vec![SeriesStream {
            num: 0,
            name: "Show".to_string(),
            series_id: 33,
            cover: None,
            plot: None,
            cast: None,
            director: None,
            genre: None,
            release_date: None,
            last_modified: "2026-10-02".to_string(),
            category_id: "7".to_string(),
        }];
        let snapshot = snapshot_from_lists(channels, movies, series, "2026-11-29", "server");
        assert_eq!(snapshot.channels[0].date, "2026-10-01");
        assert_eq!(snapshot.series[0].date, "2026-10-02");
        assert_eq!(snapshot.refreshed_at, "2026-11-29");
    }

    #[test]
    fn legacy_snapshot_without_new_fields_deserializes() {
        let json = r#"{"refreshed_at":"2026-11-29","channels":[{"id":1,"name":"A"}]}"#;
        let snapshot: CatalogSnapshot = serde_json::from_str(json).unwrap();
        assert_eq!(snapshot.server_key, "");
        assert_eq!(snapshot.channels[0].category, "");
        assert_eq!(snapshot.channels[0].date, "");
    }

    fn mock_provider(bodies: Vec<String>) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let handle = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            for body in bodies {
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            if Instant::now() > deadline {
                                panic!("mock provider timed out waiting for a request");
                            }
                            thread::sleep(Duration::from_millis(10));
                        }
                        Err(e) => panic!("mock provider accept failed: {e}"),
                    }
                };
                stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        (format!("http://{}", addr), handle)
    }

    fn live_json(items: &[(i32, &str, &str)]) -> String {
        let values: Vec<_> = items
            .iter()
            .map(|(id, name, added)| {
                json!({
                    "stream_id": id,
                    "name": name,
                    "added": added,
                    "category_id": "1",
                    "stream_type": "live"
                })
            })
            .collect();
        serde_json::to_string(&values).unwrap()
    }

    fn vod_json(items: &[(i32, &str, &str)]) -> String {
        let values: Vec<_> = items
            .iter()
            .map(|(id, name, added)| {
                json!({
                    "stream_id": id,
                    "name": name,
                    "added": added,
                    "category_id": "2",
                    "container_extension": "mkv"
                })
            })
            .collect();
        serde_json::to_string(&values).unwrap()
    }

    fn series_json(items: &[(i32, &str, &str)]) -> String {
        let values: Vec<_> = items
            .iter()
            .map(|(id, name, modified)| {
                json!({
                    "series_id": id,
                    "name": name,
                    "last_modified": modified,
                    "category_id": "3"
                })
            })
            .collect();
        serde_json::to_string(&values).unwrap()
    }

    /// Exercise the real provider-response -> snapshot -> diff pipeline with a
    /// mock IPTV server: a channel is added, one dropped, one merely renamed,
    /// a movie added and a series removed between two daily checks.
    #[tokio::test]
    async fn changed_provider_data_produces_daily_diff() {
        let (url1, server1) = mock_provider(vec![
            live_json(&[(1, "CNN", "2020-01-01"), (2, "BBC", "2020-02-02")]),
            vod_json(&[(10, "Movie A", "2020-03-03")]),
            series_json(&[(20, "Show A", "2020-04-04")]),
        ]);
        let config1 = ServerConfig {
            url: url1,
            username: "user".to_string(),
            password: "pass".to_string(),
        };
        let key = server_key(&config1).unwrap();
        let mut first = fetch_snapshot(&config1, &key).await.unwrap();
        first.refreshed_at = "2026-11-28".to_string();
        server1.join().unwrap();

        let (url2, server2) = mock_provider(vec![
            live_json(&[
                (2, "BBC World", "2020-02-02"),
                (3, "New TV", "2026-11-28"),
            ]),
            vod_json(&[
                (10, "Movie A", "2020-03-03"),
                (11, "Movie B", "2026-11-27"),
            ]),
            series_json(&[]),
        ]);
        let config2 = ServerConfig {
            url: url2,
            ..config1.clone()
        };
        let mut second = fetch_snapshot(&config2, &key).await.unwrap();
        second.refreshed_at = "2026-11-29".to_string();
        second.server_key = key.clone();
        server2.join().unwrap();

        let report = build_report_at(
            Some(&first),
            &second,
            "2026-11-29",
            "2026-11-29T10:00:00",
        );
        assert!(!report.baseline);
        assert_eq!(report.previous_date, "2026-11-28");
        assert_eq!(report.checked_at, "2026-11-29T10:00:00");

        assert_eq!(report.channels.added.len(), 1);
        assert_eq!(report.channels.added[0].name, "New TV");
        assert_eq!(report.channels.added[0].provider_date, "2026-11-28");
        assert_eq!(report.channels.added[0].detected_at, "2026-11-29");
        assert_eq!(report.channels.dropped.len(), 1);
        assert_eq!(report.channels.dropped[0].name, "CNN");
        assert_eq!(report.channels.dropped[0].detected_at, "2026-11-29");
        // A rename keeps the same provider id, so it is neither added nor dropped.
        assert!(report.channels.added.iter().all(|i| i.name != "BBC World"));
        assert!(report.channels.dropped.iter().all(|i| i.name != "BBC World"));

        assert_eq!(report.movies.added.len(), 1);
        assert_eq!(report.movies.added[0].name, "Movie B");
        assert!(report.movies.dropped.is_empty());
        assert_eq!(report.series.dropped.len(), 1);
        assert_eq!(report.series.dropped[0].name, "Show A");
        assert_eq!(report.change_count(), 4);
    }

    /// A second check on the same day must still compare against yesterday's
    /// snapshot, otherwise the UI would replace today's diff with an empty one.
    #[tokio::test]
    async fn same_day_recheck_uses_original_baseline() {
        let (url1, server1) = mock_provider(vec![
            live_json(&[(1, "CNN", "2020-01-01")]),
            vod_json(&[]),
            series_json(&[]),
        ]);
        let config1 = ServerConfig {
            url: url1,
            username: "user".to_string(),
            password: "pass".to_string(),
        };
        let key = server_key(&config1).unwrap();
        let mut yesterday = fetch_snapshot(&config1, &key).await.unwrap();
        yesterday.refreshed_at = "2026-11-28".to_string();
        server1.join().unwrap();

        let (url2, server2) = mock_provider(vec![
            live_json(&[(2, "New TV", "2026-11-28")]),
            vod_json(&[]),
            series_json(&[]),
        ]);
        let config2 = ServerConfig {
            url: url2,
            ..config1.clone()
        };
        let mut today = fetch_snapshot(&config2, &key).await.unwrap();
        today.refreshed_at = "2026-11-29".to_string();
        today.server_key = key.clone();
        server2.join().unwrap();

        let (url3, server3) = mock_provider(vec![
            live_json(&[(2, "New TV", "2026-11-28"), (3, "Late TV", "2026-11-29")]),
            vod_json(&[]),
            series_json(&[]),
        ]);
        let config3 = ServerConfig {
            url: url3,
            ..config1.clone()
        };
        let mut rechecked = fetch_snapshot(&config3, &key).await.unwrap();
        rechecked.refreshed_at = "2026-11-29".to_string();
        rechecked.server_key = key.clone();
        server3.join().unwrap();

        let baseline = baseline_for_refresh(Some(&today), Some(&yesterday), "2026-11-29", &key)
            .expect("same-day recheck should keep yesterday as baseline");
        let report = build_report_at(Some(&baseline), &rechecked, "2026-11-29", "2026-11-29T11:00:00");
        assert_eq!(report.previous_date, "2026-11-28");
        assert_eq!(report.channels.added.len(), 2);
        assert_eq!(report.channels.dropped.len(), 1);
        assert_eq!(report.channels.dropped[0].name, "CNN");
        assert_eq!(report.change_count(), 3);
    }
}
