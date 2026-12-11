// Recent visits for the start page (compat round 7 stage 5): the last pages
// a person opened in mb-shell, newest first, kept in a small text file in
// the user's data folder. Only the embedder that asks for it records — the
// agent browser (mb-mcp) never sets a store, so its runs leave no history
// and its observations never depend on this file.
//
// The file is one visit per line, `URL<TAB>title`. Any read or write failure
// means "no history" (Robustness rule 1 in spirit: the start page must come
// up whatever the disk says).

use std::path::{Path, PathBuf};

/// How many visits the file keeps (the start page shows fewer).
pub const KEEP: usize = 20;
/// Longest title kept, in characters.
const MAX_TITLE_CHARS: usize = 120;
/// Longest URL kept, in bytes — longer ones are not recorded.
const MAX_URL_LEN: usize = 2048;
/// Biggest file read back; a bigger one reads as empty.
const MAX_FILE_LEN: u64 = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentEntry {
    pub url: String,
    pub title: String,
}

/// The file the visits live in.
#[derive(Clone, Debug)]
pub struct RecentStore {
    path: PathBuf,
}

impl RecentStore {
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// `$MB_DATA_DIR/recent.tsv`, else the platform's user data folder:
    /// `~/Library/Application Support/mini-browser` (macOS),
    /// `$XDG_DATA_HOME/mini-browser` or `~/.local/share/mini-browser`
    /// (other Unix), `%APPDATA%\mini-browser` (Windows).
    pub fn default_location() -> Option<Self> {
        let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
        let dir = if let Some(dir) = var("MB_DATA_DIR") {
            PathBuf::from(dir)
        } else if cfg!(target_os = "macos") {
            PathBuf::from(var("HOME")?).join("Library/Application Support/mini-browser")
        } else if cfg!(windows) {
            PathBuf::from(var("APPDATA")?).join("mini-browser")
        } else if let Some(data) = var("XDG_DATA_HOME") {
            PathBuf::from(data).join("mini-browser")
        } else {
            PathBuf::from(var("HOME")?).join(".local/share/mini-browser")
        };
        Some(Self::at(dir.join("recent.tsv")))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The visits, newest first. Missing, unreadable or oversized → none.
    pub fn load(&self) -> Vec<RecentEntry> {
        let Ok(meta) = std::fs::metadata(&self.path) else {
            return Vec::new();
        };
        if meta.len() > MAX_FILE_LEN {
            return Vec::new();
        }
        std::fs::read_to_string(&self.path)
            .map(|text| parse(&text))
            .unwrap_or_default()
    }

    /// Puts `url` first (dropping its older line) and writes the file. Only
    /// `http(s)` URLs are kept; failures go to stderr and change nothing.
    pub fn record(&self, url: &str, title: &str) {
        let mut entries = self.load();
        if !push_visit(&mut entries, url, title) {
            return;
        }
        if let Err(error) = self.write(&entries) {
            eprintln!("[recent] could not save {}: {error}", self.path.display());
        }
    }

    // Write beside the file, then rename over it: a crash mid-write leaves
    // the old list, not half of one.
    fn write(&self, entries: &[RecentEntry]) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("tsv.tmp");
        std::fs::write(&tmp, serialize(entries))?;
        std::fs::rename(&tmp, &self.path)
    }
}

/// Puts a visit at the front of `entries` (newest first, one line per URL,
/// at most [`KEEP`]). False when the URL is not one to keep.
pub fn push_visit(entries: &mut Vec<RecentEntry>, url: &str, title: &str) -> bool {
    if !keeps(url) {
        return false;
    }
    entries.retain(|e| e.url != url);
    entries.insert(
        0,
        RecentEntry {
            url: url.to_string(),
            title: clean_title(title),
        },
    );
    entries.truncate(KEEP);
    true
}

fn keeps(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://"))
        && url.len() <= MAX_URL_LEN
        && !url.contains(['\t', '\n', '\r'])
}

// One line, collapsed whitespace, capped length.
fn clean_title(title: &str) -> String {
    let words: Vec<&str> = title.split_whitespace().collect();
    words.join(" ").chars().take(MAX_TITLE_CHARS).collect()
}

pub fn parse(text: &str) -> Vec<RecentEntry> {
    let mut entries = Vec::new();
    for line in text.lines() {
        let (url, title) = line.split_once('\t').unwrap_or((line, ""));
        if keeps(url) && !entries.iter().any(|e: &RecentEntry| e.url == url) {
            entries.push(RecentEntry {
                url: url.to_string(),
                title: clean_title(title),
            });
        }
        if entries.len() == KEEP {
            break;
        }
    }
    entries
}

pub fn serialize(entries: &[RecentEntry]) -> String {
    let mut out = String::new();
    for entry in entries {
        out.push_str(&entry.url);
        out.push('\t');
        out.push_str(&clean_title(&entry.title));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_visit_goes_first_once_and_the_list_is_capped() {
        let mut entries = Vec::new();
        assert!(push_visit(&mut entries, "https://a.test/", "A"));
        assert!(push_visit(&mut entries, "https://b.test/", "B"));
        assert!(push_visit(&mut entries, "https://a.test/", "A again"));
        assert_eq!(
            entries,
            vec![
                RecentEntry {
                    url: "https://a.test/".into(),
                    title: "A again".into()
                },
                RecentEntry {
                    url: "https://b.test/".into(),
                    title: "B".into()
                },
            ]
        );
        for i in 0..30 {
            push_visit(&mut entries, &format!("https://n{i}.test/"), "");
        }
        assert_eq!(entries.len(), KEEP);
        assert_eq!(entries[0].url, "https://n29.test/");
    }

    #[test]
    fn only_web_urls_and_clean_one_line_titles_are_kept() {
        let mut entries = Vec::new();
        assert!(!push_visit(&mut entries, "about:blank", "x"));
        assert!(!push_visit(&mut entries, "file:///etc/passwd", "x"));
        assert!(!push_visit(&mut entries, "https://a.test/\tx", "x"));
        assert!(push_visit(
            &mut entries,
            "http://a.test/",
            " Two\n\tlines  here "
        ));
        assert_eq!(entries[0].title, "Two lines here");
        assert!(push_visit(
            &mut entries,
            "http://b.test/",
            &"가".repeat(500)
        ));
        assert_eq!(entries[0].title.chars().count(), MAX_TITLE_CHARS);
    }

    #[test]
    fn the_file_round_trips_and_skips_bad_lines() {
        let entries =
            parse("https://a.test/\tA\nnot a url\tB\nhttps://b.test/\nhttps://a.test/\tdup\n");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].title, "");
        assert_eq!(parse(&serialize(&entries)), entries);
    }

    #[test]
    fn the_store_writes_and_reads_its_file() {
        let dir = std::env::temp_dir().join(format!("mb-recent-{}", std::process::id()));
        let store = RecentStore::at(dir.join("sub/recent.tsv"));
        assert!(store.load().is_empty());
        store.record("https://a.test/", "A");
        store.record("ftp://skip.test/", "no");
        store.record("https://b.test/", "B");
        let titles: Vec<String> = store.load().into_iter().map(|e| e.title).collect();
        assert_eq!(titles, ["B", "A"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
