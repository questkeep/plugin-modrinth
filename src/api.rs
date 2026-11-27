//! The Modrinth API (<https://docs.modrinth.com/api/>): the answers the plugin reads and what
//! Questkeep gets from them (metadata, news, images). No SDK calls in here, so the conversions
//! are tested natively against recorded answers; `lib.rs` sends the requests.
//!
//! - `GET /v2/project/{id}`: title, summary, body, categories, loaders, dates, links, icon,
//!   gallery.
//! - `GET /v3/organization/{id}` (projects of an organization) or `GET /v2/project/{id}/members`
//!   (the owner): who made it.
//! - `GET /v2/project/{id}/version`: the versions, newest first, with their changelogs (the news).

use chrono::DateTime;
use questkeep_plugin_sdk::model::{GameLink, GameMetadata, GameNews, NewsItem};
use serde::Deserialize;

pub const API: &str = "https://api.modrinth.com";
pub const SITE: &str = "https://modrinth.com";
/// How many versions become news items.
pub const NEWS_ITEMS: usize = 8;
/// The longest news snippet, in characters.
pub const SNIPPET_CHARS: usize = 300;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Project {
    pub id: String,
    pub slug: String,
    pub project_type: String,
    pub title: String,
    pub description: String,
    pub body: String,
    pub categories: Vec<String>,
    pub additional_categories: Vec<String>,
    pub loaders: Vec<String>,
    pub published: Option<String>,
    pub organization: Option<String>,
    pub license: Option<License>,
    pub icon_url: Option<String>,
    pub issues_url: Option<String>,
    pub source_url: Option<String>,
    pub wiki_url: Option<String>,
    pub discord_url: Option<String>,
    pub donation_urls: Vec<Donation>,
    pub gallery: Vec<GalleryImage>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct License {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Donation {
    pub platform: String,
    pub url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct GalleryImage {
    pub url: String,
    pub raw_url: Option<String>,
    pub featured: bool,
    pub ordering: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Member {
    pub role: String,
    pub is_owner: Option<bool>,
    pub user: User,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct User {
    pub username: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Organization {
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Version {
    pub id: String,
    pub name: String,
    pub version_number: String,
    pub changelog: Option<String>,
    pub date_published: String,
}

/// A Modrinth id or slug as one URL path segment: letters, digits, `-` and `_` only.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn project_url(id: &str) -> String {
    format!("{API}/v2/project/{id}")
}

pub fn members_url(id: &str) -> String {
    format!("{API}/v2/project/{id}/members")
}

pub fn organization_url(id: &str) -> String {
    format!("{API}/v3/organization/{id}")
}

pub fn versions_url(id: &str) -> String {
    format!("{API}/v2/project/{id}/version")
}

impl Project {
    /// The project's page on modrinth.com.
    pub fn page(&self) -> String {
        let kind = if self.project_type.is_empty() {
            "project"
        } else {
            &self.project_type
        };
        let slug = if self.slug.is_empty() {
            &self.id
        } else {
            &self.slug
        };
        format!("{SITE}/{kind}/{slug}")
    }

    /// The wide images, best first: the featured one, then the gallery in its order (full size).
    pub fn backgrounds(&self) -> Vec<String> {
        let mut images: Vec<&GalleryImage> = self.gallery.iter().collect();
        images.sort_by_key(|i| (!i.featured, i.ordering));
        images
            .into_iter()
            .map(|i| i.raw_url.clone().unwrap_or_else(|| i.url.clone()))
            .filter(|u| u.starts_with("https://"))
            .collect()
    }

    pub fn icon(&self) -> Option<String> {
        self.icon_url.clone().filter(|u| u.starts_with("https://"))
    }

    fn links(&self) -> Vec<GameLink> {
        let mut links = vec![GameLink::new("Modrinth", self.page())];
        let mut add = |name: &str, url: &Option<String>| {
            if let Some(url) = url
                .as_deref()
                .map(str::trim)
                .filter(|u| u.starts_with("https://"))
            {
                links.push(GameLink::new(name, url));
            }
        };
        add("Source code", &self.source_url);
        add("Issues", &self.issues_url);
        add("Wiki", &self.wiki_url);
        add("Discord", &self.discord_url);
        for donation in &self.donation_urls {
            let name = match donation.platform.as_str() {
                "" | "other" => "Donate".to_string(),
                platform => format!("Donate ({})", title_case(platform)),
            };
            add(&name, &Some(donation.url.clone()));
        }
        links
    }

    /// What Questkeep shows about the modpack. `developers`: who made it (see [`developers`]).
    pub fn metadata(&self, developers: Vec<String>) -> GameMetadata {
        let summary = self.description.trim();
        let body = plain_text(&self.body);
        let description = match (summary.is_empty(), body.is_empty()) {
            (true, true) => None,
            (false, true) => Some(summary.to_string()),
            (true, false) => Some(body),
            (false, false) if body.starts_with(summary) => Some(body),
            (false, false) => Some(format!("{summary}\n\n{body}")),
        };
        let mut tags: Vec<String> = self.loaders.iter().map(|l| loader_name(l)).collect();
        tags.extend(self.additional_categories.iter().map(|c| title_case(c)));
        if let Some(license) = &self.license
            && !license.name.trim().is_empty()
        {
            tags.push(format!("License: {}", license.name.trim()));
        }
        GameMetadata {
            description,
            release_date: self
                .published
                .as_deref()
                .and_then(|d| d.get(..10))
                .map(str::to_string),
            developers,
            genres: self.categories.iter().map(|c| title_case(c)).collect(),
            tags,
            links: self.links(),
            ..GameMetadata::default()
        }
    }
}

/// Who made the project: the organization's name, else the owners among the members, else the
/// first member.
pub fn developers(organization: Option<&Organization>, members: &[Member]) -> Vec<String> {
    if let Some(name) = organization
        .map(|o| o.name.trim())
        .filter(|n| !n.is_empty())
    {
        return vec![name.to_string()];
    }
    let owners: Vec<String> = members
        .iter()
        .filter(|m| m.is_owner == Some(true) || m.role.eq_ignore_ascii_case("owner"))
        .map(|m| m.user.username.clone())
        .filter(|n| !n.is_empty())
        .collect();
    if !owners.is_empty() {
        return owners;
    }
    members
        .iter()
        .map(|m| m.user.username.clone())
        .find(|n| !n.is_empty())
        .into_iter()
        .collect()
}

/// The newest versions as news.
pub fn news(project: &Project, versions: &[Version]) -> GameNews {
    let mut sorted: Vec<&Version> = versions.iter().collect();
    sorted.sort_by(|a, b| b.date_published.cmp(&a.date_published));
    let items = sorted
        .into_iter()
        .take(NEWS_ITEMS)
        .map(|v| {
            let title = if v.name.trim().is_empty() {
                v.version_number.clone()
            } else {
                v.name.trim().to_string()
            };
            NewsItem {
                title,
                url: format!("{}/version/{}", project.page(), v.id),
                date: DateTime::parse_from_rfc3339(&v.date_published)
                    .ok()
                    .map(|d| d.timestamp()),
                source: "Modrinth".into(),
                snippet: snippet(&plain_text(v.changelog.as_deref().unwrap_or_default())),
                image: None,
            }
        })
        .collect();
    GameNews {
        items,
        all_url: Some(format!("{}/changelog", project.page())),
    }
}

/// `kitchen-sink` -> `Kitchen Sink`.
pub fn title_case(slug: &str) -> String {
    slug.split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A loader's display name (`neoforge` -> `NeoForge`).
pub fn loader_name(loader: &str) -> String {
    match loader {
        "neoforge" => "NeoForge".into(),
        "quilt" => "Quilt".into(),
        "fabric" => "Fabric".into(),
        "forge" => "Forge".into(),
        other => title_case(other),
    }
}

/// At most [`SNIPPET_CHARS`] characters, cut at a word with `…`.
pub fn snippet(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= SNIPPET_CHARS {
        return text;
    }
    let cut: String = text.chars().take(SNIPPET_CHARS).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
    format!("{}…", cut.trim_end_matches([',', '.', ';', ':']))
}

/// Markdown with embedded HTML (as Modrinth stores descriptions and changelogs) as plain text:
/// tags, images and markup removed, links reduced to their text, list items as `•` lines.
pub fn plain_text(markdown: &str) -> String {
    let html = strip_html(markdown);
    let mut lines: Vec<String> = Vec::new();
    for line in html.lines() {
        let mut line = line.trim();
        if line
            .chars()
            .all(|c| matches!(c, '-' | '*' | '_' | '=' | ' '))
            && line.len() >= 3
        {
            line = "";
        }
        let line = line.trim_start_matches('#').trim_start();
        let line = line.trim_start_matches('>').trim_start();
        let line = match line
            .strip_prefix("* ")
            .or(line.strip_prefix("- "))
            .or(line.strip_prefix("+ "))
        {
            Some(item) => format!("• {}", inline(item).trim()),
            None => inline(line),
        };
        let line = line.trim().to_string();
        if line.is_empty() && lines.last().is_none_or(|l| l.is_empty()) {
            continue;
        }
        lines.push(line);
    }
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

/// Inline markdown: images dropped, `[text](url)` as `text`, emphasis and code marks removed.
fn inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('[') {
        let image = start > 0 && rest.as_bytes()[start - 1] == b'!';
        let close = rest[start..].find("](").map(|i| start + i);
        let end = close.and_then(|c| rest[c..].find(')').map(|i| c + i));
        match (close, end) {
            (Some(close), Some(end)) => {
                out.push_str(&rest[..if image { start - 1 } else { start }]);
                if !image {
                    out.push_str(&rest[start + 1..close]);
                }
                rest = &rest[end + 1..];
            }
            _ => {
                out.push_str(&rest[..=start]);
                rest = &rest[start + 1..];
            }
        }
    }
    out.push_str(rest);
    out.replace("**", "")
        .replace("__", "")
        .replace("~~", "")
        .replace('`', "")
}

/// HTML tags removed (block ends become line breaks) and the common entities decoded.
fn strip_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let Some(len) = rest[start..].find('>') else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let tag = rest[start + 1..start + len].trim().to_ascii_lowercase();
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        if matches!(
            name.as_str(),
            "br" | "p" | "div" | "li" | "h1" | "h2" | "h3" | "h4" | "tr"
        ) {
            out.push('\n');
            if name == "li" && !tag.starts_with('/') {
                out.push_str("* ");
            }
        }
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    decode_entities(&out)
}

/// Named HTML entities seen in descriptions, besides the numeric ones.
const ENTITIES: [(&str, &str); 32] = [
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("nbsp", " "),
    ("ndash", "–"),
    ("mdash", "—"),
    ("hellip", "…"),
    ("lsquo", "‘"),
    ("rsquo", "’"),
    ("ldquo", "“"),
    ("rdquo", "”"),
    ("laquo", "«"),
    ("raquo", "»"),
    ("bull", "•"),
    ("middot", "·"),
    ("copy", "©"),
    ("reg", "®"),
    ("trade", "™"),
    ("deg", "°"),
    ("times", "×"),
    ("eacute", "é"),
    ("egrave", "è"),
    ("aacute", "á"),
    ("agrave", "à"),
    ("auml", "ä"),
    ("ouml", "ö"),
    ("uuml", "ü"),
    ("Auml", "Ä"),
    ("Ouml", "Ö"),
    ("Uuml", "Ü"),
];

/// `&eacute;`, `&#233;` and `&#xE9;` as characters; anything unknown stays as written.
fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest[1..].find(';').map(|i| i + 1).filter(|&i| i <= 10);
        let decoded = end.and_then(|end| {
            let name = &rest[1..end];
            let number = if let Some(hex) = name.strip_prefix("#x").or(name.strip_prefix("#X")) {
                u32::from_str_radix(hex, 16).ok()
            } else {
                name.strip_prefix('#').and_then(|d| d.parse().ok())
            };
            let text = match number {
                Some(n) => char::from_u32(n).map(String::from),
                None => ENTITIES
                    .iter()
                    .find(|(known, _)| *known == name)
                    .map(|(_, c)| (*c).to_string()),
            }?;
            Some((text, end))
        });
        match decoded {
            Some((text, end)) => {
                out.push_str(&text);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        serde_json::from_str(
            r#"{
              "id": "5FFgwNNP", "slug": "cobblemon-fabric", "project_type": "modpack",
              "title": "Cobblemon Official Modpack [Fabric]",
              "description": "The official modpack of the Cobblemon mod, for Fabric!",
              "body": "<p><center><img src=\"https://x/banner.png\"/></center></p>\n## Features\n* **Pokémon** in [Minecraft](https://minecraft.net)\n* ![shot](https://x/s.png) Trainers &amp; more\n\n---\n",
              "published": "2022-11-28T05:06:55.254214Z",
              "categories": ["adventure", "multiplayer"], "additional_categories": ["optimization"],
              "loaders": ["fabric"], "organization": "xDVugH2u",
              "license": {"id": "MPL-2.0", "name": "Mozilla Public License 2.0", "url": null},
              "icon_url": "https://cdn.modrinth.com/data/5FFgwNNP/icon.png",
              "issues_url": "https://gitlab.com/cable-mc/cobblemon/-/issues",
              "source_url": "https://gitlab.com/cable-mc/cobblemon", "wiki_url": null,
              "discord_url": "https://discord.gg/cobblemon",
              "donation_urls": [{"id": "ko-fi", "platform": "ko-fi", "url": "https://ko-fi.com/x"}],
              "gallery": [
                {"url": "https://cdn/a_350.webp", "raw_url": "https://cdn/a.png", "featured": false, "ordering": 2},
                {"url": "https://cdn/b_350.webp", "raw_url": "https://cdn/b.png", "featured": false, "ordering": 1},
                {"url": "https://cdn/c_350.webp", "raw_url": null, "featured": true, "ordering": 9}
              ],
              "unknown": 1
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn metadata_from_a_project() {
        let p = project();
        assert_eq!(p.page(), "https://modrinth.com/modpack/cobblemon-fabric");
        let m = p.metadata(vec!["Cobblemon".into()]);
        let description = m.description.unwrap();
        assert!(
            description.starts_with(
                "The official modpack of the Cobblemon mod, for Fabric!\n\nFeatures\n"
            )
        );
        assert!(description.contains("• Pokémon in Minecraft"));
        assert!(description.contains("• Trainers & more"));
        assert!(!description.contains("http"), "{description}");
        assert_eq!(m.release_date.as_deref(), Some("2022-11-28"));
        assert_eq!(m.developers, ["Cobblemon"]);
        assert_eq!(m.genres, ["Adventure", "Multiplayer"]);
        assert_eq!(
            m.tags,
            [
                "Fabric",
                "Optimization",
                "License: Mozilla Public License 2.0"
            ]
        );
        let names: Vec<&str> = m.links.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Modrinth",
                "Source code",
                "Issues",
                "Discord",
                "Donate (Ko Fi)"
            ]
        );
    }

    #[test]
    fn images_of_a_project() {
        let p = project();
        assert_eq!(
            p.backgrounds(),
            [
                "https://cdn/c_350.webp",
                "https://cdn/b.png",
                "https://cdn/a.png"
            ]
        );
        assert_eq!(
            p.icon().as_deref(),
            Some("https://cdn.modrinth.com/data/5FFgwNNP/icon.png")
        );
        let bare = Project {
            id: "abc".into(),
            icon_url: Some("http://insecure".into()),
            ..Project::default()
        };
        assert_eq!(bare.page(), "https://modrinth.com/project/abc");
        assert!(bare.icon().is_none());
        assert!(bare.metadata(Vec::new()).description.is_none());
    }

    #[test]
    fn who_made_it() {
        let members: Vec<Member> = serde_json::from_str(
            r#"[{"role": "Artist", "user": {"username": "a"}},
                {"role": "Owner", "user": {"username": "b"}}]"#,
        )
        .unwrap();
        let org = Organization {
            name: "Cobblemon".into(),
        };
        assert_eq!(developers(Some(&org), &members), ["Cobblemon"]);
        assert_eq!(developers(None, &members), ["b"]);
        assert_eq!(developers(None, &members[..1]), ["a"]);
        assert!(developers(None, &[]).is_empty());
    }

    #[test]
    fn versions_become_news() {
        let versions: Vec<Version> = serde_json::from_str(
            r#"[{"id": "old", "name": "1.8.3", "version_number": "1.8.3",
                 "changelog": "Updated", "date_published": "2026-10-25T01:12:58.086208Z"},
                {"id": "YQpPe5Iu", "name": " ", "version_number": "1.8.4",
                 "changelog": "Updated to Cobblemon 1.8.4\n\nUpdated Mods:\n* JEI",
                 "date_published": "2026-10-27T10:50:23.895974Z"}]"#,
        )
        .unwrap();
        let news = news(&project(), &versions);
        assert_eq!(news.items.len(), 2);
        let first = &news.items[0];
        assert_eq!(first.title, "1.8.4");
        assert_eq!(
            first.url,
            "https://modrinth.com/modpack/cobblemon-fabric/version/YQpPe5Iu"
        );
        assert_eq!(
            first.snippet,
            "Updated to Cobblemon 1.8.4 Updated Mods: • JEI"
        );
        // 2026-10-27T10:50:23Z
        assert_eq!(first.date, Some(1_793_098_223));
        assert_eq!(
            news.all_url.as_deref(),
            Some("https://modrinth.com/modpack/cobblemon-fabric/changelog")
        );
    }

    #[test]
    fn helpers() {
        assert!(valid_id("5FFgwNNP") && valid_id("cobblemon-fabric"));
        assert!(!valid_id("") && !valid_id("../x") && !valid_id("a b"));
        assert_eq!(title_case("kitchen-sink"), "Kitchen Sink");
        assert_eq!(loader_name("neoforge"), "NeoForge");
        let long = "word ".repeat(100);
        let cut = snippet(&long);
        assert!(cut.ends_with('…') && cut.chars().count() <= SNIPPET_CHARS + 1);
        assert_eq!(plain_text("a<br>b &lt;3"), "a\nb <3");
        assert_eq!(plain_text("[unclosed link"), "[unclosed link");
        assert_eq!(
            plain_text("Pok&eacute;mon &#233;&#xE9; &amp;lt; R&D &unknown; &"),
            "Pokémon éé &lt; R&D &unknown; &"
        );
    }
}
