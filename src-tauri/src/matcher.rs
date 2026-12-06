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
use std::sync::{LazyLock, Mutex};
use strsim::normalized_levenshtein;
use tauri::State;
use unicode_normalization::char::is_combining_mark;
use unicode_normalization::UnicodeNormalization;

/// Minimum confidence (0..1) for a channel to be proposed.
const MIN_SCORE: f32 = 0.5;
/// Maximum proposals returned per diffuser name. Two: the modal renders one
/// icon per proposal, and more than a couple of guesses just adds noise.
const MAX_MATCHES: usize = 2;

/// Words that carry no identity: quality tags, generic suffixes and the
/// site's classification words. Removed from both sides before scoring
/// (quality is re-read from the raw name for ranking).
///
/// `ch` stays here on purpose: mid-name it is the "Channel" abbreviation
/// (`DISNEY CH`). The country code `CH` is read out of the leading
/// `|CH|` provider tag instead, which bypasses this list.
const NOISE_TOKENS: &[&str] = &[
    "tv", "the", "hd", "fhd", "uhd", "qhd", "sd", "4k", "8k", "1080", "1080p", "720", "720p",
    "576", "480", "channel", "channels", "ch", "live", "free", "pay", "iptv", "sat", "ci", "web",
    "app", "official", "full", "quality", "of",
];

/// Multi-word country names, rejoined before tokenization.
///
/// The alias table stores these joined (`unitedstates`), which would be
/// unreachable otherwise: splitting turns "United States" into two tokens
/// and neither half is a country on its own. Longer phrases come first so
/// they win over their prefix. Spellings are post-`normalize`, i.e.
/// lowercased, accent-folded, punctuation turned into spaces.
/// Only phrases whose target is a member of an `ALIAS_GROUPS` group are
/// listed: anything else would glue two words together and then match
/// nothing, which is worse than leaving them split.
const PHRASES: &[(&str, &str)] = &[
    ("united states of america", "unitedstates"),
    ("united states", "unitedstates"),
    ("etats unis", "unitedstates"),
    ("united kingdom", "unitedkingdom"),
    ("royaume uni", "unitedkingdom"),
    ("great britain", "greatbritain"),
    ("south africa", "southafrica"),
    ("afrique du sud", "southafrica"),
    ("saudi arabia", "saudiarabia"),
    ("arabie saoudite", "saudiarabia"),
    ("united arab emirates", "uae"),
    ("south korea", "korea"),
    ("coree du sud", "korea"),
    ("czech republic", "czech"),
    ("republique tcheque", "czech"),
];

/// One-way concept fallbacks: a query term that matches nothing may still be
/// satisfied, weakly, by another concept.
///
/// `beIN Connect` is beIN's sports streaming service, so when the provider
/// has no literal `CONNECT` channel the `SPORTS` feed is the right answer.
/// The fallback is deliberately one-way and weaker than an exact hit: a real
/// `CONNECT` channel still scores 1.0 and ranks first, and a `beIN SPORTS`
/// query never resolves to a `CONNECT` channel.
const CONCEPT_FALLBACKS: &[(&str, &str, f32)] = &[("connect", "sports", 0.7)];

/// Bonus added when the query names a country that the channel's provider
/// tag also names. Country is a *ranking* signal, never a filter: a channel
/// without the tag (or with a different one) is still returned whenever its
/// words match, it just ranks below the correctly tagged feed.
const COUNTRY_BONUS: f32 = 0.1;

/// Channel numbers written as words. Providers name feeds in French and
/// English, diffusers in the other language: LiveOnSat says `RTS 2` where
/// the provider says `RTS Deux`, and `AL Kass 1` where it says `AL KASS ONE`.
/// Merged into the alias table - a lookup miss keeps the token as-is.
const NUMBER_WORDS: &[(&str, &str)] = &[
    ("un", "1"),
    ("une", "1"),
    ("one", "1"),
    ("deux", "2"),
    ("two", "2"),
    ("trois", "3"),
    ("three", "3"),
    ("quatre", "4"),
    ("four", "4"),
    ("cinq", "5"),
    ("five", "5"),
    ("six", "6"),
    ("sept", "7"),
    ("seven", "7"),
    ("huit", "8"),
    ("eight", "8"),
    ("neuf", "9"),
    ("nine", "9"),
    ("dix", "10"),
    ("ten", "10"),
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
    &["es", "spain", "spanish", "espanol", "espana", "castellano"],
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
        "unitedkingdom",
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
    &["be", "belgium", "belgian", "belgique", "belgie", "belgien"],
    &[
        "ch",
        "switzerland",
        "swiss",
        "suisse",
        "svizzera",
        "schweiz",
    ],
    &["at", "austria", "austrian"],
    &["cz", "czech", "czechia"],
    &["ro", "romania", "romanian"],
    &["hu", "hungary", "hungarian"],
    &["bg", "bulgaria", "bulgarian"],
    &["ua", "ukraine", "ukrainian"],
    &["il", "israel", "israeli"],
    &["sa", "saudi", "saudiarabia", "ksa"],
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
    /// Country read from the provider's leading `|XX|` tag, empty when the
    /// channel has none. Only this tag is authoritative enough to hard-reject
    /// the MENA/FR pair; a channel without it is never excluded on country.
    tag_countries: HashSet<String>,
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
    // Strip accents: NFD splits `é` into `e` + combining acute. The mark must
    // be dropped, not turned into a space, or `España` becomes `espan a`
    // (`n` + mark + `a`) and never matches the `espana` alias.
    let folded: String = text.nfd().collect();
    let mut out = String::with_capacity(folded.len());
    for ch in folded.chars() {
        if is_combining_mark(ch) {
            continue;
        }
        if ch.is_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(' ');
        }
    }
    let flat = out.split_whitespace().collect::<Vec<_>>().join(" ");
    // Glue multi-word country names back together: the alias table stores
    // `unitedstates` as one word, which would otherwise never be reached
    // because tokenization splits the phrase in two.
    replace_phrases(&flat, PHRASES)
}

/// Replace whole-word `phrase` occurrences with `target`, repeatedly.
/// Boundaries are checked on spaces so `united states` never rewrites
/// `united statesman`, and `target` may contain spaces.
fn replace_phrases(text: &str, phrases: &[(&str, &str)]) -> String {
    let mut joined = text.to_string();
    for (phrase, target) in phrases {
        let mut from = 0;
        while let Some(pos) = joined[from..].find(phrase) {
            let start = from + pos;
            let end = start + phrase.len();
            let before_ok = start == 0 || joined.as_bytes()[start - 1] == b' ';
            let after_ok = end == joined.len() || joined.as_bytes()[end] == b' ';
            if before_ok && after_ok {
                joined.replace_range(start..end, target);
                from = start + target.len();
            } else {
                from = end;
            }
        }
    }
    joined
}

/// token -> alias-group canonical, built once from `ALIAS_GROUPS`.
///
/// `NUMBER_WORDS` is folded in on top: `deux` -> `2` keeps the token's own
/// identity (it is not a country), so a lookup miss just returns the token
/// unchanged and number words never mask a real country code.
///
/// The table is immutable and small but read on every query and every index
/// build, so build it once for the process instead of per call.
static ALIASES: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    let mut map = HashMap::new();
    for group in ALIAS_GROUPS {
        let canonical = group[0];
        for variant in group.iter() {
            map.insert(*variant, canonical);
        }
    }
    for (word, digit) in NUMBER_WORDS {
        map.insert(*word, *digit);
    }
    map
});

/// Read the provider's leading country tag, if the name has one.
///
/// Provider names look like `|CH| RTS Deux FHD`. The tag is the only place
/// the country survives normalization: `ch` is a noise word ("channel") and
/// is dropped from the rest of the name, so Switzerland would otherwise
/// never be recognised for `RTS Deux`.
fn provider_country(name: &str) -> Option<&str> {
    let rest = name.trim_start().strip_prefix('|')?;
    let end = rest.find('|')?;
    let tag = &rest[..end];
    // Plausible tag: short, alphanumeric, contains a letter, no spaces.
    if tag.is_empty()
        || tag.len() > 5
        || tag.contains(' ')
        || !tag.chars().any(|c| c.is_ascii_alphabetic())
        || !tag.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return None;
    }
    Some(tag)
}

/// Collapse a token through the alias table (identity when absent).
fn canonical(token: &str) -> String {
    ALIASES
        .get(token)
        .map(|c| (*c).to_string())
        .unwrap_or_else(|| token.to_string())
}

/// Is `concept` a country alias-group canonical? Used both to collect a
/// name's countries and to validate the provider's `|XX|` tag, so the two
/// paths can never disagree about what counts as a country.
fn is_country(concept: &str) -> bool {
    ALIASES.get(concept).is_some_and(|canon| *canon == concept)
}

/// Non-noise `(concept, raw token)` pairs of a normalized name, deduplicated
/// by concept so `FRANCE FR` does not double-count.
///
/// The query side and the index side must see a name the same way; keeping
/// one tokenizer means they cannot drift apart.
fn tokenize(normalized: &str) -> Vec<(String, String)> {
    let mut seen = HashSet::new();
    let mut terms = Vec::new();
    for token in normalized.split_whitespace() {
        if NOISE_TOKENS.contains(&token) {
            continue;
        }
        let concept = canonical(token);
        if seen.insert(concept.clone()) {
            terms.push((concept, token.to_string()));
        }
    }
    terms
}

/// Country concepts of a canonical token set (empty when none applies).
fn countries_of(concepts: &HashSet<String>) -> HashSet<String> {
    concepts
        .iter()
        .filter(|concept| is_country(concept))
        .cloned()
        .collect()
}

/// The one country pair that is a hard conflict rather than a ranking signal:
/// MENA/Arabic (`ar`) and French (`fr`) are different-language feeds of the
/// same brand, so a MENA query must never fall through to the FR feed (or the
/// other way round). Every other country difference only affects ranking.
///
/// A query that names *both* (`beIN Sports MENA French`) is not a pure
/// mismatch: it is the Arabic feed with French commentary, so the word score
/// decides instead of a hard reject.
fn is_mena_fr_conflict(query: &HashSet<String>, entry: &HashSet<String>) -> bool {
    let query_mena = query.contains("ar") && !query.contains("fr");
    let query_fr = query.contains("fr") && !query.contains("ar");
    (query_mena && entry.contains("fr")) || (query_fr && entry.contains("ar"))
}

impl Query {
    fn parse(name: &str) -> Query {
        let whole = normalize(name);
        let terms = tokenize(&whole);
        let concepts: HashSet<String> = terms.iter().map(|(concept, _)| concept.clone()).collect();
        let countries = countries_of(&concepts);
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
        let mut entries = Vec::with_capacity(streams.len());
        let mut postings: HashMap<String, Vec<usize>> = HashMap::new();

        for stream in streams {
            // The provider inserts `------▼|FR|-SPORTS-|FR|▼------` category
            // dividers into the live list; they are not playable channels and
            // must never be proposed as a match.
            if stream.name.contains('▼') {
                continue;
            }
            let normalized = normalize(&stream.name);
            let terms = tokenize(&normalized);
            let mut tokens = Vec::with_capacity(terms.len());
            let mut concepts = HashSet::with_capacity(terms.len());
            for (concept, token) in terms {
                concepts.insert(concept);
                tokens.push(token);
            }
            // The `|CH|`-style country tag survives as a concept even though
            // its letters are a noise word mid-name: without it a Swiss feed
            // such as `|CH| RTS Deux` carries no country at all.
            let mut tag_countries = HashSet::new();
            if let Some(tag) = provider_country(&stream.name) {
                let concept = canonical(&tag.to_lowercase());
                if is_country(&concept) {
                    tag_countries.insert(concept.clone());
                }
                concepts.insert(concept);
            }
            if concepts.is_empty() {
                // Nothing to match on (e.g. a name made only of quality
                // words); skip instead of letting it match everything.
                continue;
            }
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
                tag_countries,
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
        let query = Query::parse(name);
        if query.is_empty() {
            return Vec::new();
        }

        let mut scored: Vec<(Quality, ChannelMatch)> = Vec::new();
        for position in self.candidates(&query) {
            let entry = &self.entries[position];
            if let Some(score) = self.score(entry, &query) {
                scored.push((
                    entry.quality,
                    ChannelMatch {
                        stream_id: entry.stream_id,
                        name: entry.name.clone(),
                        stream_icon: entry.stream_icon.clone(),
                        score,
                        quality: entry.quality.label().to_string(),
                    },
                ));
            }
        }

        // Confidence first, then quality: equal matches surface the FHD
        // feed (requirement: always prefer FHD when several choices exist).
        scored.sort_by(|(a_quality, a), (b_quality, b)| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b_quality.cmp(a_quality))
                .then_with(|| natural_cmp(&a.name, &b.name))
        });
        scored.truncate(MAX_MATCHES);
        scored.into_iter().map(|(_, matched)| matched).collect()
    }

    fn score(&self, entry: &Entry, query: &Query) -> Option<f32> {
        // Country is a ranking signal, not a filter. The one exception is the
        // MENA/Arabic vs French pair: those are different-language feeds of the
        // same brand, and a MENA query must never fall through to the FR feed
        // (or the other way round). Only a channel's own `|XX|` tag is trusted
        // for that: a channel without a tag is never excluded here, so its
        // word matches can still surface it.
        if is_mena_fr_conflict(&query.countries, &entry.tag_countries) {
            return None;
        }

        let mut total = 0.0f32;
        let mut matched = 0.0f32;
        // Best strength of a *non-country* term. A query like `Thmanyah KSA`
        // must not let `KSA SPORTS` in on the country word alone: the brand
        // (`thmanyah`) is what identifies the channel.
        let mut best_brand = 0.0f32;
        for (concept, token) in &query.terms {
            let strength = self.term_strength(entry, concept, token);
            total += 1.0;
            matched += strength;
            if !query.countries.contains(concept) {
                best_brand = best_brand.max(strength);
            }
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

        // The provider tag helps find the right feed: a matching tag lifts the
        // score, a different one leaves the word score untouched (never a
        // penalty, so a tagless or differently-tagged channel still returns
        // when its words match).
        if !query.countries.is_empty()
            && !entry.tag_countries.is_empty()
            && !query.countries.is_disjoint(&entry.tag_countries)
        {
            score = (score + COUNTRY_BONUS).min(1.0);
        }

        // At least one solid brand term must have matched, otherwise a country
        // word alone would qualify every channel carrying that country.
        if best_brand < 0.4 {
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
        for (from, to, strength) in CONCEPT_FALLBACKS {
            if concept == *from && entry.concepts.contains(*to) {
                best = best.max(*strength);
            }
        }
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

/// Compare names treating digit runs as numbers, so `PRIME VIDEO 2` sorts
/// before `PRIME VIDEO 10` when confidence and quality tie.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ac), Some(bc)) => {
                if ac.is_ascii_digit() && bc.is_ascii_digit() {
                    let an = take_number(&mut ai);
                    let bn = take_number(&mut bi);
                    match an.cmp(&bn) {
                        std::cmp::Ordering::Equal => {}
                        other => return other,
                    }
                } else {
                    ai.next();
                    bi.next();
                    match ac.cmp(&bc) {
                        std::cmp::Ordering::Equal => {}
                        other => return other,
                    }
                }
            }
        }
    }
}

fn take_number(iter: &mut std::iter::Peekable<std::str::Chars<'_>>) -> u64 {
    let mut value: u64 = 0;
    while let Some(digit) = iter.peek().and_then(|c| c.to_digit(10)) {
        value = value.saturating_mul(10).saturating_add(digit as u64);
        iter.next();
    }
    value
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
) -> crate::Result<u64> {
    let key = fingerprint(&streams);
    let mut guard = cache.0.lock()?;
    if guard.as_ref().map(|(k, _)| *k) != Some(key) {
        *guard = Some((key, ChannelIndex::build(&streams)));
    }
    Ok(key)
}

/// Match every diffuser name against the indexed channel list.
///
/// Errors when the index is not warm yet so the UI can load the streams
/// and call `set_matcher_streams` before retrying.
#[tauri::command]
pub fn match_fixture_channels(
    cache: State<'_, MatcherCache>,
    names: Vec<String>,
) -> crate::Result<Vec<Vec<ChannelMatch>>> {
    let guard = cache.0.lock()?;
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
        // The provider tag is authoritative for the one hard country split:
        // a French diffuser must not resolve to an Arabic-only feed.
        let arabic = index(&["|AR| beIN SPORTS 1 FHD"]);
        assert!(arabic.query("beIN SPORTS 1 FR").is_empty());
        // ...and MENA means the AR feed, not FR.
        let mena = index(&["|AR| beIN SPORTS 1 FHD", "|FR| beIN SPORTS 1 FHD"]);
        let hits = mena.query("beIN SPORTS 1 MENA");
        assert_eq!(names(&hits), vec!["|AR| beIN SPORTS 1 FHD"]);
    }

    #[test]
    fn rts_2_suisse_resolves_to_the_swiss_feed() {
        // Real strings: LiveOnSat says `RTS 2 Suisse`, the provider says
        // `|CH| RTS Deux`, and a Canal+ Afrique `RTS 2` also exists - the
        // French number word and the `|CH|` tag are both needed to win.
        let idx = index(&["|C+AF| RTS 2", "|CH| RTS Deux FHD", "|CH| RTS Un FHD"]);
        let hits = idx.query("RTS 2 Suisse HD");
        assert_eq!(hits[0].name, "|CH| RTS Deux FHD");
    }

    #[test]
    fn belgium_and_switzerland_endonyms_collapse() {
        let idx = index(&["|BE| PLAY SPORT 1 FHD", "|FR| CANAL+ SPORT 1 FHD"]);
        assert_eq!(
            idx.query("Play Sports 1 Belgique")[0].name,
            "|BE| PLAY SPORT 1 FHD"
        );
        assert_eq!(
            idx.query("Play Sports 1 Belgium")[0].name,
            "|BE| PLAY SPORT 1 FHD"
        );

        let ch = index(&["|CH| SRF 1 FHD", "|FR| TF1 FHD"]);
        assert_eq!(ch.query("SRF 1 Suisse")[0].name, "|CH| SRF 1 FHD");
    }

    #[test]
    fn multi_word_country_names_are_reachable() {
        // "United States" tokenizes in two; the joined alias must still be
        // reachable, otherwise `us`/`usa` never line up with the full name.
        let idx = index(&["|US| USA NETWORK HD", "|UK| SKY SPORTS 1 FHD"]);
        assert_eq!(
            idx.query("USA Network United States")[0].name,
            "|US| USA NETWORK HD"
        );
        let fr = index(&["|FR| TF1 FHD"]);
        // A different country tag must not hide a word match: the FR feed is
        // still returned, just without the country bonus.
        assert!(!fr.query("TF1 Etats Unis").is_empty());
    }

    #[test]
    fn accented_country_names_fold_without_splitting_the_word() {
        // `España` decomposes to `n` + combining tilde + `a`. The mark must be
        // dropped, not replaced by a space, otherwise the word becomes
        // `espan a` and the `espana` alias is unreachable.
        let idx = index(&["|ES| DAZN 1 FHD", "|FR| DAZN 1 FHD"]);
        assert_eq!(idx.query("DAZN España")[0].name, "|ES| DAZN 1 FHD");
        assert_eq!(idx.query("DAZN Espana")[0].name, "|ES| DAZN 1 FHD");
    }

    #[test]
    fn tagless_channels_are_never_excluded_by_country() {
        // No `|XX|` tag: the words match, so the channel must be returned even
        // though the query names a country it does not carry.
        let idx = index(&["BEIN SPORTS 1 FHD", "BEIN CONNECT 1 FHD"]);
        assert_eq!(idx.query("beIN SPORTS 1 MENA")[0].name, "BEIN SPORTS 1 FHD");
        let connect = index(&["BEIN CONNECT 1 FHD"]);
        assert_eq!(
            connect.query("beIN Connect MENA HD")[0].name,
            "BEIN CONNECT 1 FHD"
        );
    }

    #[test]
    fn mena_french_query_keeps_the_arabic_french_feed() {
        // A query naming both MENA and French is the Arabic feed with French
        // commentary, not a pure country conflict.
        let idx = index(&["|AR| BEIN SPORTS EN FRANCAIS FHD", "|FR| BEIN SPORTS 1 FHD"]);
        let hits = idx.query("beIN Sports MENA French 1 HD");
        assert_eq!(hits[0].name, "|AR| BEIN SPORTS EN FRANCAIS FHD");
    }

    #[test]
    fn provider_separator_rows_are_not_proposed() {
        // The provider inserts category dividers into the live list; they are
        // not channels and must never win a match.
        let idx = index(&[
            "------▼|BEIN|-BEIN.SPORTS-FR-AR|BEIN|▼------",
            "|AR| BEIN SPORTS 1 FHD",
        ]);
        let hits = idx.query("beIN Sports MENA 1 HD");
        assert_eq!(hits[0].name, "|AR| BEIN SPORTS 1 FHD");
        assert!(!names(&hits).iter().any(|name| name.contains('▼')));
    }

    #[test]
    fn fhd_wins_over_hd_on_equal_confidence() {
        let idx = index(&["DAZN 1 HD", "DAZN 1 FHD", "DAZN 1 SD"]);
        let hits = idx.query("DAZN 1");
        // At most two proposals: FHD first, then the next best tier.
        assert_eq!(hits.len(), 2);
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
    fn tokenizer_deduplicates_by_concept_and_keeps_raw_token() {
        // `FRANCE FR` is one concept; the first spelling is kept for the
        // positional rules, and the second does not double-count.
        assert_eq!(
            tokenize(&normalize("FRANCE FR")),
            vec![("fr".to_string(), "france".to_string())]
        );
        // Number words collapse to the digit but keep the raw spelling.
        assert_eq!(
            tokenize(&normalize("RTS Deux")),
            vec![
                ("rts".to_string(), "rts".to_string()),
                ("2".to_string(), "deux".to_string()),
            ]
        );
    }

    #[test]
    fn quality_order_is_fhd_above_uhd() {
        assert!(Quality::Fhd > Quality::Uhd);
        assert_eq!(Quality::from_name("bein 1 fhd"), Quality::Fhd);
        assert_eq!(Quality::from_name("bein 1 4k"), Quality::Uhd);
        assert_eq!(Quality::from_name("bein 1"), Quality::Unknown);
    }

    #[test]
    fn bein_connect_prefers_a_literal_connect_channel() {
        // LiveOnSat lists `beIN Connect MENA`; when the provider really has
        // CONNECT feeds they must win over the sibling SPORTS/DRAMA channels.
        let idx = index(&[
            "|AR| BEIN CONNECT 1 FHD",
            "|AR| BEIN SPORTS 1 FHD",
            "|AR| BEIN DRAMA 1 FHD",
        ]);
        let hits = idx.query("beIN Connect MENA HD");
        assert_eq!(hits[0].name, "|AR| BEIN CONNECT 1 FHD");
        assert!(!names(&hits).contains(&"|AR| BEIN DRAMA 1 FHD"));
    }

    #[test]
    fn bein_connect_falls_back_to_sports_without_a_connect_feed() {
        // With no literal CONNECT channel, the sports feeds are the right
        // answer - never the drama channel.
        let idx = index(&[
            "|AR| BEIN SPORTS 1 FHD",
            "|AR| BEIN SPORTS 2 FHD",
            "|AR| BEIN DRAMA 1 FHD",
        ]);
        let hits = idx.query("beIN Connect MENA HD");
        assert_eq!(hits[0].name, "|AR| BEIN SPORTS 1 FHD");
        assert!(!names(&hits).contains(&"|AR| BEIN DRAMA 1 FHD"));
        // The fallback is one-way: a sports query still prefers the sports
        // feed when both kinds exist.
        let both = index(&["|AR| BEIN CONNECT 1 FHD", "|AR| BEIN SPORTS 1 FHD"]);
        assert_eq!(
            both.query("beIN SPORTS 1 MENA")[0].name,
            "|AR| BEIN SPORTS 1 FHD"
        );
    }

    #[test]
    fn prime_video_usa_matches_fr_tagged_feeds() {
        // The provider tags its NBA Prime Video feeds `|FR|`; the broadcast
        // country in `Prime Video USA` must not hide them.
        let idx = index(&[
            "|FR| NBA PRIME VIDEO 1 FHD (LIVE UNIQUEMENT)",
            "|FR| CNEWS PRIME HD",
        ]);
        let hits = idx.query("Prime Video USA [$]");
        assert_eq!(hits[0].name, "|FR| NBA PRIME VIDEO 1 FHD (LIVE UNIQUEMENT)");
    }

    #[test]
    fn numbered_feeds_sort_naturally() {
        // `2` must come before `10` when confidence and quality tie.
        assert_eq!(
            natural_cmp("NBA PRIME VIDEO 2 FHD", "NBA PRIME VIDEO 10 FHD"),
            std::cmp::Ordering::Less
        );
        assert_eq!(natural_cmp("BEIN 1", "BEIN 1"), std::cmp::Ordering::Equal);
    }

    #[test]
    fn thmanyah_ksa_prefers_the_thmanyah_feed_over_ksa_sports() {
        // `Thmanyah KSA [app]` is the Saudi Thmanyah app. The country word
        // `KSA` must not let `KSA SPORTS` in on its own: the brand token wins.
        let idx = index(&[
            "|AR| THMANYAH 1 FHD",
            "|AR| THMANYAH 2 FHD",
            "|AR| KSA SPORTS 1 FHD",
            "|AR| KSA SPORTS 2 FHD",
        ]);
        let hits = idx.query("Thmanyah KSA [app]");
        assert_eq!(hits[0].name, "|AR| THMANYAH 1 FHD");
        assert_eq!(hits[1].name, "|AR| THMANYAH 2 FHD");
    }
}

/// Offline quality gate: run every LiveOnSat diffuser of a day against the
/// provider's real channel list and report the ones with no proposal.
///
/// ```sh
/// IPTV_STREAMS=/path/live_streams.json IPTV_DIFFUSERS=/path/diffusers.json \
///   cargo test --release eval_diffusers -- --ignored --nocapture
/// ```
/// Both files are plain JSON arrays of `{"name": ...}` / `"name"` strings.
#[cfg(test)]
mod eval {
    use super::*;
    use crate::api_types::Stream;

    fn load(path: &str) -> String {
        std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path}: {e}"))
    }

    #[test]
    #[ignore = "offline quality gate; set IPTV_STREAMS and IPTV_DIFFUSERS"]
    fn eval_diffusers() {
        let streams_path = std::env::var("IPTV_STREAMS").expect("IPTV_STREAMS");
        let diffusers_path = std::env::var("IPTV_DIFFUSERS").expect("IPTV_DIFFUSERS");

        let streams: Vec<Stream> = serde_json::from_str(&load(&streams_path)).unwrap();
        let diffusers: Vec<String> = serde_json::from_str(&load(&diffusers_path)).unwrap();

        let idx = ChannelIndex::build(&streams);
        let top1 = std::env::var("IPTV_TOP1").is_ok();
        let (mut hit, mut miss) = (0usize, 0usize);
        for name in &diffusers {
            let hits = idx.query(name);
            if top1 {
                match hits.first() {
                    Some(h) => println!("TOP1 {name}\t{}\t{:.3}", h.name, h.score),
                    None => println!("TOP1 {name}\t-\t0.000"),
                }
                continue;
            }
            if hits.is_empty() {
                miss += 1;
                println!("MISS {name}");
            } else {
                hit += 1;
                if let Ok(filter) = std::env::var("IPTV_SHOW") {
                    if name.to_lowercase().contains(&filter.to_lowercase()) {
                        println!("HIT {name}");
                        for h in &hits {
                            println!("      {:>5.3} {} [{}]", h.score, h.name, h.quality);
                        }
                    }
                }
            }
        }
        if top1 {
            return;
        }
        println!(
            "\n{hit} matched, {miss} missed of {} (index: {} entries)",
            diffusers.len(),
            idx.entries.len()
        );
        assert_eq!(miss, 0, "{miss} diffusers found no stream");
    }
}
