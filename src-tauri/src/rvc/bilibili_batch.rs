//! Bilibili batch URL parser and standalone audio track downloader for the RVC Workbench.
//!
//! Supported input types:
//! - Single or multi-line Bilibili video URLs, share text, bare BV/AV IDs, and `b23.tv` short links
//! - Multi-P videos (all parts expanded with original ordering)
//! - Bilibili Collections / 合集 (`lists/{id}?type=season`, `collectiondetail?sid={id}`)
//! - Bilibili Series / 系列 (`lists/{id}?type=series`, `seriesdetail?sid={id}`)
//! - UP uploader submission lists (`space.bilibili.com/{mid}` / `/video` / `/upload/video`)
//! - Bangumi episodes (`bilibili.com/bangumi/play/ep{id}`)
//!
//! Download strategy:
//! - Priority 1: Directly downloads the standalone DASH audio track (never downloads video).
//! - Priority 2: Only when DASH audio is unavailable (legacy `durl` muxed streams), falls back
//!   to downloading the muxed stream and losslessly extracting its audio track via FFmpeg.
//! - Security: Never logs cookies, SESSDATA, tokens, or credentials.

use super::audio_ops::extract_audio_lossless;
use super::models::{BiliBatchParseResult, BiliParseError, BiliSourceItem, BiliSourceKind};
use super::probe::probe_media_file;
use crate::constants::{REFERER, USER_AGENT};
use crate::handlers::bilibili::{
    best_audio_quality_id, build_cookie_header, expand_short_url, fetch_bangumi_info,
    fetch_video_details, fetch_wbi_view, BiliApi,
};
use crate::handlers::cookie::read_cookie;
use crate::utils::sanitize::apply_title_replacements;
use futures::StreamExt;
use reqwest::header;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::AppHandle;
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

/// Maximum pages fetched per UP space / collection / series import to stay polite
/// to Bilibili public APIs and prevent runaway pagination.
const MAX_PLAYLIST_PAGES: u32 = 10;
const PLAYLIST_PAGE_SIZE: u32 = 30;

/// Parsed intent extracted from one line of user input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedBiliTarget {
    ShortUrl(String),
    Video {
        id: String,
        requested_page: Option<i32>,
    },
    BangumiEp(i64),
    Collection {
        mid: i64,
        season_id: i64,
    },
    Series {
        mid: i64,
        series_id: i64,
    },
    UpSpace {
        mid: i64,
    },
}

/// Extracts a normalized [`ParsedBiliTarget`] from a single raw line (URL, share text, or bare ID).
pub fn parse_bili_input_line(raw: &str) -> Option<ParsedBiliTarget> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Extract embedded http(s) URL from mobile share text such as "【标题】 https://b23.tv/xxxx"
    let candidate = extract_first_url(trimmed).unwrap_or(trimmed);

    // 1. Short link (b23.tv / b22.top)
    if let Ok(parsed) = url::Url::parse(candidate) {
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        if host == "b23.tv" || host.ends_with(".b23.tv") || host == "b22.top" {
            return Some(ParsedBiliTarget::ShortUrl(candidate.to_string()));
        }

        let path = parsed.path();
        let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();

        // 2. space.bilibili.com/{mid}/...
        if host == "space.bilibili.com" {
            if let Some(mid) = segments.first().and_then(|s| s.parse::<i64>().ok()) {
                // /lists/{id}?type=season or ?type=series
                if segments.get(1) == Some(&"lists") {
                    if let Some(list_id) = segments.get(2).and_then(|s| s.parse::<i64>().ok()) {
                        let list_type = parsed
                            .query_pairs()
                            .find(|(k, _)| k == "type")
                            .map(|(_, v)| v.to_string());
                        if list_type.as_deref() == Some("series") {
                            return Some(ParsedBiliTarget::Series {
                                mid,
                                series_id: list_id,
                            });
                        }
                        return Some(ParsedBiliTarget::Collection {
                            mid,
                            season_id: list_id,
                        });
                    }
                }
                // /channel/collectiondetail?sid={id}
                if segments.get(1) == Some(&"channel")
                    && segments.get(2) == Some(&"collectiondetail")
                {
                    if let Some(sid) = parsed
                        .query_pairs()
                        .find(|(k, _)| k == "sid")
                        .and_then(|(_, v)| v.parse::<i64>().ok())
                    {
                        return Some(ParsedBiliTarget::Collection {
                            mid,
                            season_id: sid,
                        });
                    }
                }
                // /channel/seriesdetail?sid={id}
                if segments.get(1) == Some(&"channel") && segments.get(2) == Some(&"seriesdetail") {
                    if let Some(sid) = parsed
                        .query_pairs()
                        .find(|(k, _)| k == "sid")
                        .and_then(|(_, v)| v.parse::<i64>().ok())
                    {
                        return Some(ParsedBiliTarget::Series {
                            mid,
                            series_id: sid,
                        });
                    }
                }
                return Some(ParsedBiliTarget::UpSpace { mid });
            }
        }

        // 3. Bangumi episode (/bangumi/play/ep12345)
        if let Some(ep_seg) = segments.iter().find(|s| s.starts_with("ep")) {
            if let Ok(ep_id) = ep_seg[2..].parse::<i64>() {
                return Some(ParsedBiliTarget::BangumiEp(ep_id));
            }
        }

        // 4. Video URL (/video/BV... or /video/av...)
        let requested_page = parsed
            .query_pairs()
            .find(|(k, _)| k == "p")
            .and_then(|(_, v)| v.parse::<i32>().ok())
            .filter(|&p| p >= 1);

        if let Some(bv) = find_bvid_token(path) {
            return Some(ParsedBiliTarget::Video {
                id: bv,
                requested_page,
            });
        }
        if let Some(av) = find_avid_token(path) {
            return Some(ParsedBiliTarget::Video {
                id: av,
                requested_page,
            });
        }
    }

    // Bare BV or AV token anywhere in text
    if let Some(bv) = find_bvid_token(trimmed) {
        return Some(ParsedBiliTarget::Video {
            id: bv,
            requested_page: None,
        });
    }
    if let Some(av) = find_avid_token(trimmed) {
        return Some(ParsedBiliTarget::Video {
            id: av,
            requested_page: None,
        });
    }

    None
}

fn extract_first_url(text: &str) -> Option<&str> {
    let start = text.find("https://").or_else(|| text.find("http://"))?;
    let rest = &text[start..];
    let end = rest
        .find(|c: char| {
            c.is_whitespace() || matches!(c, ']' | ')' | '>' | '"' | '\'' | '，' | '。' | '】')
        })
        .unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Finds a standard Bilibili BV identifier (`BV1` followed by 9 alphanumeric chars).
pub fn find_bvid_token(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i..].len() >= 12
            && (bytes[i] == b'B' || bytes[i] == b'b')
            && (bytes[i + 1] == b'V' || bytes[i + 1] == b'v')
            && bytes[i + 2] == b'1'
        {
            let slice = &text[i..i + 12];
            if slice[3..].bytes().all(|b| b.is_ascii_alphanumeric()) {
                let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
                let next_ok = i + 12 == bytes.len() || !bytes[i + 12].is_ascii_alphanumeric();
                if prev_ok && next_ok {
                    return Some(format!("BV{}", &slice[2..]));
                }
            }
        }
    }
    None
}

/// Finds an `av{digits}` identifier.
pub fn find_avid_token(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'a' && bytes[i + 1] == b'v' && bytes[i + 2].is_ascii_digit() {
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            if prev_ok {
                let mut end = i + 2;
                while end < bytes.len() && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                let next_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
                if next_ok {
                    return Some(lower[i..end].to_string());
                }
            }
        }
        i += 1;
    }
    None
}

fn normalize_cover(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("//") {
        format!("https://{rest}")
    } else {
        url.to_string()
    }
}

fn parse_mmss_duration(val: &serde_json::Value) -> f64 {
    match val {
        serde_json::Value::Number(n) => n.as_f64().unwrap_or(0.0),
        serde_json::Value::String(s) => s
            .split(':')
            .try_fold(0.0f64, |acc, part| {
                part.trim().parse::<f64>().map(|v| acc * 60.0 + v)
            })
            .unwrap_or(0.0),
        _ => 0.0,
    }
}

/// Parses a batch of raw lines/URLs into deduplicated [`BiliSourceItem`] records.
pub async fn parse_bilibili_batch(
    app: &AppHandle,
    raw_input: &str,
    expand_collection_from_video: bool,
    max_list_items: usize,
) -> Result<BiliBatchParseResult, String> {
    let cookies = read_cookie(app)?.unwrap_or_default();
    let cookie_header = build_cookie_header(&cookies);
    let api = BiliApi::from_cookie_header(cookie_header)?;
    let max_items = max_list_items.clamp(1, 300);

    let mut items: Vec<BiliSourceItem> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut skipped_duplicates = 0usize;
    let mut errors: Vec<BiliParseError> = Vec::new();

    let lines: Vec<String> = raw_input
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();

    for line in lines {
        let Some(mut target) = parse_bili_input_line(&line) else {
            errors.push(BiliParseError {
                input: line,
                message: "无法识别的 B 站链接或 BV 号".to_string(),
            });
            continue;
        };

        // Expand short URLs first
        if let ParsedBiliTarget::ShortUrl(short_url) = target {
            match expand_short_url(short_url.clone()).await {
                Ok(expanded) => match parse_bili_input_line(&expanded) {
                    Some(resolved) => target = resolved,
                    None => {
                        errors.push(BiliParseError {
                            input: line,
                            message: "短链接展开后不包含受支持的 B 站资源".to_string(),
                        });
                        continue;
                    }
                },
                Err(e) => {
                    errors.push(BiliParseError {
                        input: line,
                        message: format!("短链接展开失败: {e}"),
                    });
                    continue;
                }
            }
        }

        let resolved = match target {
            ParsedBiliTarget::Video { id, requested_page } => {
                resolve_video_target(
                    app,
                    &api,
                    &id,
                    requested_page,
                    expand_collection_from_video,
                    max_items,
                )
                .await
            }
            ParsedBiliTarget::BangumiEp(ep_id) => resolve_bangumi_target(app, ep_id).await,
            ParsedBiliTarget::Collection { mid, season_id } => {
                fetch_collection_items(&api, mid, season_id, max_items).await
            }
            ParsedBiliTarget::Series { mid, series_id } => {
                fetch_series_items(&api, mid, series_id, max_items).await
            }
            ParsedBiliTarget::UpSpace { mid } => fetch_up_space_items(&api, mid, max_items).await,
            ParsedBiliTarget::ShortUrl(_) => unreachable!(),
        };

        match resolved {
            Ok(batch) => {
                for mut item in batch {
                    if seen_keys.insert(item.key.clone()) {
                        item.original_index = items.len();
                        items.push(item);
                    } else {
                        skipped_duplicates += 1;
                    }
                }
            }
            Err(err) => {
                errors.push(BiliParseError {
                    input: line,
                    message: err,
                });
            }
        }
    }

    Ok(BiliBatchParseResult {
        items,
        skipped_duplicates,
        errors,
    })
}

async fn resolve_video_target(
    app: &AppHandle,
    api: &BiliApi,
    id: &str,
    _requested_page: Option<i32>,
    expand_collection: bool,
    max_items: usize,
) -> Result<Vec<BiliSourceItem>, String> {
    let view = fetch_wbi_view(api, id).await?;
    let data = view
        .data
        .ok_or_else(|| "ERR::VIDEO_NOT_FOUND".to_string())?;

    if let Some(redirect) = &data.redirect_url {
        if let Some(ParsedBiliTarget::BangumiEp(ep_id)) = parse_bili_input_line(redirect) {
            return resolve_bangumi_target(app, ep_id).await;
        }
    }

    let bvid = if data.bvid.is_empty() {
        id.to_string()
    } else {
        data.bvid.clone()
    };
    let clean_title = apply_title_replacements(&data.title, None);
    let author = data.owner.as_ref().map(|o| o.name.clone());

    // Optional: check if the video belongs to a UGC collection (合集) and user asked to expand it.
    if expand_collection {
        if let Ok(Some(col_items)) = try_fetch_video_ugc_season(api, &bvid, max_items).await {
            if !col_items.is_empty() {
                return Ok(col_items);
            }
        }
    }

    let pages = data.pages.unwrap_or_default();
    if pages.len() <= 1 {
        let p = pages.first();
        let cid = p.map(|pg| pg.cid).unwrap_or(data.cid);
        let duration_sec = p.map(|pg| pg.duration as f64).unwrap_or(0.0);
        let cover = p
            .and_then(|pg| pg.first_frame.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or(&data.pic);
        return Ok(vec![BiliSourceItem {
            key: format!("{bvid}:{cid}"),
            bvid: bvid.clone(),
            cid,
            ep_id: None,
            page: 1,
            total_pages: 1,
            title: clean_title.clone(),
            part_title: clean_title.clone(),
            display_title: clean_title,
            cover_url: normalize_cover(cover),
            duration_sec,
            source_kind: BiliSourceKind::Video,
            collection_title: None,
            author,
            original_index: 0,
            canonical_url: format!("https://www.bilibili.com/video/{bvid}"),
        }]);
    }

    let total_pages = pages.len() as i32;
    let out = pages
        .into_iter()
        .enumerate()
        .map(|(idx, pg)| {
            let part_title = if pg.part.trim().is_empty() {
                format!("P{}", pg.page)
            } else {
                apply_title_replacements(&pg.part, None)
            };
            let display_title = if part_title == clean_title {
                format!("{clean_title} (P{})", pg.page)
            } else {
                format!("{clean_title} - P{} {part_title}", pg.page)
            };
            let cover = pg
                .first_frame
                .as_deref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&data.pic);
            BiliSourceItem {
                key: format!("{bvid}:{}", pg.cid),
                bvid: bvid.clone(),
                cid: pg.cid,
                ep_id: None,
                page: pg.page,
                total_pages,
                title: clean_title.clone(),
                part_title,
                display_title,
                cover_url: normalize_cover(cover),
                duration_sec: pg.duration as f64,
                source_kind: BiliSourceKind::MultiPart,
                collection_title: Some(clean_title.clone()),
                author: author.clone(),
                original_index: idx,
                canonical_url: format!("https://www.bilibili.com/video/{bvid}?p={}", pg.page),
            }
        })
        .collect();
    Ok(out)
}

/// Fetches embedded `ugc_season` (video collection / 合集) episodes from the view API if present.
async fn try_fetch_video_ugc_season(
    api: &BiliApi,
    bvid: &str,
    max_items: usize,
) -> Result<Option<Vec<BiliSourceItem>>, String> {
    let resp: serde_json::Value = api
        .get_q("/x/web-interface/view", &[("bvid", bvid.to_string())])
        .await?
        .json()
        .await
        .map_err(|e| format!("Failed to parse ugc_season JSON: {e}"))?;

    let Some(season) = resp.pointer("/data/ugc_season") else {
        return Ok(None);
    };
    if season.is_null() {
        return Ok(None);
    }
    let season_title = season
        .get("title")
        .and_then(|v| v.as_str())
        .map(|s| apply_title_replacements(s, None));
    let author = resp
        .pointer("/data/owner/name")
        .and_then(|v| v.as_str())
        .map(String::from);

    let mut out = Vec::new();
    if let Some(sections) = season.get("sections").and_then(|s| s.as_array()) {
        for section in sections {
            if let Some(episodes) = section.get("episodes").and_then(|e| e.as_array()) {
                for ep in episodes {
                    if out.len() >= max_items {
                        break;
                    }
                    let ep_bvid = ep.get("bvid").and_then(|v| v.as_str()).unwrap_or("");
                    let ep_cid = ep.get("cid").and_then(|v| v.as_i64()).unwrap_or(0);
                    if ep_bvid.is_empty() {
                        continue;
                    }
                    let ep_title = ep
                        .get("title")
                        .and_then(|v| v.as_str())
                        .map(|s| apply_title_replacements(s, None))
                        .unwrap_or_else(|| ep_bvid.to_string());
                    let cover = ep
                        .pointer("/arc/pic")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let dur = ep
                        .pointer("/arc/duration")
                        .or_else(|| ep.pointer("/page/duration"))
                        .map(parse_mmss_duration)
                        .unwrap_or(0.0);
                    let idx = out.len();
                    out.push(BiliSourceItem {
                        key: format!("{ep_bvid}:{ep_cid}"),
                        bvid: ep_bvid.to_string(),
                        cid: ep_cid,
                        ep_id: None,
                        page: 1,
                        total_pages: 1,
                        title: ep_title.clone(),
                        part_title: ep_title.clone(),
                        display_title: ep_title,
                        cover_url: normalize_cover(cover),
                        duration_sec: dur,
                        source_kind: BiliSourceKind::Collection,
                        collection_title: season_title.clone(),
                        author: author.clone(),
                        original_index: idx,
                        canonical_url: format!("https://www.bilibili.com/video/{ep_bvid}"),
                    });
                }
            }
        }
    }
    if out.is_empty() {
        Ok(None)
    } else {
        Ok(Some(out))
    }
}

async fn resolve_bangumi_target(
    app: &AppHandle,
    ep_id: i64,
) -> Result<Vec<BiliSourceItem>, String> {
    let video = fetch_bangumi_info(app, ep_id).await?;
    let season_title = video
        .season_title
        .clone()
        .unwrap_or_else(|| video.title.clone());
    let total = video.parts.len() as i32;
    let out = video
        .parts
        .into_iter()
        .enumerate()
        .map(|(idx, p)| BiliSourceItem {
            key: format!("ep:{}:{}", p.ep_id.unwrap_or(ep_id), p.cid),
            bvid: video.bvid.clone(),
            cid: p.cid,
            ep_id: p.ep_id.or(Some(ep_id)),
            page: p.page,
            total_pages: total,
            title: season_title.clone(),
            part_title: p.part.clone(),
            display_title: if p.default_title.is_empty() {
                p.part
            } else {
                p.default_title
            },
            cover_url: normalize_cover(&p.thumbnail.url),
            duration_sec: p.duration as f64,
            source_kind: BiliSourceKind::Bangumi,
            collection_title: Some(season_title.clone()),
            author: video.owner_name.clone(),
            original_index: idx,
            canonical_url: format!(
                "https://www.bilibili.com/bangumi/play/ep{}",
                p.ep_id.unwrap_or(ep_id)
            ),
        })
        .collect();
    Ok(out)
}

/// Fetches videos from a Bilibili Collection / 合集 (`/x/polymer/web-space/seasons_archives_list`).
async fn fetch_collection_items(
    api: &BiliApi,
    mid: i64,
    season_id: i64,
    max_items: usize,
) -> Result<Vec<BiliSourceItem>, String> {
    let mut out = Vec::new();
    let mut collection_title: Option<String> = None;

    for page_num in 1..=MAX_PLAYLIST_PAGES {
        if out.len() >= max_items {
            break;
        }
        let body: serde_json::Value = api
            .get_q(
                "/x/polymer/web-space/seasons_archives_list",
                &[
                    ("mid", mid.to_string()),
                    ("season_id", season_id.to_string()),
                    ("sort_reverse", "false".to_string()),
                    ("page_num", page_num.to_string()),
                    ("page_size", PLAYLIST_PAGE_SIZE.to_string()),
                ],
            )
            .await?
            .json()
            .await
            .map_err(|e| format!("Failed to parse collection response: {e}"))?;

        if body.get("code").and_then(|v| v.as_i64()) != Some(0) {
            let msg = body
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("API error");
            return Err(format!("合集获取失败: {msg}"));
        }

        if collection_title.is_none() {
            collection_title = body
                .pointer("/data/meta/name")
                .and_then(|v| v.as_str())
                .map(|s| apply_title_replacements(s, None));
        }

        let Some(archives) = body.pointer("/data/archives").and_then(|v| v.as_array()) else {
            break;
        };
        if archives.is_empty() {
            break;
        }

        for item in archives {
            if out.len() >= max_items {
                break;
            }
            let bvid = item.get("bvid").and_then(|v| v.as_str()).unwrap_or("");
            if bvid.is_empty() {
                continue;
            }
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .map(|s| apply_title_replacements(s, None))
                .unwrap_or_else(|| bvid.to_string());
            let cover = item.get("pic").and_then(|v| v.as_str()).unwrap_or("");
            let dur = item.get("duration").map(parse_mmss_duration).unwrap_or(0.0);
            let idx = out.len();
            out.push(BiliSourceItem {
                key: format!("{bvid}:0"),
                bvid: bvid.to_string(),
                cid: 0,
                ep_id: None,
                page: 1,
                total_pages: 1,
                title: title.clone(),
                part_title: title.clone(),
                display_title: title,
                cover_url: normalize_cover(cover),
                duration_sec: dur,
                source_kind: BiliSourceKind::Collection,
                collection_title: collection_title.clone(),
                author: None,
                original_index: idx,
                canonical_url: format!("https://www.bilibili.com/video/{bvid}"),
            });
        }

        if archives.len() < PLAYLIST_PAGE_SIZE as usize {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    Ok(out)
}

/// Fetches videos from a Bilibili Series / 系列 (`/x/series/archives`).
async fn fetch_series_items(
    api: &BiliApi,
    mid: i64,
    series_id: i64,
    max_items: usize,
) -> Result<Vec<BiliSourceItem>, String> {
    let mut out = Vec::new();
    for page_num in 1..=MAX_PLAYLIST_PAGES {
        if out.len() >= max_items {
            break;
        }
        let body: serde_json::Value = api
            .get_q(
                "/x/series/archives",
                &[
                    ("mid", mid.to_string()),
                    ("series_id", series_id.to_string()),
                    ("only_normal", "true".to_string()),
                    ("sort", "desc".to_string()),
                    ("pn", page_num.to_string()),
                    ("ps", PLAYLIST_PAGE_SIZE.to_string()),
                ],
            )
            .await?
            .json()
            .await
            .map_err(|e| format!("Failed to parse series response: {e}"))?;

        if body.get("code").and_then(|v| v.as_i64()) != Some(0) {
            let msg = body
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("API error");
            return Err(format!("系列列表获取失败: {msg}"));
        }

        let Some(archives) = body.pointer("/data/archives").and_then(|v| v.as_array()) else {
            break;
        };
        if archives.is_empty() {
            break;
        }

        for item in archives {
            if out.len() >= max_items {
                break;
            }
            let bvid = item.get("bvid").and_then(|v| v.as_str()).unwrap_or("");
            if bvid.is_empty() {
                continue;
            }
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .map(|s| apply_title_replacements(s, None))
                .unwrap_or_else(|| bvid.to_string());
            let cover = item.get("pic").and_then(|v| v.as_str()).unwrap_or("");
            let dur = item.get("duration").map(parse_mmss_duration).unwrap_or(0.0);
            let idx = out.len();
            out.push(BiliSourceItem {
                key: format!("{bvid}:0"),
                bvid: bvid.to_string(),
                cid: 0,
                ep_id: None,
                page: 1,
                total_pages: 1,
                title: title.clone(),
                part_title: title.clone(),
                display_title: title,
                cover_url: normalize_cover(cover),
                duration_sec: dur,
                source_kind: BiliSourceKind::Series,
                collection_title: Some(format!("系列 #{series_id}")),
                author: None,
                original_index: idx,
                canonical_url: format!("https://www.bilibili.com/video/{bvid}"),
            });
        }

        if archives.len() < PLAYLIST_PAGE_SIZE as usize {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    Ok(out)
}

/// Fetches public UP uploader submission list via WBI-signed `/x/space/wbi/arc/search`.
async fn fetch_up_space_items(
    api: &BiliApi,
    mid: i64,
    max_items: usize,
) -> Result<Vec<BiliSourceItem>, String> {
    let mixin_key = crate::utils::wbi::fetch_mixin_key(
        &api.http,
        &api.base,
        (!api.cookie_header.is_empty()).then_some(&api.cookie_header),
    )
    .await?;

    let mut out = Vec::new();
    for page_num in 1..=MAX_PLAYLIST_PAGES {
        if out.len() >= max_items {
            break;
        }
        let mut params = BTreeMap::from([
            ("mid".to_string(), mid.to_string()),
            ("pn".to_string(), page_num.to_string()),
            ("ps".to_string(), PLAYLIST_PAGE_SIZE.to_string()),
            ("order".to_string(), "pubdate".to_string()),
            ("tid".to_string(), "0".to_string()),
        ]);
        let sig = crate::utils::wbi::generate_wbi_signature(&mut params, &mixin_key);
        let mut query: Vec<(&str, String)> = params
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect();
        query.push(("w_rid", sig.w_rid));

        let body: serde_json::Value = api
            .get_q("/x/space/wbi/arc/search", &query)
            .await?
            .json()
            .await
            .map_err(|e| format!("Failed to parse UP space response: {e}"))?;

        let code = body.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
        if code != 0 {
            let msg = body
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("UP主投稿列表访问受限（建议先登录 B 站账号后再试）");
            return Err(format!("UP主投稿获取失败 (code {code}): {msg}"));
        }

        let Some(vlist) = body.pointer("/data/list/vlist").and_then(|v| v.as_array()) else {
            break;
        };
        if vlist.is_empty() {
            break;
        }

        for item in vlist {
            if out.len() >= max_items {
                break;
            }
            let bvid = item.get("bvid").and_then(|v| v.as_str()).unwrap_or("");
            if bvid.is_empty() {
                continue;
            }
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .map(|s| apply_title_replacements(s, None))
                .unwrap_or_else(|| bvid.to_string());
            let author = item
                .get("author")
                .and_then(|v| v.as_str())
                .map(String::from);
            let cover = item.get("pic").and_then(|v| v.as_str()).unwrap_or("");
            let dur = item.get("length").map(parse_mmss_duration).unwrap_or(0.0);
            let idx = out.len();
            out.push(BiliSourceItem {
                key: format!("{bvid}:0"),
                bvid: bvid.to_string(),
                cid: 0,
                ep_id: None,
                page: 1,
                total_pages: 1,
                title: title.clone(),
                part_title: title.clone(),
                display_title: title,
                cover_url: normalize_cover(cover),
                duration_sec: dur,
                source_kind: BiliSourceKind::UpSpace,
                collection_title: author.as_ref().map(|a| format!("UP主 {a}")),
                author,
                original_index: idx,
                canonical_url: format!("https://www.bilibili.com/video/{bvid}"),
            });
        }

        if vlist.len() < PLAYLIST_PAGE_SIZE as usize {
            break;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }

    Ok(out)
}

/// Checks whether a valid cached raw audio file already exists for `(bvid, cid)`.
pub async fn find_cached_bili_audio(
    ffmpeg_path: &Path,
    raw_dir: &Path,
    bvid: &str,
    cid: i64,
) -> Option<PathBuf> {
    let prefix = format!("{bvid}_{cid}.");
    let entries = std::fs::read_dir(raw_dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = path.file_name()?.to_string_lossy();
        if name.starts_with(&prefix) && !name.ends_with(".part") {
            if let Ok(meta) = std::fs::metadata(&path) {
                if meta.len() > 1024 {
                    if let Ok(probe) = probe_media_file(ffmpeg_path, &path).await {
                        if probe.has_audio {
                            return Some(path);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Downloads ONLY the standalone audio track for a Bilibili video/part.
///
/// Priority:
/// 1. Direct DASH standalone audio stream (`dash.flac` / `dash.dolby` / `dash.audio` highest tier),
///    never downloading the video stream.
/// 2. Fallback to `durl` muxed video download + lossless FFmpeg audio extraction ONLY when DASH
///    standalone audio is unavailable.
///
/// Includes duplicate cache check, up to 3 automatic retries with fresh playurl refetch,
/// CDN backup URL rotation, and immediate cancellation support.
pub async fn download_bili_audio_track<F>(
    app: &AppHandle,
    ffmpeg_path: &Path,
    bvid: &str,
    cid: i64,
    raw_dir: &Path,
    cancel_token: &CancellationToken,
    mut on_progress: F,
) -> Result<(PathBuf, i64), String>
where
    F: FnMut(f64) + Send,
{
    if cancel_token.is_cancelled() {
        return Err("ERR::CANCELLED".to_string());
    }

    std::fs::create_dir_all(raw_dir)
        .map_err(|e| format!("ERR::RVC_IO_ERROR: create raw_audio dir: {e}"))?;

    let cookies = read_cookie(app)?.unwrap_or_default();
    let cookie_header = build_cookie_header(&cookies);
    let api = BiliApi::from_cookie_header(cookie_header.clone())?;

    // Resolve cid if missing (e.g. imported from UP space / collection list)
    let resolved_cid = if cid > 0 {
        cid
    } else {
        let view = fetch_wbi_view(&api, bvid).await?;
        let data = view
            .data
            .ok_or_else(|| "ERR::VIDEO_NOT_FOUND".to_string())?;
        data.pages
            .as_ref()
            .and_then(|p| p.first())
            .map(|p| p.cid)
            .unwrap_or(data.cid)
    };

    // Duplicate download / cache check
    if let Some(cached) = find_cached_bili_audio(ffmpeg_path, raw_dir, bvid, resolved_cid).await {
        on_progress(100.0);
        return Ok((cached, resolved_cid));
    }

    let mut last_error = String::new();
    for attempt in 1..=3u8 {
        if cancel_token.is_cancelled() {
            return Err("ERR::CANCELLED".to_string());
        }
        if attempt > 1 {
            let delay = Duration::from_secs(u64::from(attempt) * 2);
            tokio::select! {
                _ = cancel_token.cancelled() => return Err("ERR::CANCELLED".to_string()),
                _ = tokio::time::sleep(delay) => {}
            }
        }

        let details = match fetch_video_details(&api, bvid, resolved_cid).await {
            Ok(d) => d,
            Err(e) => {
                last_error = e;
                continue;
            }
        };

        let Some(data) = details.data else {
            last_error = format!("playurl returned no data (code {})", details.code);
            continue;
        };

        // Priority 1: Direct DASH standalone audio stream
        if let Some(dash) = data.dash {
            let audio_streams = dash.selectable_audio();
            if audio_streams.is_empty() {
                return Err("ERR::RVC_NO_AUDIO_TRACK".to_string());
            }
            let best_id = best_audio_quality_id(&audio_streams).unwrap_or(audio_streams[0].id);
            let chosen = audio_streams
                .iter()
                .find(|s| s.id == best_id)
                .unwrap_or(&audio_streams[0]);

            let mut candidate_urls = vec![chosen.base_url.clone()];
            if let Some(backups) = &chosen.backup_urls {
                candidate_urls.extend(backups.iter().cloned());
            }

            let ext = if chosen.id == 30251 { "flac" } else { "m4a" };
            let part_path = raw_dir.join(format!("{bvid}_{resolved_cid}.{ext}.part"));
            let final_path = raw_dir.join(format!("{bvid}_{resolved_cid}.{ext}"));

            let mut downloaded = false;
            for url in candidate_urls {
                match stream_download_to_file(
                    &url,
                    &cookie_header,
                    &part_path,
                    cancel_token,
                    &mut on_progress,
                )
                .await
                {
                    Ok(()) => {
                        downloaded = true;
                        break;
                    }
                    Err(e) if e == "ERR::CANCELLED" => {
                        let _ = std::fs::remove_file(&part_path);
                        return Err(e);
                    }
                    Err(e) => {
                        last_error = e;
                        let _ = std::fs::remove_file(&part_path);
                    }
                }
            }

            if downloaded {
                // Fast lossless remux from DASH .m4s into a standard seekable .m4a / .flac
                // so Windows media players and in-app <audio> preview seek reliably.
                let mut remux_args = vec![
                    "-hide_banner".to_string(),
                    "-i".to_string(),
                    part_path.to_string_lossy().into_owned(),
                    "-vn".to_string(),
                    "-c:a".to_string(),
                    "copy".to_string(),
                ];
                if ext == "m4a" {
                    remux_args.push("-movflags".to_string());
                    remux_args.push("+faststart".to_string());
                }
                remux_args.push("-y".to_string());
                remux_args.push(final_path.to_string_lossy().into_owned());

                match super::audio_ops::run_ffmpeg_cancellable(
                    ffmpeg_path,
                    &remux_args,
                    None,
                    cancel_token,
                    |_, _| {},
                )
                .await
                {
                    Ok(_) => {
                        let _ = std::fs::remove_file(&part_path);
                    }
                    Err(e) if e == "ERR::CANCELLED" => {
                        let _ = std::fs::remove_file(&part_path);
                        let _ = std::fs::remove_file(&final_path);
                        return Err(e);
                    }
                    Err(_) => {
                        // Fall back to direct rename if container copy failed
                        std::fs::rename(&part_path, &final_path).map_err(|e| {
                            format!("ERR::RVC_IO_ERROR: finalize audio download: {e}")
                        })?;
                    }
                }
                on_progress(100.0);
                return Ok((final_path, resolved_cid));
            }
            continue;
        }

        // Priority 2: durl fallback (download muxed video, extract audio losslessly, remove video)
        if let Some(durl_list) = data.durl {
            if let Some(first_seg) = durl_list.first() {
                let mut candidate_urls = vec![first_seg.url.clone()];
                if let Some(backups) = &first_seg.backup_url {
                    candidate_urls.extend(backups.iter().cloned());
                }
                let temp_video = raw_dir.join(format!("{bvid}_{resolved_cid}_durl.tmp.mp4"));
                let mut downloaded = false;
                for url in candidate_urls {
                    match stream_download_to_file(
                        &url,
                        &cookie_header,
                        &temp_video,
                        cancel_token,
                        &mut |pct| on_progress(pct * 0.8),
                    )
                    .await
                    {
                        Ok(()) => {
                            downloaded = true;
                            break;
                        }
                        Err(e) if e == "ERR::CANCELLED" => {
                            let _ = std::fs::remove_file(&temp_video);
                            return Err(e);
                        }
                        Err(e) => {
                            last_error = e;
                            let _ = std::fs::remove_file(&temp_video);
                        }
                    }
                }

                if downloaded {
                    let stem = format!("{bvid}_{resolved_cid}");
                    let extracted = extract_audio_lossless(
                        ffmpeg_path,
                        &temp_video,
                        raw_dir,
                        &stem,
                        0,
                        cancel_token,
                        |pct| on_progress(80.0 + pct * 0.2),
                    )
                    .await;
                    let _ = std::fs::remove_file(&temp_video);
                    match extracted {
                        Ok(out_path) => {
                            on_progress(100.0);
                            return Ok((out_path, resolved_cid));
                        }
                        Err(e) => {
                            last_error = e;
                            continue;
                        }
                    }
                }
            }
        } else {
            last_error = "ERR::NO_STREAM".to_string();
        }
    }

    Err(if last_error.is_empty() {
        "ERR::NETWORK::audio_download_failed".to_string()
    } else {
        last_error
    })
}

/// Streams a single URL directly to `dest_path` using `REFERER`, `USER_AGENT`, and optional cookie.
async fn stream_download_to_file<F>(
    url: &str,
    cookie_header: &str,
    dest_path: &Path,
    cancel_token: &CancellationToken,
    on_progress: &mut F,
) -> Result<(), String>
where
    F: FnMut(f64) + Send,
{
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("ERR::NETWORK: client build: {e}"))?;

    let mut req = client.get(url).header(header::REFERER, REFERER);
    if !cookie_header.is_empty() {
        req = req.header(header::COOKIE, cookie_header);
    }

    let resp = tokio::select! {
        _ = cancel_token.cancelled() => return Err("ERR::CANCELLED".to_string()),
        r = req.send() => r.map_err(|e| format!("ERR::NETWORK: request failed: {e}"))?,
    };

    if !resp.status().is_success() {
        return Err(format!("ERR::NETWORK: HTTP {}", resp.status().as_u16()));
    }

    let total_bytes = resp.content_length().unwrap_or(0);
    let mut file = tokio::fs::File::create(dest_path)
        .await
        .map_err(|e| format!("ERR::RVC_IO_ERROR: create download file: {e}"))?;

    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;

    loop {
        tokio::select! {
            _ = cancel_token.cancelled() => {
                drop(file);
                let _ = std::fs::remove_file(dest_path);
                return Err("ERR::CANCELLED".to_string());
            }
            next = stream.next() => {
                match next {
                    Some(Ok(chunk)) => {
                        file.write_all(&chunk)
                            .await
                            .map_err(|e| format!("ERR::RVC_IO_ERROR: write chunk: {e}"))?;
                        downloaded += chunk.len() as u64;
                        if total_bytes > 0 {
                            let pct = (downloaded as f64 / total_bytes as f64 * 100.0).clamp(0.0, 99.9);
                            on_progress(pct);
                        }
                    }
                    Some(Err(e)) => {
                        drop(file);
                        let _ = std::fs::remove_file(dest_path);
                        return Err(format!("ERR::NETWORK: stream chunk error: {e}"));
                    }
                    None => break,
                }
            }
        }
    }

    file.flush()
        .await
        .map_err(|e| format!("ERR::RVC_IO_ERROR: flush file: {e}"))?;

    if downloaded < 256 {
        let _ = std::fs::remove_file(dest_path);
        return Err("ERR::INVALID_MEDIA_RESPONSE".to_string());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bv_av_share_text_short_links_and_playlists() {
        assert_eq!(
            parse_bili_input_line("BV1GJ411x7h7"),
            Some(ParsedBiliTarget::Video {
                id: "BV1GJ411x7h7".into(),
                requested_page: None
            })
        );
        assert_eq!(
            parse_bili_input_line("https://www.bilibili.com/video/BV1GJ411x7h7/?p=3&spm_id_from=1"),
            Some(ParsedBiliTarget::Video {
                id: "BV1GJ411x7h7".into(),
                requested_page: Some(3)
            })
        );
        assert_eq!(
            parse_bili_input_line("【角色语音合集】 https://b23.tv/abc1234"),
            Some(ParsedBiliTarget::ShortUrl("https://b23.tv/abc1234".into()))
        );
        assert_eq!(
            parse_bili_input_line("https://space.bilibili.com/123456/lists/7890?type=season"),
            Some(ParsedBiliTarget::Collection {
                mid: 123456,
                season_id: 7890
            })
        );
        assert_eq!(
            parse_bili_input_line("https://space.bilibili.com/123456/lists/4455?type=series"),
            Some(ParsedBiliTarget::Series {
                mid: 123456,
                series_id: 4455
            })
        );
        assert_eq!(
            parse_bili_input_line("https://space.bilibili.com/987654/video"),
            Some(ParsedBiliTarget::UpSpace { mid: 987654 })
        );
        assert_eq!(
            parse_bili_input_line("https://www.bilibili.com/bangumi/play/ep3051843"),
            Some(ParsedBiliTarget::BangumiEp(3051843))
        );
        assert_eq!(
            parse_bili_input_line("av170001"),
            Some(ParsedBiliTarget::Video {
                id: "av170001".into(),
                requested_page: None
            })
        );
    }
}
