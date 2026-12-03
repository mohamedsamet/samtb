//! Intelligent matching between LiveOnSat diffuser names and our own
//! channel list.
//!
//! A diffuser (e.g. `beIN SPORTS 1 FR`) never spells a channel exactly the
//! way the IPTV provider does (e.g. `beIN SPORTS 1 FHD`), so the matcher
//! works on normalized keyword sets instead of raw strings:
//!
//! 1. both sides are lowercased, accent-folded and split into tokens
//!    (quality words such as `FHD`/`1080` are pulled out first and used
//!    only for ranking - FHD always wins ties);
//! 2. country/region words are canonicalized through alias groups, so
//!    `FRANCE`/`FR`/`FRENCH` and `MENA`/`AR`/`ARABIC` (MENA is the Arabic
//!    feed, not the French one) all collapse to one concept;
//! 3. candidates are shortlisted through an inverted token index with a
//!    sorted token table for prefix lookups, then scored with
//!    concept-exact > raw-exact > prefix > substring > fuzzy (bounded
//!    edit distance) matches, penalized when the two sides name
//!    different countries;
//! 4. only matches above a confidence threshold are returned, best first,
//!    FHD preferred on equal confidence.
//!
//! The index is built once per provider and cached in Tauri state; a query
//! then costs one pass over the shortlisted candidates.

use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Mutex;
use strsim::normalized_levenshtein;
use tauri::State;
use unicode_normalization::UnicodeNormalization;

/// Minimum confidence (0..1) for a channel to be proposed.
const MIN_SCORE: f32 = 0.5;
/// Maximum proposals returned per diffuser name.
const MAX_MATCHES: usize = 5;

/// Words that carry no identity: quality tags, generic suffixes and the
/// site's classification words. Removed from both sides before scoring
/// (quality is re-read from the raw name for ranking).
const NOISE_TOKENS: &[&str] = &[
    "tv", "the", "hd", "fhd", "uhd", "qhd", "sd", "4k", "8k", "1080", "1080p", "720", "720p",
    "576", "480", "channel", "channels", "ch", "live", "free", "pay", "iptv", "sat", "ci", "web",
    "app", "official", "full", "quality",
];

/// Country / region alias groups. The first entry of each group is the
/// canonical concept; every other entry maps to it. Group membership is
/// also used to detect *conflicting* countries (a French diffuser must not
/// be matched with the Arabic feed, and vice versa).
///
/// Note: `ar` belongs to the MENA/Arabic group on purpose - providers
/// suffix Arabic feeds with `AR`. Argentina is kept separate as
/// `arg`/`argentina` because the bare code is ambiguous.
const ALIAS_GROUPS: &[&[&str]] = &[
    &["fr", "france", "french", "francais"],
    &["es", "spain", "spanish", "espanol", "castellano"],
    &["it", "italy", "italian", "italia"],
    &["ar", "mena", "arabic", "arab"],
    &[
        "uk",
        "gb",
        "britain",
        "british",
        "england",
        "english",
        "greatbritain",
    ],
    &["us", "usa", "america", "american", "unitedstates"],
    &["de", "germany", "german", "deutschland"],
    &["pt", "portugal", "portuguese"],
    &["nl", "netherlands", "dutch", "holland"],
    &["tr", "turkey", "turkish", "turkiye"],
    &["ru", "russia", "russian"],
    &["br", "brazil", "brazilian", "brasil"],
    &["gr", "greece", "greek"],
    &["rs", "serbia", "serbian"],
    &["hr", "croatia", "croatian"],
    &["pl", "poland", "polish"],
    &["se", "sweden", "swedish"],
    &["no", "norway", "norwegian"],
    &["dk", "denmark", "danish"],
    &["fi", "finland", "finnish"],
    &["ie", "ireland", "irish"],
    &["be", "belgium", "belgian"],
    &["ch", "switzerland", "swiss"],
    &["at", "austria", "austrian"],
    &["cz", "czech", "czechia"],
    &["ro", "romania", "romanian"],
    &["hu", "hungary", "hungarian"],
    &["bg", "bulgaria", "bulgarian"],
    &["ua", "ukraine", "ukrainian"],
    &["il", "israel", "israeli"],
    &["sa", "saudi", "saudiarabia"],
    &["qa", "qatar", "qatari"],
    &["ae", "uae", "emirates", "dubai"],
    &["eg", "egypt", "egyptian"],
    &["ma", "morocco", "moroccan"],
    &["tn", "tunisia", "tunisian"],
    &["ng", "nigeria", "nigerian"],
    &["za", "southafrica", "southafrican"],
    &["in", "india", "indian"],
    &["jp", "japan", "japanese"],
    &["kr", "korea", "korean"],
    &["cn", "china", "chinese"],
    &["au", "australia", "australian"],
    &["ca", "canada", "canadian"],
    &["mx", "mexico", "mexican"],
    &["arg", "argentina", "argentinian"],
];

/// Quality tiers read from the raw name. FHD ranks first by design - when
/// several feeds of the same channel are proposed, the FHD one wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Quality {
    Unknown = 0,
    Sd = 1,
    Hd = 2,
    Uhd = 3,
    Fhd = 4,
}

impl Quality {
    /// `FHD` is checked before the bare `HD` substring so `FHD` never
    /// degrades to `Hd`.
    fn from_name(normalized: &str) -> Quality {
        if normalized.contains("fhd") || normalized.contains("1080") {
            Quality::Fhd
        } else if normalized.contains("uhd")
            || normalized.contains("4k")
            || normalized.contains("2160")
        {
            Quality::Uhd
        } else if normalized.contains("hd") || normalized.contains("720") {
            Quality::Hd
        } else if normalized.contains("sd")
            || normalized.contains("576")
            || normalized.contains("480")
        {
            Quality::Sd
        } else {
            Quality::Unknown
        }
    }

    fn label(self) -> &'static str {
        match self {
            Quality::Fhd => "fhd",
            Quality::Uhd => "uhd",
            Quality::Hd => "hd",
            Quality::Sd => "sd",
            Quality::Unknown => "unknown",
        }
    }
}

/// One proposed channel for a diffuser name.
#[derive(Debug, Clone, Serialize)]
pub struct ChannelMatch {
    pub stream_id: i32,
    pub name: String,
    pub stream_icon: Option<String>,
    /// Confidence in `0..1`.
    pub score: f32,
    /// Best quality tier found in the channel name (`fhd`, `hd`, ...).
    pub quality: String,
}

/// A channel as stored in the index: raw tokens for prefix/fuzzy work,
/// canonical concepts for country-aware exact matching.
struct Entry {
    stream_id: i32,
    name: String,
    stream_icon: Option<String>,
    quality: Quality,
    /// Canonical form of every non-noise token (alias-group collapsed).
    concepts: HashSet<String>,
    /// Non-noise tokens as written (normalized, accent-folded).
    tokens: Vec<String>,
    /// Country concepts present in the name, empty when none is named.
    countries: HashSet<String>,
}

/// Query ready to be scored against the index.
struct Query {
    /// (canonical concept, raw token) pairs, noise removed.
    terms: Vec<(String, String)>,
    countries: HashSet<String>,
    /// Raw normalized name, used for whole-name containment bonus.
    whole: String,
}

/// Built once per provider; queried many times (one per diffuser).
pub struct ChannelIndex {
    entries: Vec<Entry>,
    /// concept -> entry positions, for exact shortlisting.
    postings: HashMap<String, Vec<usize>>,
    /// Distinct concepts, sorted, for prefix-range shortlisting.
    sorted_concepts: Vec<String>,
}

fn normalize(text: &str) -> String {
    // Strip accents: NFD splits `é` into `e` + combining acute; combining
    // marks are not alphanumeric, so the pass below turns them into spaces
    // that `split_whitespace` collapses away.
    let folded: String = text.nfd().collect();
    let mut out = String::with_capacity(folded.len());
    for ch in folded.chars() {
        if ch.is_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(' ');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// token -> alias-group canonical, built once from `ALIAS_GROUPS`.
fn alias_map() -> HashMap<&'static str, &'static str> {
    let mut map = HashMap::new();
    for group in ALIAS_GROUPS {
        let canonical = group[0];
        for variant in group.iter() {
            map.insert(*variant, canonical);
        }
    }
    map
}

fn is_noise(token: &str) -> bool {
    NOISE_TOKENS.contains(&token)
}

/// Collapse a token through the alias table (identity when absent).
fn canonical<'a>(token: &'a str, aliases: &HashMap<&'static str, &'a str>) -> String {
    aliases
        .get(token)
        .map(|c| (*c).to_string())
        .unwrap_or_else(|| token.to_string())
}

/// Country concepts of a canonical token set (empty when none applies).
fn countries_of(
    concepts: &HashSet<String>,
    aliases: &HashMap<&'static str, &'static str>,
) -> HashSet<String> {
    concepts
        .iter()
        .filter(|c| {
            aliases
                .get(c.as_str())
                .map_or(false, |canon| *canon == c.as_str())
        })
        .cloned()
        .collect()
}

impl Query {
    fn parse(name: &str, aliases: &HashMap<&'static str, &'static str>) -> Query {
        let whole = normalize(name);
        let mut terms = Vec::new();
        let mut concepts = HashSet::new();
        for token in whole.split_whitespace() {
            if is_noise(token) {
                continue;
            }
            let concept = canonical(token, aliases);
            // Keep one term per concept so `FRANCE FR` does not double-count.
            if concepts.insert(concept.clone()) {
                terms.push((concept, token.to_string()));
            }
        }
        let countries = countries_of(&concepts, aliases);
        Query {
            terms,
            countries,
            whole,
        }
    }

    fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }
}

impl ChannelIndex {
    pub fn build(streams: &[crate::api_types::Stream]) -> ChannelIndex {
        let aliases = alias_map();
        let mut entries = Vec::with_capacity(streams.len());
        let mut postings: HashMap<String, Vec<usize>> = HashMap::new();

        for stream in streams {
            let normalized = normalize(&stream.name);
            let mut concepts = HashSet::new();
            let mut tokens = Vec::new();
            for token in normalized.split_whitespace() {
                if is_noise(token) {
                    continue;
                }
                let concept = canonical(token, &aliases);
                if concepts.insert(concept.clone()) {
                    tokens.push(token.to_string());
                }
            }
            if concepts.is_empty() {
                // Nothing to match on (e.g. a name made only of quality
                // words); skip instead of letting it match everything.
                continue;
            }
            let countries = countries_of(&concepts, &aliases);
            let position = entries.len();
            for concept in &concepts {
                postings.entry(concept.clone()).or_default().push(position);
            }
            entries.push(Entry {
                stream_id: stream.stream_id,
                name: stream.name.clone(),
                stream_icon: stream.stream_icon.clone(),
                quality: Quality::from_name(&normalized),
                concepts,
                tokens,
                countries,
            });
        }

        let mut sorted_concepts: Vec<String> = postings.keys().cloned().collect();
        sorted_concepts.sort_unstable();

        ChannelIndex {
            entries,
            postings,
            sorted_concepts,
        }
    }

    /// Entry positions worth scoring: every entry sharing an exact concept
    /// or a concept prefixed by a query term (e.g. query `franc` finds
    /// `france`). Falls back to a full scan when the query has no usable
    /// term so fuzzy-only names still get a chance.
    fn candidates(&self, query: &Query) -> Vec<usize> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();

        let add = |position: usize, seen: &mut HashSet<usize>, out: &mut Vec<usize>| {
            if seen.insert(position) {
                out.push(position);
            }
        };

        for (concept, token) in &query.terms {
            // Exact concept hit (aliases already collapsed at parse time).
            if let Some(positions) = self.postings.get(concept) {
                for &p in positions {
                    add(p, &mut seen, &mut out);
                }
            }
            // Concepts starting with the raw query token (prefix range).
            if token.len() >= 3 {
                let start = self
                    .sorted_concepts
                    .partition_point(|c| c.as_str() < token.as_str());
                let mut idx = start;
                while idx < self.sorted_concepts.len()
                    && self.sorted_concepts[idx].starts_with(token.as_str())
                {
                    if let Some(positions) = self.postings.get(&self.sorted_concepts[idx].clone()) {
                        for &p in positions {
                            add(p, &mut seen, &mut out);
                        }
                    }
                    idx += 1;
                }
            }
        }

        if out.is_empty() {
            // Nothing exact/prefix: let the fuzzy pass see everything.
            out.extend(0..self.entries.len());
        }
        out
    }

    /// Score every candidate against the query; returns the best matches
    /// above `MIN_SCORE`, FHD first on ties.
    pub fn query(&self, name: &str) -> Vec<ChannelMatch> {
        let aliases = alias_map();
        let query = Query::parse(name, &aliases);
        if query.is_empty() {
            return Vec::new();
        }

        let mut scored: Vec<ChannelMatch> = Vec::new();
        for position in self.candidates(&query) {
            let entry = &self.entries[position];
            if let Some(score) = self.score(entry, &query) {
                scored.push(ChannelMatch {
                    stream_id: entry.stream_id,
                    name: entry.name.clone(),
                    stream_icon: entry.stream_icon.clone(),
                    score,
                    quality: entry.quality.label().to_string(),
                });
            }
        }

        // Confidence first, then quality: equal matches surface the FHD
        // feed (requirement: always prefer FHD when several choices exist).
        scored.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| quality_rank(&b.quality).cmp(&quality_rank(&a.quality)))
                .then_with(|| a.name.cmp(&b.name))
        });
        scored.truncate(MAX_MATCHES);
        scored
    }

    fn score(&self, entry: &Entry, query: &Query) -> Option<f32> {
        // A named country on both sides that disagrees is a hard reject:
        // MENA/AR must never resolve to the FR feed and vice versa.
        if !query.countries.is_empty()
            && !entry.countries.is_empty()
            && query.countries.is_disjoint(&entry.countries)
        {
            return None;
        }

        let mut total = 0.0f32;
        let mut matched = 0.0f32;
        let mut best = 0.0f32;
        for (concept, token) in &query.terms {
            let strength = self.term_strength(entry, concept, token);
            total += 1.0;
            matched += strength;
            best = best.max(strength);
        }
        if total == 0.0 {
            return None;
        }

        let mut score = matched / total;

        // Whole-name containment is a strong signal (`beIN SPORTS 1 FR`
        // inside `beIN SPORTS 1 FRANCE FHD`).
        if query.whole.len() >= 4 && entry.name.to_lowercase().contains(&query.whole) {
            score = (score + 0.35).min(1.0);
        }

        // At least one solid term must have matched, otherwise very short
        // generic queries would match on partial noise alone.
        if best < 0.4 {
            return None;
        }

        (score >= MIN_SCORE).then_some(score)
    }

    /// Best strength of one query term against the entry's tokens:
    /// concept-exact 1.0, raw-exact 0.9, prefix 0.7, substring 0.55,
    /// fuzzy 0.45 (long tokens only, bounded edit distance).
    fn term_strength(&self, entry: &Entry, concept: &str, token: &str) -> f32 {
        if entry.concepts.contains(concept) {
            return 1.0;
        }
        let mut best = 0.0f32;
        for candidate in &entry.tokens {
            if candidate == token {
                best = best.max(0.9);
            } else if (candidate.starts_with(token) || token.starts_with(candidate))
                && candidate.len().min(token.len()) >= 3
            {
                best = best.max(0.7);
            } else if candidate.contains(token) && token.len() >= 4 {
                best = best.max(0.55);
            } else if token.len() >= 4
                && candidate.len() >= 4
                && (candidate.len() as i32 - token.len() as i32).abs() <= 2
                && normalized_levenshtein(candidate, token) >= 0.82
            {
                best = best.max(0.45);
            }
            if best >= 1.0 {
                break;
            }
        }
        best
    }
}

fn quality_rank(label: &str) -> u8 {
    match label {
        "fhd" => 4,
        "uhd" => 3,
        "hd" => 2,
        "sd" => 1,
        _ => 0,
    }
}

/// Cached index plus the fingerprint of the stream list it was built from,
/// so rebuilding only happens when the provider list actually changes.
#[derive(Default)]
pub struct MatcherCache(Mutex<Option<(u64, ChannelIndex)>>);

/// Cheap fingerprint of a stream list: size, id sum and a name hash. Two
/// different lists colliding is implausible and harmless (worst case one
/// stale query result).
fn fingerprint(streams: &[crate::api_types::Stream]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    streams.len().hash(&mut hasher);
    streams.iter().for_each(|s| {
        s.stream_id.hash(&mut hasher);
        s.name.hash(&mut hasher);
    });
    hasher.finish()
}

/// Build (or refresh) the index from the provider's full live list.
///
/// The UI calls this once right after loading `allLiveStreams`, so fixture
/// queries never pay for the list serialization on every modal open.
/// Returns a fingerprint of the indexed list.
#[tauri::command]
pub fn set_matcher_streams(
    cache: State<'_, MatcherCache>,
    streams: Vec<crate::api_types::Stream>,
) -> u64 {
    let key = fingerprint(&streams);
    let mut guard = cache.0.lock().unwrap();
    if guard.as_ref().map(|(k, _)| *k) != Some(key) {
        *guard = Some((key, ChannelIndex::build(&streams)));
    }
    key
}

/// Match every diffuser name against the indexed channel list.
///
/// Errors when the index is not warm yet so the UI can load the streams
/// and call `set_matcher_streams` before retrying.
#[tauri::command]
pub fn match_fixture_channels(
    cache: State<'_, MatcherCache>,
    names: Vec<String>,
) -> Result<Vec<Vec<ChannelMatch>>, String> {
    let guard = cache.0.lock().unwrap();
    let index = &guard
        .as_ref()
        .ok_or_else(|| "channel index not built yet".to_string())?
        .1;
    Ok(names.iter().map(|name| index.query(name)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api_types::Stream;

    fn stream(id: i32, name: &str) -> Stream {
        Stream {
            num: id,
            name: name.to_string(),
            stream_type: "live".to_string(),
            stream_id: id,
            stream_icon: Some(format!("http://icons/{id}.png")),
            epg_channel_id: None,
            added: String::new(),
            category_id: "1".to_string(),
            custom_sid: None,
            tv_archive: None,
            direct_source: None,
            tv_archive_duration: serde_json::Value::Null,
        }
    }

    fn index(names: &[&str]) -> ChannelIndex {
        let streams: Vec<Stream> = names
            .iter()
            .enumerate()
            .map(|(i, n)| stream(i as i32 + 1, n))
            .collect();
        ChannelIndex::build(&streams)
    }

    fn names(matches: &[ChannelMatch]) -> Vec<&str> {
        matches.iter().map(|m| m.name.as_str()).collect()
    }

    #[test]
    fn matches_exact_and_noisy_names() {
        let idx = index(&["beIN SPORTS 1 FHD", "Sky Sports Main Event HD"]);
        let hits = idx.query("beIN SPORTS 1");
        assert_eq!(names(&hits), vec!["beIN SPORTS 1 FHD"]);
    }

    #[test]
    fn country_aliases_collapse_fr_and_france() {
        let idx = index(&["TF1 FRANCE HD", "Canal+ FR"]);
        assert!(!idx.query("TF1 FRANCE").is_empty());
        assert!(!idx.query("CANAL FR").is_empty());
        // The French diffuser must not resolve to an Arabic-only list.
        let arabic = index(&["beIN SPORTS 1 AR"]);
        assert!(arabic.query("beIN SPORTS 1 FR").is_empty());
        // ...and MENA means the AR feed, not FR.
        let mena = index(&["beIN SPORTS 1 AR", "beIN SPORTS 1 FR"]);
        let hits = mena.query("beIN SPORTS 1 MENA");
        assert_eq!(names(&hits), vec!["beIN SPORTS 1 AR"]);
    }

    #[test]
    fn fhd_wins_over_hd_on_equal_confidence() {
        let idx = index(&["DAZN 1 HD", "DAZN 1 FHD", "DAZN 1 SD"]);
        let hits = idx.query("DAZN 1");
        assert_eq!(hits.len(), 3);
        assert_eq!(hits[0].name, "DAZN 1 FHD");
        assert_eq!(hits[0].quality, "fhd");
        assert_eq!(hits[1].name, "DAZN 1 HD");
    }

    #[test]
    fn fuzzy_typo_still_matches() {
        let idx = index(&["Movistar LaLiga"]);
        let hits = idx.query("Movistar LaLiga");
        assert!(!hits.is_empty());
        let typo = idx.query("Movistarr LaLiga");
        assert!(!typo.is_empty(), "typo should fuzzy-match");
    }

    #[test]
    fn prefix_and_containment_work() {
        let idx = index(&["beIN SPORTS 1 FRANCE FHD"]);
        assert!(!idx.query("beIN SPORTS FRANC").is_empty());
        assert!(!idx.query("beIN SPORTS 1 FR").is_empty());
    }

    #[test]
    fn unrelated_channels_are_not_proposed() {
        let idx = index(&["Cartoon Network", "National Geographic"]);
        assert!(idx.query("Real Madrid v Barcelona").is_empty());
    }

    #[test]
    fn noise_words_do_not_break_matching() {
        let idx = index(&["Sky Sports Main Event FHD"]);
        assert!(!idx.query("Sky Sports Main Event UK HD").is_empty());
    }

    #[test]
    fn empty_or_noise_only_query_returns_nothing() {
        let idx = index(&["beIN SPORTS 1 FHD"]);
        assert!(idx.query("").is_empty());
        assert!(idx.query("HD FHD 4K").is_empty());
    }

    #[test]
    fn quality_order_is_fhd_above_uhd() {
        assert!(Quality::Fhd > Quality::Uhd);
        assert_eq!(Quality::from_name("bein 1 fhd"), Quality::Fhd);
        assert_eq!(Quality::from_name("bein 1 4k"), Quality::Uhd);
        assert_eq!(Quality::from_name("bein 1"), Quality::Unknown);
    }
}
