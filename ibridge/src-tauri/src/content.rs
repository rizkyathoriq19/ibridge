use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::sync::Mutex;

const AGENT: &str = "iBridge/0.1.0 (https://github.com/rizkyathoriq19/ibridge)";
static LYRICS_LOCK: Mutex<()> = Mutex::const_new(());
static COVER_LOCK: Mutex<()> = Mutex::const_new(());
static LYRICS_BACKOFF: Mutex<Option<std::time::Instant>> = Mutex::const_new(None);
static COVER_BACKOFF: Mutex<Option<std::time::Instant>> = Mutex::const_new(None);

// Separate connection pools keep a mode change from reusing a socket of another family.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum NetworkMode {
    Auto,
    Ipv4,
    Ipv6,
}

static API_CLIENTS: [std::sync::OnceLock<Client>; 3] = [const { std::sync::OnceLock::new() }; 3];
static IMAGE_CLIENTS: [std::sync::OnceLock<Client>; 3] = [const { std::sync::OnceLock::new() }; 3];

fn network_client(mode: NetworkMode, image: bool) -> Result<Client, String> {
    let index = match mode {
        NetworkMode::Auto => 0,
        NetworkMode::Ipv4 => 1,
        NetworkMode::Ipv6 => 2,
    };
    let slot = if image {
        &IMAGE_CLIENTS[index]
    } else {
        &API_CLIENTS[index]
    };
    if let Some(client) = slot.get() {
        return Ok(client.clone());
    }
    let mut builder = Client::builder()
        .user_agent(AGENT)
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(if image { 25 } else { 30 }))
        .pool_idle_timeout(Duration::from_secs(60))
        .pool_max_idle_per_host(2);
    // Respect system proxy settings. Family selection applies to the local TCP connection.
    builder = match mode {
        NetworkMode::Auto => builder,
        NetworkMode::Ipv4 => {
            builder.local_address(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED))
        }
        NetworkMode::Ipv6 => {
            builder.local_address(std::net::IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED))
        }
    };
    builder = builder.redirect(reqwest::redirect::Policy::none());
    let client = builder
        .build()
        .map_err(|_| "Unable to initialize HTTP client".to_string())?;
    Ok(slot.get_or_init(|| client).clone())
}

fn log_response(response: &reqwest::Response) {
    let family = match response.remote_addr() {
        Some(addr) if addr.is_ipv4() => "IPv4",
        Some(_) => "IPv6",
        None => "unknown",
    };
    eprintln!(
        "[Content][HTTP] {} {} {}",
        response.url().host_str().unwrap_or("unknown"),
        family,
        response.status()
    );
}

fn client(mode: NetworkMode) -> Result<Client, String> {
    network_client(mode, false)
}

fn check_text(value: &str) -> Result<(), String> {
    if value.len() > 1024 {
        return Err("Metadata too long".into());
    }
    Ok(())
}

async fn check_backoff(lock: &Mutex<Option<std::time::Instant>>) -> Result<(), String> {
    if lock
        .lock()
        .await
        .is_some_and(|until| until > std::time::Instant::now())
    {
        return Err("Provider rate limited; try again later".into());
    }
    Ok(())
}

async fn check_response(
    response: reqwest::Response,
    backoff: &Mutex<Option<std::time::Instant>>,
) -> Result<reqwest::Response, String> {
    log_response(&response);
    if response.status() == StatusCode::TOO_MANY_REQUESTS
        || response.status() == StatusCode::SERVICE_UNAVAILABLE
    {
        let seconds = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(60)
            .clamp(1, 86400);
        *backoff.lock().await = Some(std::time::Instant::now() + Duration::from_secs(seconds));
        return Err("Provider rate limited or busy; try again later".into());
    }
    if response.status().is_redirection() {
        return Err("Unexpected provider redirect".into());
    }
    response.error_for_status().map_err(|e| {
        format!(
            "Provider request failed: {}",
            e.status().map(|s| s.to_string()).unwrap_or_default()
        )
    })
}

// Bound both advertised and actual bytes, including chunked HTTP responses.
async fn bounded_json<T: serde::de::DeserializeOwned>(
    mut response: reqwest::Response,
    max: usize,
) -> Result<T, String> {
    let mime = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .unwrap_or("")
        .trim();
    if !mime.eq_ignore_ascii_case("application/json") {
        return Err("Unexpected provider JSON content type".into());
    }
    if response
        .content_length()
        .is_some_and(|length| length > max as u64)
    {
        return Err("Provider JSON response too large".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Unable to read provider JSON".to_string())?
    {
        if chunk.len() > max.saturating_sub(bytes.len()) {
            return Err("Provider JSON response too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| "Invalid provider JSON response".into())
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Lyrics {
    pub instrumental: bool,
    pub plain_lyrics: Option<String>,
    pub synced_lyrics: Option<String>,
}

pub async fn lyrics(
    title: String,
    artist: String,
    album: String,
    duration: f64,
    network_mode: NetworkMode,
) -> Result<Option<Lyrics>, String> {
    for field in [&title, &artist, &album] {
        check_text(field)?;
    }
    if title.trim().is_empty() || artist.trim().is_empty() {
        return Ok(None);
    }
    let _guard = LYRICS_LOCK.lock().await;
    check_backoff(&LYRICS_BACKOFF).await?;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let client = client(network_mode)?;
    let mut query = vec![("track_name", title), ("artist_name", artist)];
    if !album.trim().is_empty() {
        query.push(("album_name", album));
    }
    if duration.is_finite() && (1.0..=3600.0).contains(&duration) {
        query.push(("duration", format!("{:.0}", duration)));
    }
    let response = client
        .get("https://lrclib.net/api/get")
        .query(&query)
        .send()
        .await
        .map_err(|e| request_error("Unable to reach LRCLIB", e))?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let response = check_response(response, &LYRICS_BACKOFF).await?;
    let result = bounded_json::<Lyrics>(response, 512 * 1024).await?;
    Ok(Some(result))
}

#[derive(Deserialize)]
struct ReleaseSearch {
    releases: Vec<Release>,
}
#[derive(Deserialize)]
struct GroupSearch {
    #[serde(rename = "release-groups")]
    groups: Vec<Release>,
}
#[derive(Deserialize)]
struct Release {
    id: String,
    title: String,
    #[serde(rename = "artist-credit", default)]
    artist_credit: Vec<ArtistCredit>,
    #[serde(rename = "cover-art-archive")]
    cover_art_archive: Option<CoverInfo>,
    #[serde(rename = "release-group")]
    release_group: Option<GroupId>,
}
#[derive(Deserialize)]
struct GroupId {
    id: String,
}
#[derive(Deserialize)]
struct ArtistCredit {
    name: String,
    #[serde(default)]
    joinphrase: String,
}
#[derive(Deserialize)]
struct CoverInfo {
    front: bool,
}

fn quote_lucene(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}
fn normalized(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn album_base(text: &str) -> &str {
    let text = text.trim();
    for suffix in [" - single", " - ep", " (single)", " (ep)"] {
        if text.to_ascii_lowercase().ends_with(suffix) {
            return text[..text.len() - suffix.len()].trim();
        }
    }
    text
}
fn uuid_like(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
fn matching(r: &Release, artist: &str, album: &str) -> bool {
    let credit = r
        .artist_credit
        .iter()
        .map(|a| format!("{}{}", a.name, a.joinphrase))
        .collect::<Vec<_>>()
        .join("");
    uuid_like(&r.id)
        && normalized(&credit) == normalized(artist)
        && normalized(album_base(&r.title)) == normalized(album_base(album))
}
fn cover_host(url: &reqwest::Url) -> bool {
    url.scheme() == "https"
        && url.host_str().is_some_and(|h| {
            h == "coverartarchive.org" || h == "archive.org" || h.ends_with(".archive.org")
        })
        && url.username().is_empty()
        && url.password().is_none()
        && url.port_or_known_default() == Some(443)
}
async fn cover_image(client: &Client, kind: &str, id: &str) -> Result<Option<String>, String> {
    let mut url = reqwest::Url::parse(&format!(
        "https://coverartarchive.org/{kind}/{id}/front-500"
    ))
    .map_err(|_| "Invalid cover URL".to_string())?;
    let mut response = None;
    for _ in 0..6 {
        if !cover_host(&url) {
            return Err("Unexpected artwork host".into());
        }
        let reply = client
            .get(url.clone())
            .send()
            .await
            .map_err(|e| request_error("Unable to reach Cover Art Archive", e))?;
        if reply.status().is_redirection() {
            let location = reply
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or("Invalid cover redirect")?;
            url = url
                .join(location)
                .map_err(|_| "Invalid cover redirect".to_string())?;
            // CAA sometimes returns HTTP archive.org links. Upgrade, never send HTTP.
            if url.scheme() == "http" {
                url.set_scheme("https")
                    .map_err(|_| "Invalid cover scheme")?;
            }
            if url.scheme() != "https" {
                return Err("Unsafe cover redirect".into());
            }
            continue;
        }
        response = Some(reply);
        break;
    }
    let mut response = response.ok_or("Too many cover redirects")?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    response = check_response(response, &COVER_BACKOFF).await?;
    let mime = match response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
    {
        Some("image/jpeg") => "image/jpeg",
        Some("image/png") => "image/png",
        Some("image/webp") => "image/webp",
        _ => return Ok(None),
    };
    const MAX: usize = 3 * 1024 * 1024;
    if response.content_length().is_some_and(|n| n > MAX as u64) {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Unable to read cover image".to_string())?
    {
        if bytes.len() + chunk.len() > MAX {
            return Ok(None);
        }
        bytes.extend_from_slice(&chunk);
    }
    let valid = match mime {
        "image/jpeg" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()),
        _ => false,
    };
    if !valid {
        return Ok(None);
    }
    Ok(Some(format!(
        "data:{mime};base64,{}",
        STANDARD.encode(bytes)
    )))
}

pub async fn artwork(
    artist: String,
    album: String,
    title: String,
    network_mode: NetworkMode,
) -> Result<Option<String>, String> {
    for field in [&artist, &album, &title] {
        check_text(field)?;
    }
    if artist.trim().is_empty() || album_base(&album).is_empty() {
        return Ok(None);
    }
    let _guard = COVER_LOCK.lock().await;
    check_backoff(&COVER_BACKOFF).await?;
    tokio::time::timeout(
        Duration::from_secs(90),
        artwork_lookup(&artist, &album, &title, network_mode),
    )
    .await
    .map_err(|_| "Artwork lookup timed out; retry later".to_string())?
}

#[derive(Deserialize)]
struct RecordingSearch {
    recordings: Vec<Recording>,
}
#[derive(Deserialize)]
struct Recording {
    title: String,
    #[serde(rename = "artist-credit", default)]
    artist_credit: Vec<ArtistCredit>,
    #[serde(default)]
    releases: Vec<Release>,
}
fn credit_key(s: &str) -> String {
    normalized(s)
        .replace(" featuring ", " & ")
        .replace(" feat. ", " & ")
        .replace(" feat ", " & ")
        .replace(" and ", " & ")
}
async fn recording_releases(
    client: &Client,
    title: &str,
    artist: &str,
    album: &str,
) -> Result<Vec<Release>, String> {
    if title.trim().is_empty() {
        return Ok(vec![]);
    }
    let query = format!(
        "recording:{} AND release:{}",
        quote_lucene(title),
        quote_lucene(album_base(album))
    );
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let response = client
        .get("https://musicbrainz.org/ws/2/recording")
        .query(&[("query", query.as_str()), ("fmt", "json"), ("limit", "40")])
        .send()
        .await
        .map_err(|e| request_error("Unable to reach MusicBrainz recording search", e))?;
    let data = bounded_json::<RecordingSearch>(
        check_response(response, &COVER_BACKOFF).await?,
        2 * 1024 * 1024,
    )
    .await?;
    let mut releases = Vec::new();
    for record in data.recordings {
        let credit = record
            .artist_credit
            .iter()
            .map(|a| format!("{}{}", a.name, a.joinphrase))
            .collect::<Vec<_>>()
            .join("");
        if normalized(&record.title) != normalized(title)
            || credit_key(&credit) != credit_key(artist)
        {
            continue;
        }
        releases.extend(record.releases.into_iter().filter(|r| {
            uuid_like(&r.id) && normalized(album_base(&r.title)) == normalized(album_base(album))
        }));
    }
    Ok(releases)
}

async fn artwork_lookup(
    artist: &str,
    album: &str,
    title: &str,
    network_mode: NetworkMode,
) -> Result<Option<String>, String> {
    let client = client(network_mode)?;
    let image_client = network_client(network_mode, true)?;
    let base = album_base(album);
    let query = format!(
        "(release:{} OR release:{}) AND artist:{}",
        quote_lucene(album),
        quote_lucene(base),
        quote_lucene(artist)
    );
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let response = client
        .get("https://musicbrainz.org/ws/2/release")
        .query(&[("query", query.as_str()), ("fmt", "json"), ("limit", "30")])
        .send()
        .await
        .map_err(|e| request_error("Unable to reach MusicBrainz", e))?;
    let data = bounded_json::<ReleaseSearch>(
        check_response(response, &COVER_BACKOFF).await?,
        2 * 1024 * 1024,
    )
    .await?;
    let mut matches: Vec<_> = data
        .releases
        .into_iter()
        .filter(|r| matching(r, artist, album))
        .collect();

    if matches.is_empty() {
        matches = recording_releases(&client, title, artist, album).await?;
    }
    matches.sort_by_key(|r| {
        (
            !r.cover_art_archive.as_ref().is_some_and(|c| c.front),
            normalized(&r.title) != normalized(album),
        )
    });
    let mut seen = std::collections::HashSet::new();
    let mut groups = Vec::new();
    for r in &matches {
        if let Some(group) = &r.release_group {
            if uuid_like(&group.id) && !groups.contains(&group.id) {
                groups.push(group.id.clone());
            }
        }
    }
    for r in matches.iter().filter(|r| seen.insert(r.id.clone())).take(3) {
        if let Some(image) = cover_image(&image_client, "release", &r.id).await? {
            return Ok(Some(image));
        }
    }
    if groups.is_empty() {
        let query = format!(
            "(release:{} OR release:{}) AND artist:{}",
            quote_lucene(album),
            quote_lucene(base),
            quote_lucene(artist)
        );
        tokio::time::sleep(Duration::from_millis(1300)).await;
        let response = client
            .get("https://musicbrainz.org/ws/2/release-group")
            .query(&[("query", query.as_str()), ("fmt", "json"), ("limit", "20")])
            .send()
            .await
            .map_err(|e| request_error("Unable to reach MusicBrainz", e))?;
        let result = bounded_json::<GroupSearch>(
            check_response(response, &COVER_BACKOFF).await?,
            2 * 1024 * 1024,
        )
        .await?;
        for r in result
            .groups
            .into_iter()
            .filter(|r| matching(r, artist, album))
        {
            if !groups.contains(&r.id) {
                groups.push(r.id);
            }
        }
    }
    for id in groups.iter().take(2) {
        if let Some(image) = cover_image(&image_client, "release-group", id).await? {
            return Ok(Some(image));
        }
    }
    Ok(None)
}

fn request_error(context: &str, error: reqwest::Error) -> String {
    let category = if error.is_timeout() {
        "connection or request timeout"
    } else if error.is_connect() {
        "connection failure"
    } else if error.is_redirect() {
        "redirect failure"
    } else {
        "request failure"
    };
    format!("{context}: {category}")
}
