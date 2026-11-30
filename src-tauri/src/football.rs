//! Today's football fixtures, scraped from LiveOnSat (liveonsat.com/2day.php).
//!
//! LiveOnSat publishes the day's fixtures - kick-off time, league and both
//! team names - but offers no API, so we parse its HTML instead. The page
//! repeats one strict block per match:
//!
//! ```text
//! <span class = comp_head>LEAGUE</span>
//! <div class = fLeft style="width:270px;...">HOME v AWAY</div>
//! <div class="fLeft_time_live dynamic-time" data-timestamp="1796036400">
//! ```
//!
//! Parsing therefore uses plain string searches rather than pulling in an
//! HTML-parser dependency. If the site ever changes its markup the parser
//! returns an explicit error instead of a silently empty list.

use serde::Serialize;

/// The site's "today" page: every fixture on the current calendar day.
const SCHEDULE_URL: &str = "https://liveonsat.com/2day.php";

/// One fixture. Deliberately minimal: league, both team names and the
/// absolute kick-off instant. The UI renders names only, without logos.
#[derive(Serialize, Clone, Debug)]
pub struct FootballFixture {
    pub competition: String,
    pub home: String,
    pub away: String,
    /// Kick-off as Unix seconds (UTC) so the UI can show it in local time.
    pub timestamp: i64,
}

/// Whole-day payload handed to the UI.
#[derive(Serialize, Clone, Debug)]
pub struct FootballSchedule {
    pub fixtures: Vec<FootballFixture>,
    /// The site's own "last updated" stamp, e.g. "Mon 30/11/2026 8:13 PM (GMT +01:00)".
    pub source_updated: String,
}

/// Fetch and parse today's fixtures.
pub async fn fetch_schedule() -> Result<FootballSchedule, String> {
    let html = fetch_html(SCHEDULE_URL).await?;
    parse_schedule(&html)
}

/// GET the page with browser-like headers, retrying transient failures.
async fn fetch_html(url: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .user_agent(crate::BROWSER_UA)
        .timeout(std::time::Duration::from_secs(30))
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))?;

    let mut last_error = format!("Request to {} failed", url);
    const MAX_ATTEMPTS: u32 = 3;

    for attempt in 0..MAX_ATTEMPTS {
        if attempt > 0 {
            // The site sits behind a CDN that occasionally 502s; back off briefly.
            tokio::time::sleep(std::time::Duration::from_millis(750 * attempt as u64)).await;
        }

        let resp = match client
            .get(url)
            .header(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header("Accept-Language", "en-US,en;q=0.9")
            .send()
            .await
        {
            Ok(resp) => resp,
            Err(e) => {
                last_error = format!("Network error while fetching today's fixtures: {}", e);
                continue;
            }
        };

        let status = resp.status();
        if status.is_success() {
            let text = resp
                .text()
                .await
                .map_err(|e| format!("Failed to read LiveOnSat response: {}", e))?;
            if text.trim().is_empty() {
                last_error = "LiveOnSat returned an empty page".to_string();
                continue;
            }
            return Ok(text);
        }

        last_error = format!("LiveOnSat returned HTTP {}", status);
        if matches!(status.as_u16(), 429 | 502 | 503 | 504) {
            continue;
        }
        return Err(last_error);
    }

    Err(last_error)
}

/// Slice `h[from..]` starting after `marker`, then past the next `>`,
/// up to the first closing tag. Returns the inner text and the index after it.
/// Terminating at the first `</` (rather than a specific tag) keeps this safe
/// whether the site wraps the header in a `<span>` or a `<div>`.
fn text_after(h: &str, from: usize, marker: &str) -> Option<(String, usize)> {
    let marker_at = h.get(from..)?.find(marker)? + from + marker.len();
    let open_end = h.get(marker_at..)?.find('>')? + marker_at + 1;
    let close_at = open_end + h.get(open_end..)?.find("</")?;
    Some((h[open_end..close_at].to_string(), close_at))
}

/// First `n` characters of `s`, never splitting a UTF-8 sequence.
fn first_chars(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

/// Collapse the whitespace the page's indentation introduces.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Decode the HTML entities that can appear in league and team names.
fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }

    let named = input
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&rsquo;", "’")
        .replace("&lsquo;", "‘")
        .replace("&rdquo;", "”")
        .replace("&ldquo;", "“")
        .replace("&ndash;", "–")
        .replace("&mdash;", "—")
        .replace("&middot;", "·")
        .replace("&hellip;", "…")
        .replace("&pound;", "£")
        .replace("&euro;", "€")
        .replace("&deg;", "°")
        .replace("&plusmn;", "±")
        .replace("&times;", "×")
        .replace("&divide;", "÷")
        .replace("&copy;", "©")
        .replace("&reg;", "®")
        .replace("&trade;", "™")
        // Latin-1 accents used in league and team names.
        .replace("&aacute;", "á")
        .replace("&Aacute;", "Á")
        .replace("&agrave;", "à")
        .replace("&Agrave;", "À")
        .replace("&acirc;", "â")
        .replace("&Acirc;", "Â")
        .replace("&atilde;", "ã")
        .replace("&Atilde;", "Ã")
        .replace("&auml;", "ä")
        .replace("&Auml;", "Ä")
        .replace("&aring;", "å")
        .replace("&Aring;", "Å")
        .replace("&eacute;", "é")
        .replace("&Eacute;", "É")
        .replace("&egrave;", "è")
        .replace("&Egrave;", "È")
        .replace("&ecirc;", "ê")
        .replace("&Ecirc;", "Ê")
        .replace("&euml;", "ë")
        .replace("&Euml;", "Ë")
        .replace("&iacute;", "í")
        .replace("&Iacute;", "Í")
        .replace("&igrave;", "ì")
        .replace("&Igrave;", "Ì")
        .replace("&icirc;", "î")
        .replace("&Icirc;", "Î")
        .replace("&iuml;", "ï")
        .replace("&Iuml;", "Ï")
        .replace("&ntilde;", "ñ")
        .replace("&Ntilde;", "Ñ")
        .replace("&oacute;", "ó")
        .replace("&Oacute;", "Ó")
        .replace("&ograve;", "ò")
        .replace("&Ograve;", "Ò")
        .replace("&ocirc;", "ô")
        .replace("&Ocirc;", "Ô")
        .replace("&otilde;", "õ")
        .replace("&Otilde;", "Õ")
        .replace("&ouml;", "ö")
        .replace("&Ouml;", "Ö")
        .replace("&uacute;", "ú")
        .replace("&Uacute;", "Ú")
        .replace("&ugrave;", "ù")
        .replace("&Ugrave;", "Ù")
        .replace("&ucirc;", "û")
        .replace("&Ucirc;", "Û")
        .replace("&uuml;", "ü")
        .replace("&Uuml;", "Ü")
        .replace("&yacute;", "ý")
        .replace("&Yacute;", "Ý")
        .replace("&yuml;", "ÿ")
        .replace("&szlig;", "ß")
        .replace("&ccedil;", "ç")
        .replace("&Ccedil;", "Ç")
        .replace("&aelig;", "æ")
        .replace("&AElig;", "Æ")
        .replace("&oslash;", "ø")
        .replace("&Oslash;", "Ø")
        // Decoded last so "&amp;aacute;" yields "&aacute;" rather than "á".
        .replace("&amp;", "&");

    decode_numeric_refs(&named)
}

/// Decode `&#123;` and `&#x7F;` numeric character references.
fn decode_numeric_refs(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;

    while i < chars.len() {
        if chars[i] == '&' && i + 2 < chars.len() && chars[i + 1] == '#' {
            let hex = chars[i + 2] == 'x' || chars[i + 2] == 'X';
            let start = if hex { i + 3 } else { i + 2 };
            let mut j = start;
            while j < chars.len()
                && (if hex {
                    chars[j].is_ascii_hexdigit()
                } else {
                    chars[j].is_ascii_digit()
                })
            {
                j += 1;
            }
            if j > start && j < chars.len() && chars[j] == ';' {
                let digits: String = chars[start..j].iter().collect();
                let code = if hex {
                    u32::from_str_radix(&digits, 16).ok()
                } else {
                    digits.parse::<u32>().ok()
                };
                if let Some(ch) = code.and_then(char::from_u32) {
                    out.push(ch);
                    i = j + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }

    out
}

/// Extract the fixture name out of a block: the fixed-width team div
/// (`<div class = fLeft style="width:270px;...">HOME v AWAY</div>`).
fn fixture_text(block: &str) -> Option<&str> {
    let width = block.find("width:270px")?;
    // The style attribute is double quoted; skip to its closing quote first so
    // any later attribute cannot be mistaken for the end of the value.
    let quote = block[width..].find('"')? + width;
    let open_end = block[quote..].find('>')? + quote + 1;
    let close_at = block[open_end..].find("</div>")? + open_end;
    Some(&block[open_end..close_at])
}

/// Read the absolute kick-off out of `data-timestamp="..."`, defaulting to 0.
fn kick_off(block: &str) -> i64 {
    let Some(marker) = block.find("data-timestamp") else {
        return 0;
    };
    let Some(eq) = block[marker..].find('=').map(|e| marker + e + 1) else {
        return 0;
    };
    let rest = block[eq..].trim_start();
    let rest = rest.trim_start_matches(['\'', '"']);
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().unwrap_or(0)
}

/// Parse the whole page into today's fixtures.
pub fn parse_schedule(html: &str) -> Result<FootballSchedule, String> {
    let mut marks: Vec<usize> = Vec::new();
    let mut cursor = 0usize;
    while let Some(found) = html[cursor..].find("comp_head") {
        let at = cursor + found;
        marks.push(at);
        cursor = at + "comp_head".len();
    }

    let mut fixtures: Vec<FootballFixture> = Vec::new();

    for (index, &start) in marks.iter().enumerate() {
        // Each block runs until the next competition header.
        let end = marks.get(index + 1).copied().unwrap_or(html.len());
        let block = &html[start..end];

        let competition = match text_after(block, 0, "comp_head") {
            Some((raw, _)) => normalize_ws(&decode_entities(raw.trim())),
            None => continue,
        };

        let Some(name) = fixture_text(block) else {
            continue;
        };
        // LiveOnSat always writes "Home v Away".
        let Some((home, away)) = name.split_once(" v ") else {
            continue;
        };

        let home = normalize_ws(&decode_entities(home.trim()));
        let away = normalize_ws(&decode_entities(away.trim()));
        if home.is_empty() || away.is_empty() {
            continue;
        }

        fixtures.push(FootballFixture {
            competition,
            home,
            away,
            timestamp: kick_off(block),
        });
    }

    // A changed layout would otherwise surface as a confusing empty list.
    if fixtures.is_empty() {
        return Err(
            "No fixtures found on LiveOnSat - the page layout may have changed.".to_string(),
        );
    }

    // Kick-off order; stable so matches inside the same minute keep their
    // page order (LiveOnSat groups them by competition).
    fixtures.sort_by_key(|f| f.timestamp);

    let source_updated = html
        .find("Website Last updated on")
        .map(|at| {
            let rest = &html[at + "Website Last updated on".len()..];
            let raw = match rest.find("</font>") {
                Some(end) => &rest[..end],
                None => first_chars(rest, 80),
            };
            normalize_ws(&decode_entities(raw))
        })
        .unwrap_or_default();

    Ok(FootballSchedule {
        fixtures,
        source_updated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A verbatim slice of the LiveOnSat page: one fixture block, including
    /// the indentation, comments and quoted attributes the parser must cope with.
    const BLOCK: &str = r##"<!-- around all of channel types ENDS 2-->
              <span class = comp_head>Italian Serie A - Week 13</span>
       <div class = blockfix >                <!-- block 1-->
    <div class=fix>
          <div class=fix_text>
              <div class = imgCenter><span><img src="../img/team/italy.gif"></span></div>
              <div class = fLeft style="width:270px;text-align:center;background-color:#ffd379;color:#800000;font-size:10pt;font-family:Tahoma, Geneva, sans-serif">Cagliari v AC Milan</div>
              <div class = imgCenter><img src="../img/team/italy.gif"></div>
    </div>
        <div class=notes></div>
     </div>
            <div class = fLeft>
     <div>
       <div class=fLeft_icon_live_l>
         <img src="../img/icon/live3.png"/>
       </div>
     <div class="fLeft_time_live dynamic-time" data-timestamp="1796067900">
         ST: 20:45
       </div>
        <div class = fLeft_live>
       <table border="0"><tr><td class=chan_col>&nbsp; <a href="#"  class = chan_live_not_free onclick="return false;" onmouseover="return overlib('<table border=&quot;0&quot; class=&quot;tablePad&quot;> <tr class=fieldRow><td>pos</td></tr>',CAPTION, 'Arena M1 HD');" onmouseout="return nd();">Arena M1 Premium MKD HD </a></td></tr></table>
       </div>
     </div>
   </div>
"##;

    fn full_page() -> String {
        format!(
            "<html><body>{}</body></html>\n<font size=\"1\">Website Last updated on\n\tMon 30/11/2026 8:13 PM (GMT +01:00)</font>",
            BLOCK
        )
    }

    #[test]
    fn parses_competition_fixture_and_kick_off() {
        let schedule = parse_schedule(&full_page()).expect("page should parse");
        assert_eq!(schedule.fixtures.len(), 1);
        let f = &schedule.fixtures[0];
        assert_eq!(f.competition, "Italian Serie A - Week 13");
        assert_eq!(f.home, "Cagliari");
        assert_eq!(f.away, "AC Milan");
        assert_eq!(f.timestamp, 1796067900);
    }

    #[test]
    fn reads_the_source_updated_stamp() {
        let schedule = parse_schedule(&full_page()).expect("page should parse");
        assert_eq!(schedule.source_updated, "Mon 30/11/2026 8:13 PM (GMT +01:00)");
    }

    #[test]
    fn orders_fixtures_by_kick_off() {
        // Two blocks with a later kick-off listed first.
        let later = BLOCK.replace("data-timestamp=\"1796067900\"", "data-timestamp=\"1796075100\"");
        let page = format!("{}<div><span class = comp_head>Polish Ekstraklasa - Week 16</span></div>{later}", BLOCK);
        let schedule = parse_schedule(&page).expect("page should parse");
        assert_eq!(schedule.fixtures.len(), 2);
        let times: Vec<i64> = schedule.fixtures.iter().map(|f| f.timestamp).collect();
        let mut sorted = times.clone();
        sorted.sort_unstable();
        assert_eq!(times, sorted);
        assert_eq!(schedule.fixtures[0].home, "Cagliari");
    }

    #[test]
    fn decodes_html_entities_in_names() {
        let block = BLOCK.replace("Cagliari v AC Milan", "M&aacute;llorca v CF G&oacute;dic");
        let schedule = parse_schedule(&block).expect("page should parse");
        assert_eq!(schedule.fixtures[0].home, "Mállorca");
        assert_eq!(schedule.fixtures[0].away, "CF Gódic");
    }

    #[test]
    fn errors_when_the_layout_changes() {
        let err = parse_schedule("<html><body>nothing here</body></html>").unwrap_err();
        assert!(err.contains("No fixtures found"), "unexpected error: {err}");
    }

    /// Fetches the real page; run manually with:
    /// `cargo test -- --ignored live_page`
    #[tokio::test]
    #[ignore = "requires network access to liveonsat.com"]
    async fn live_page_parses() {
        let html = fetch_html(SCHEDULE_URL).await.expect("fetch should succeed");
        let schedule = parse_schedule(&html).expect("live page should parse");
        assert!(
            schedule.fixtures.len() >= 10,
            "expected a full day of fixtures, got {}",
            schedule.fixtures.len()
        );
        for f in &schedule.fixtures {
            assert!(!f.home.is_empty() && !f.away.is_empty());
            assert!(f.timestamp > 0, "missing kick-off for {} v {}", f.home, f.away);
        }
        println!("parsed {} fixtures, source: {}", schedule.fixtures.len(), schedule.source_updated);
    }
}
