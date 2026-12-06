use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;

/// Deserialize a field the provider may send as null (or even a number)
/// into a plain string instead of failing the whole response.
fn null_to_empty_string<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value {
        serde_json::Value::String(s) => s,
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    })
}

// Types sent to the frontend (clean, consistent)
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ServerConfig {
    pub url: String,
    pub username: String,
    pub password: String,
}

/// A saved favorite live channel. Kept minimal so favorites survive even if
/// the full channel list changes on the server.
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Favorite {
    pub stream_id: i32,
    pub name: String,
    #[serde(default)]
    pub stream_icon: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Category {
    pub category_id: String,
    pub category_name: String,
    #[serde(default)]
    pub parent_id: serde_json::Value,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Stream {
    #[serde(default)]
    pub num: i32,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub name: String,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub stream_type: String,
    #[serde(default)]
    pub stream_id: i32,
    pub stream_icon: Option<String>,
    pub epg_channel_id: Option<String>,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub added: String,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub category_id: String,
    pub custom_sid: Option<String>,
    pub tv_archive: Option<i32>,
    pub direct_source: Option<String>,
    #[serde(default)]
    pub tv_archive_duration: serde_json::Value,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct VodStream {
    #[serde(default)]
    pub num: i32,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub name: String,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub stream_type: String,
    #[serde(default)]
    pub stream_id: i32,
    pub stream_icon: Option<String>,
    pub rating: Option<String>,
    pub rating_5based: Option<serde_json::Value>,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub added: String,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub category_id: String,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub container_extension: String,
    pub custom_sid: Option<String>,
    pub direct_source: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SeriesStream {
    #[serde(default)]
    pub num: i32,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub name: String,
    #[serde(default)]
    pub series_id: i32,
    pub cover: Option<String>,
    pub plot: Option<String>,
    pub cast: Option<String>,
    pub director: Option<String>,
    pub genre: Option<String>,
    pub release_date: Option<String>,
    // The provider sometimes sends null instead of a string for these fields.
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub last_modified: String,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub category_id: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Episode {
    // API calls it "id"; expose as stream_id for the frontend
    #[serde(alias = "id", default)]
    pub stream_id: i32,
    #[serde(default)]
    pub episode_num: i32,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub title: String,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub container_extension: String,
    #[serde(default)]
    pub season: i32,
    pub custom_sid: Option<String>,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub released: String,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub duration: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SeriesInfo {
    pub info: SeriesStream,
    pub episodes: HashMap<String, Vec<Episode>>,
}

// Raw episode from the API - has nested `info` object with air_date/duration
#[derive(Debug, Deserialize)]
pub struct RawEpisode {
    #[serde(default)]
    pub id: serde_json::Value,
    #[serde(default)]
    pub episode_num: i32,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub title: String,
    #[serde(default, deserialize_with = "null_to_empty_string")]
    pub container_extension: String,
    #[serde(default)]
    pub season: i32,
    #[serde(default)]
    pub custom_sid: Option<String>,
    #[serde(default)]
    pub info: serde_json::Value,
}

impl RawEpisode {
    pub fn into_episode(self) -> Episode {
        let stream_id = match self.id {
            serde_json::Value::String(s) => s.parse().unwrap_or(0),
            serde_json::Value::Number(n) => n.as_i64().unwrap_or(0) as i32,
            _ => 0,
        };
        let released = self
            .info
            .get("air_date")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let duration = self
            .info
            .get("duration")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        Episode {
            stream_id,
            episode_num: self.episode_num,
            title: self.title,
            container_extension: self.container_extension,
            season: self.season,
            custom_sid: self.custom_sid,
            released,
            duration,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct RawSeriesInfo {
    pub info: SeriesStream,
    pub episodes: HashMap<String, Vec<RawEpisode>>,
}

impl RawSeriesInfo {
    pub fn into_series_info(self) -> SeriesInfo {
        let episodes = self
            .episodes
            .into_iter()
            .map(|(k, v)| (k, v.into_iter().map(|e| e.into_episode()).collect()))
            .collect();
        SeriesInfo {
            info: self.info,
            episodes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn series_stream_accepts_null_string_fields() {
        let json = r#"{
            "num": 1,
            "name": "Test Series",
            "series_id": 42,
            "last_modified": null,
            "category_id": null,
            "release_date": null
        }"#;
        let series: SeriesStream = serde_json::from_str(json).unwrap();
        assert_eq!(series.name, "Test Series");
        assert_eq!(series.category_id, "");
        assert_eq!(series.last_modified, "");
    }

    #[test]
    fn vod_stream_accepts_null_string_fields() {
        let json = r#"{
            "num": 1,
            "name": null,
            "stream_type": "movie",
            "stream_id": 7,
            "added": null,
            "category_id": null,
            "container_extension": "mkv"
        }"#;
        let vod: VodStream = serde_json::from_str(json).unwrap();
        assert_eq!(vod.name, "");
        assert_eq!(vod.category_id, "");
        assert_eq!(vod.container_extension, "mkv");
    }
}
