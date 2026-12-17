//! Facts for the selected comparison. No checkout, fetch, or review publication.
use crate::reviews::{self, Source, git};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path, process::Command};

#[cfg(test)]
mod tests;

#[derive(Deserialize)]
pub(crate) struct Selection {
    branch: String,
    base: String,
    head: String,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileStats {
    added: usize,
    removed: usize,
    generated: Option<bool>,
    // Counts of net changed lines, not the sum of intermediate patches.
    by_commit: BTreeMap<String, usize>,
    shared: usize,
    contributors: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Details {
    files: BTreeMap<String, FileStats>,
    workspaces: BTreeMap<String, String>,
    linked_issue: Option<String>,
    commits: usize,
    attributed: bool,
}

#[derive(Clone, Copy)]
struct Span {
    start: usize,
    len: usize,
}
impl Span {
    fn parse(field: &str) -> Option<Self> {
        let coordinates = field.get(1..)?;
        let (start, len) = coordinates.split_once(',').unwrap_or((coordinates, "1"));
        let len = len.parse().ok()?;
        // Empty Git spans name the line *before* an insertion/deletion.
        Some(Self {
            start: start
                .parse::<usize>()
                .ok()?
                .checked_sub(usize::from(len > 0))?,
            len,
        })
    }
    fn end(self) -> usize {
        self.start + self.len
    }
}
type Hunks = Vec<[Span; 2]>;
type Patch = BTreeMap<String, Hunks>;

fn patch(repo: &Path, base: &str, head: &str) -> Result<Patch, String> {
    let bytes = git(
        repo,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--inter-hunk-context=0",
            "-U0",
            "--numstat",
            "-z",
            "-p",
            base,
            head,
            "--",
        ],
    )?;
    if bytes.is_empty() {
        return Ok(Patch::new());
    }
    // The NUL-delimited numstat prefix gives exact paths (including tabs and
    // newlines) in the same order as the patches. Never parse quoted headers.
    let invalid = "Unexpected Git patch format";
    let split = bytes.windows(2).position(|w| w == [0, 0]).ok_or(invalid)?;
    let mut paths = bytes[..split].split(|b| *b == 0).map(|row| {
        let mut fields = std::str::from_utf8(row).ok()?.splitn(3, '\t');
        Some((fields.next()?, fields.next()?, fields.next()?))
    });
    let mut files = Patch::new();
    let mut hunks = None;
    for line in bytes[split + 2..].split(|b| *b == b'\n') {
        if line.starts_with(b"diff --git ") {
            let (added, _, path) = paths.next().flatten().ok_or(invalid)?;
            hunks = if added == "-" {
                None
            } else {
                Some(files.entry(path.to_owned()).or_default())
            };
        } else if let Some(header) = line.strip_prefix(b"@@ ") {
            let mut fields = header
                .split(|b| *b == b' ')
                .take(2)
                .map(|b| Span::parse(std::str::from_utf8(b).ok()?));
            hunks.as_deref_mut().ok_or(invalid)?.push([
                fields.next().flatten().ok_or(invalid)?,
                fields.next().flatten().ok_or(invalid)?,
            ]);
        }
    }
    if paths.next().is_some() {
        return Err(invalid.into());
    }
    Ok(files)
}

// Trace a removed line forward from the base to its first deletion, or an
// added line backward from the head to its last introduction. Between hunks
// only the cumulative offset changes. Edits that cancel out are not counted.
fn owner(line: usize, side: usize, history: &[(String, Patch)], path: &str) -> Option<usize> {
    let mut position = line;
    for n in 0..history.len() {
        let index = if side == 0 { n } else { history.len() - 1 - n };
        let Some(hunks) = history[index].1.get(path) else {
            continue;
        };
        let count = hunks.partition_point(|h| h[side].start <= position);
        if count == 0 {
            continue;
        }
        let h = hunks[count - 1];
        if position < h[side].end() {
            return Some(index);
        }
        position = position - h[side].end() + h[1 - side].end();
    }
    None
}

fn attributes(repo: &Path, head: &str, paths: &[&str]) -> BTreeMap<String, bool> {
    let mut result = BTreeMap::new();
    for chunk in paths.chunks(100) {
        let mut args = vec![
            "check-attr",
            "--source",
            head,
            "-z",
            "linguist-generated",
            "--",
        ];
        args.extend_from_slice(chunk);
        let Ok(data) = git(repo, &args) else { continue };
        let fields: Vec<_> = data.split(|b| *b == 0).collect();
        for row in fields.chunks_exact(3) {
            let generated = match row[2] {
                b"set" | b"true" => true,
                b"unset" | b"false" => false,
                _ => continue,
            };
            if let Ok(path) = std::str::from_utf8(row[0]) {
                result.insert(path.to_owned(), generated);
            }
        }
    }
    result
}

fn workspaces(repo: &Path, head: &str) -> BTreeMap<String, String> {
    // Only infer a workspace for a team if local documentation is unambiguous.
    let mut teams = BTreeMap::new();
    let Ok(output) = git(
        repo,
        &[
            "grep",
            "--no-color",
            "--no-textconv",
            "-IhoE",
            "https://linear[.]app/[a-zA-Z0-9_-]+/issue/[A-Z][A-Z0-9]*-[0-9]+",
            head,
            "--",
            "*.md",
        ],
    ) else {
        return teams;
    };
    for url in String::from_utf8_lossy(&output).lines() {
        let Some((workspace, key)) = url
            .strip_prefix("https://linear.app/")
            .and_then(|s| s.split_once("/issue/"))
        else {
            continue;
        };
        let Some((team, _)) = key.split_once('-') else {
            continue;
        };
        let entry = teams
            .entry(team.to_owned())
            .or_insert_with(|| workspace.to_owned());
        if entry != workspace {
            entry.clear();
        }
    }
    teams.retain(|_, v| !v.is_empty());
    teams
}

fn details(source: &Source, trace: bool) -> Result<Details, String> {
    let Source {
        repo, base, head, ..
    } = source;
    if [base, head]
        .iter()
        .any(|sha| !matches!(sha.len(), 40 | 64) || !sha.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("Invalid snapshot revisions".into());
    }
    let net = patch(repo, base, head)?;
    let attrs = attributes(
        repo,
        head,
        &net.keys().map(String::as_str).collect::<Vec<_>>(),
    );
    let history = git(
        repo,
        &[
            "rev-list",
            "--first-parent",
            "--reverse",
            &format!("{base}..{head}"),
            "--",
        ],
    )?;
    let ids = std::str::from_utf8(&history)
        .map_err(|_| "Invalid commit list")?
        .lines()
        .collect::<Vec<_>>();
    let mut patches = Vec::new();
    let mut previous = base.as_str();
    if trace && ids.len() > 1 {
        for &sha in &ids {
            patches.push((sha.to_owned(), patch(repo, previous, sha)?));
            previous = sha;
        }
    }
    let attributed = trace;
    let mut files = BTreeMap::new();
    for (path, hunks) in net {
        let mut stats = FileStats {
            generated: attrs.get(&path).copied(),
            ..Default::default()
        };
        let mut counts = vec![0; patches.len()];
        for hunk in hunks {
            stats.removed += hunk[0].len;
            stats.added += hunk[1].len;
            if patches.is_empty() {
                continue;
            }
            for (side, span) in hunk.into_iter().enumerate() {
                for line in span.start..span.end() {
                    if let Some(i) = owner(line, side, &patches, &path) {
                        counts[i] += 1;
                    } else {
                        // Repeated text can align differently in a combined diff.
                        stats.shared += 1;
                    }
                }
            }
        }
        if ids.len() == 1 {
            stats
                .by_commit
                .insert(head.clone(), stats.added + stats.removed);
        }
        for (i, count) in counts.into_iter().enumerate().filter(|(_, n)| *n > 0) {
            stats.by_commit.insert(patches[i].0.clone(), count);
        }
        if stats.shared > 0 {
            stats.contributors = patches
                .iter()
                .filter(|(_, p)| p.contains_key(&path))
                .map(|(sha, _)| sha.clone())
                .collect();
        }
        files.insert(path, stats);
    }
    Ok(Details {
        files,
        commits: ids.len(),
        attributed,
        workspaces: workspaces(repo, head),
        linked_issue: None,
    })
}

#[tauri::command]
pub(crate) async fn change_details(
    id: String,
    selection: Option<Selection>,
    trace: bool,
) -> Result<Details, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = reviews::root()?;
        let origin = reviews::read_request(&root, &id)?;
        let linked = if selection.is_none() {
            crate::linked_context::linear_issue(&root, &origin)?
        } else {
            None
        };
        let source = match selection {
            Some(s) => crate::stacks::resolve_range(&origin.source, &s.branch, &s.base, &s.head)?,
            None => origin.source,
        };
        let mut result = details(&source, trace)?;
        if let Some((issue, workspace)) = linked
            && let Some((team, _)) = issue.split_once('-')
        {
            result.workspaces.insert(team.into(), workspace);
            result.linked_issue = Some(issue);
        }
        Ok(result)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn fresh(source: &Source) -> Option<bool> {
    if source.head.starts_with(&source.head_ref) {
        return None;
    }
    for (name, sha) in [
        (&source.head_ref, &source.head),
        (&source.base_ref, &source.base),
    ] {
        if name == sha {
            continue;
        }
        let current = reviews::revision(&source.repo, name).ok()?;
        if current != *sha {
            return Some(false);
        }
    }
    Some(true)
}

#[tauri::command]
pub(crate) async fn review_freshness(id: String) -> Result<Option<bool>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let source = reviews::read_request(&reviews::root()?, &id)?.source;
        Ok(fresh(&source))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn issue_url(workspace: &str, issue: &str) -> Result<String, String> {
    let (team, number) = issue.split_once('-').ok_or("Invalid issue key")?;
    if workspace.is_empty()
        || !workspace
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        || team.is_empty()
        || !team
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        || number.is_empty()
        || !number.bytes().all(|c| c.is_ascii_digit())
    {
        return Err("Invalid Linear workspace or issue key".into());
    }
    Ok(format!("https://linear.app/{workspace}/issue/{issue}"))
}

#[tauri::command]
pub(crate) async fn open_linear_issue(workspace: String, issue: String) -> Result<(), String> {
    let url = issue_url(&workspace, &issue)?;
    tauri::async_runtime::spawn_blocking(move || {
        let status = Command::new(if cfg!(target_os = "macos") {
            "/usr/bin/open"
        } else {
            "xdg-open"
        })
        .arg(url)
        .status()
        .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("Could not open Linear".into());
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
