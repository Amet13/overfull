//! `git-remote.ts`: owners of the project's git remotes and `user.name` values, read from the
//! repository's config file. No git command runs: a repository's own config can make git run
//! programs (`core.fsmonitor`), and the project may not be the user's.

use crate::jspath::{is_absolute, join, resolve};
use overfull_venue::USER_HOSTS;
use regex::Regex;
use std::fs;
use std::io::Read;
use std::sync::LazyLock;

const MAX_CONFIG_BYTES: u64 = 1_000_000;
const MAX_LEVELS: usize = 40;

fn re(p: &str) -> Regex {
    Regex::new(p).expect("valid regex")
}

/// A small regular file's text, or `None` (missing, a folder, too large, not UTF-8 is lossy).
fn read_small(path: &str) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let meta = f.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX_CONFIG_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn is_directory(path: &str) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_dir())
}

static GITDIR: LazyLock<Regex> = LazyLock::new(|| re(r"(?m)^gitdir:(.*)$"));

/// JavaScript's `trim()` (Unicode white space and line terminators).
fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

fn parent_of(d: &str) -> String {
    crate::jspath::dirname(d)
}

/// The `config` text of the git repository that holds `root`.
fn git_config_text(root: &str) -> Option<String> {
    let mut d = resolve(root, ".");
    for _ in 0..MAX_LEVELS {
        let dot_git = join(&d, ".git");
        let pointer = read_small(&dot_git);
        let mut git_dir: Option<String> = None;
        if let Some(p) = pointer {
            let target = GITDIR
                .captures(&p)
                .and_then(|c| c.get(1))
                .map(|m| js_trim(m.as_str()).to_string())
                .filter(|t| !t.is_empty())?;
            git_dir = Some(if is_absolute(&target) {
                target
            } else {
                resolve(&d, &target)
            });
        } else if is_directory(&dot_git) {
            git_dir = Some(dot_git);
        }
        if let Some(mut dir) = git_dir {
            if let Some(common) = read_small(&join(&dir, "commondir"))
                .map(|c| js_trim(&c).to_string())
                .filter(|c| !c.is_empty())
            {
                dir = if is_absolute(&common) {
                    common
                } else {
                    resolve(&dir, &common)
                };
            }
            return read_small(&join(&dir, "config"));
        }
        let parent = parent_of(&d);
        if parent == d {
            return None;
        }
        d = parent;
    }
    None
}

static SCP: LazyLock<Regex> = LazyLock::new(|| re(r"^(?:[^@/\s]+@)?([^:/\s]{2,}):/?([^/\s]+)/"));

/// Host and owner of a remote URL: scp-like `git@host:owner/repo` or a URL.
#[must_use]
pub fn remote_owner(url: &str) -> Option<(String, String)> {
    if !url.contains("://") {
        let c = SCP.captures(url)?;
        return Some((c[1].to_lowercase(), c[2].to_string()));
    }
    let u = url::Url::parse(url).ok()?;
    let owner = u.path().split('/').find(|s| !s.is_empty())?.to_string();
    let host = u.host_str()?.to_lowercase();
    Some((host, owner))
}

static SECTION: LazyLock<Regex> = LazyLock::new(|| re(r"^\s*\[([^\]]*)\]"));
static REMOTE_SECTION: LazyLock<Regex> = LazyLock::new(|| re(r#"^remote\s+""#));
static URL_LINE: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?i)^\s*(?:push)?url\s*=\s*"?([^"\s]+)"?\s*$"#));
static NAME_LINE: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?i)^\s*name\s*=\s*"?([^"\r\n]+?)"?\s*$"#));

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l))
}

/// Owners of the project's git remotes on GitHub, GitLab or Bitbucket.
#[must_use]
pub fn git_remote_owners(root: &str) -> Vec<String> {
    let Some(text) = git_config_text(root) else {
        return Vec::new();
    };
    let mut owners: Vec<String> = Vec::new();
    let mut in_remote = false;
    for line in lines(&text) {
        if let Some(s) = SECTION.captures(line) {
            in_remote = REMOTE_SECTION.is_match(js_trim(&s[1]));
            continue;
        }
        if !in_remote {
            continue;
        }
        let Some(url) = URL_LINE.captures(line).map(|c| c[1].to_string()) else {
            continue;
        };
        if let Some((host, owner)) = remote_owner(&url) {
            let bare = host.strip_prefix("www.").unwrap_or(&host);
            if USER_HOSTS.contains(&bare) && !owners.contains(&owner) {
                owners.push(owner);
            }
        }
    }
    owners
}

/// `user.name` values in the repository's own config file (no git command runs).
#[must_use]
pub fn git_user_names(root: &str) -> Vec<String> {
    let Some(text) = git_config_text(root) else {
        return Vec::new();
    };
    let mut names: Vec<String> = Vec::new();
    let mut in_user = false;
    for line in lines(&text) {
        if let Some(s) = SECTION.captures(line) {
            in_user = js_trim(&s[1]).to_lowercase() == "user";
            continue;
        }
        if !in_user {
            continue;
        }
        if let Some(m) = NAME_LINE.captures(line) {
            let n = m[1].to_string();
            if !names.contains(&n) {
                names.push(n);
            }
        }
    }
    names
}
