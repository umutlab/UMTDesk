//! What can be found online: photos from Wallhaven and our own list of moving wallpapers.

use crate::net::allowed;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Gaming,
    Anime,
    Nature,
    Space,
    Cars,
    Christmas,
}

impl Category {
    pub const ALL: [Self; 6] =
        [Self::Gaming, Self::Anime, Self::Nature, Self::Space, Self::Cars, Self::Christmas];

    fn query(self) -> &'static str {
        match self {
            Self::Gaming => "video games",
            Self::Anime => "anime",
            Self::Nature => "nature",
            Self::Space => "space",
            Self::Cars => "car",
            Self::Christmas => "christmas",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    /// Safe to use as a file name.
    pub id: String,
    pub title: String,
    pub thumb: String,
    pub full: String,
    /// The page that says who made it.
    pub source: String,
    pub size: (u32, u32),
    /// Known for our own files.
    pub sha256: Option<String>,
}

impl Remote {
    pub fn file_name(&self) -> String {
        let ext = self.full.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
        format!("{}.{ext}", self.id)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    pub items: Vec<Remote>,
    pub more: bool,
}

/// Wallhaven search for family-friendly pictures of at least Full HD.
pub fn search_url(category: Option<Category>, text: &str, page: u32) -> String {
    let text = text.trim();
    let topic = category.map_or("", Category::query);
    let query = format!("{topic} {text}");
    // General and anime, or anime alone; never the "people" category.
    let kinds = if category == Some(Category::Anime) { "010" } else { "110" };
    let order = if text.is_empty() { "toplist&topRange=1y" } else { "relevance" };
    format!(
        "https://wallhaven.cc/api/v1/search?q={}&categories={kinds}&purity=100&atleast=1920x1080\
         &sorting={order}&page={page}",
        encode(query.trim())
    )
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn good_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn has_extension(url: &str, list: &[&str]) -> bool {
    url.rsplit_once('.').is_some_and(|(_, e)| list.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

pub fn parse(json: &[u8]) -> Option<Page> {
    #[derive(Deserialize)]
    struct Reply {
        data: Vec<Entry>,
        meta: Meta,
    }
    #[derive(Deserialize)]
    struct Meta {
        current_page: u32,
        last_page: u32,
    }
    #[derive(Deserialize)]
    struct Entry {
        id: String,
        url: String,
        purity: String,
        dimension_x: u32,
        dimension_y: u32,
        path: String,
        thumbs: Thumbs,
    }
    #[derive(Deserialize)]
    struct Thumbs {
        small: String,
    }
    let reply: Reply = serde_json::from_slice(json).ok()?;
    let items = reply
        .data
        .into_iter()
        .filter(|e| {
            e.purity == "sfw"
                && good_id(&e.id)
                && [&e.url, &e.path, &e.thumbs.small].into_iter().all(|u| allowed(u))
                && has_extension(&e.path, &["jpg", "jpeg", "png"])
        })
        .map(|e| Remote {
            title: format!("{} × {}", e.dimension_x, e.dimension_y),
            id: format!("wallhaven-{}", e.id),
            thumb: e.thumbs.small,
            full: e.path,
            source: e.url,
            size: (e.dimension_x, e.dimension_y),
            sha256: None,
        })
        .collect();
    Some(Page { items, more: reply.meta.current_page < reply.meta.last_page })
}

/// The moving wallpapers in `assets/catalog.json` that fit the category and the text.
pub fn catalog(category: Option<Category>, text: &str) -> Vec<Remote> {
    filter_catalog(include_bytes!("../assets/catalog.json"), category, text)
}

fn filter_catalog(json: &[u8], category: Option<Category>, text: &str) -> Vec<Remote> {
    #[derive(Deserialize)]
    struct Entry {
        id: String,
        title: String,
        category: Category,
        size: (u32, u32),
        full: String,
        thumb: String,
        source: String,
        sha256: String,
    }
    let text = text.trim().to_lowercase();
    let entries: Vec<Entry> = serde_json::from_slice(json).unwrap_or_default();
    entries
        .into_iter()
        .filter(|e| {
            category.is_none_or(|c| c == e.category)
                && e.title.to_lowercase().contains(&text)
                && good_id(&e.id)
                && [&e.full, &e.thumb, &e.source].into_iter().all(|u| allowed(u))
                && has_extension(&e.full, &["mp4", "gif"])
        })
        .map(|e| Remote {
            id: e.id,
            title: e.title,
            thumb: e.thumb,
            full: e.full,
            source: e.source,
            size: e.size,
            sha256: Some(e.sha256),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_are_encoded_and_always_family_friendly() {
        let url = search_url(None, " şelale & kar ", 2);
        assert!(url.starts_with("https://wallhaven.cc/api/v1/search?"), "{url}");
        assert!(url.contains("q=%C5%9Felale%20%26%20kar&"), "{url}");
        assert!(url.contains("purity=100") && url.contains("page=2") && url.contains("atleast=1920x1080"));
        // The user cannot smuggle in another parameter.
        assert_eq!(search_url(None, "x&purity=111", 1).matches("purity=").count(), 1);
    }

    #[test]
    fn text_narrows_the_category() {
        let url = search_url(Some(Category::Cars), "red", 1);
        assert!(url.contains("q=car%20red&"), "{url}");
        assert!(search_url(Some(Category::Anime), "", 1).contains("categories=010"));
    }

    fn entry(id: &str, purity: &str, path: &str) -> String {
        format!(
            r#"{{"id":"{id}","url":"https://wallhaven.cc/w/{id}","purity":"{purity}","dimension_x":1920,
            "dimension_y":1080,"path":"{path}","thumbs":{{"small":"https://th.wallhaven.cc/small/a.jpg"}}}}"#
        )
    }

    #[test]
    fn unsafe_entries_are_dropped() {
        let json = format!(
            r#"{{"data":[{},{},{},{},{}],"meta":{{"current_page":1,"last_page":3}}}}"#,
            entry("abc123", "sfw", "https://w.wallhaven.cc/full/ab/wallhaven-abc123.jpg"),
            entry("nsfw01", "nsfw", "https://w.wallhaven.cc/full/a.jpg"),
            entry("evil01", "sfw", "https://evil.com/a.jpg"),
            entry("../../x", "sfw", "https://w.wallhaven.cc/full/a.jpg"),
            entry("exe001", "sfw", "https://w.wallhaven.cc/full/a.exe"),
        );
        let page = parse(json.as_bytes()).unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].file_name(), "wallhaven-abc123.jpg");
        assert_eq!(page.items[0].size, (1920, 1080));
        assert!(page.more);
    }

    #[test]
    fn garbage_is_an_error_not_an_empty_page() {
        assert_eq!(parse(b"<html>"), None);
        assert_eq!(parse(br#"{"data":[],"meta":{"current_page":1,"last_page":1}}"#).unwrap().items, []);
    }

    #[test]
    fn catalog_filters_by_category_and_text() {
        let json = br#"[{"id":"aurora","title":"Kuzey","category":"nature","size":[1920,1080],
            "full":"https://github.com/umutlab/UMTDesk/releases/download/c/aurora.mp4",
            "thumb":"https://github.com/umutlab/UMTDesk/releases/download/c/aurora.jpg",
            "source":"https://github.com/umutlab/UMTDesk","sha256":"ab"},
            {"id":"bad","title":"x","category":"nature","size":[1,1],"full":"http://a/b.mp4","thumb":"","source":"","sha256":""}]"#;
        assert_eq!(filter_catalog(json, None, "").len(), 1);
        assert_eq!(filter_catalog(json, Some(Category::Nature), "KUZ")[0].file_name(), "aurora.mp4");
        assert!(filter_catalog(json, Some(Category::Cars), "").is_empty());
        assert!(filter_catalog(json, None, "yok").is_empty());
    }

    #[test]
    fn the_shipped_catalog_is_valid() {
        let raw: Vec<serde_json::Value> =
            serde_json::from_slice(include_bytes!("../assets/catalog.json")).unwrap();
        assert_eq!(catalog(None, "").len(), raw.len());
    }
}
