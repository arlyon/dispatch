//! Local stack discovery. Provider metadata supplies order, never commit identities.
use crate::reviews::{self, ReviewSummary, Source, git};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    process::{Command, Stdio},
};

#[derive(Deserialize)]
struct Branch {
    #[serde(alias = "branch")]
    name: String,
    down: Option<Parent>,
    #[serde(alias = "pullRequest")]
    change: Option<Change>,
}
#[derive(Deserialize)]
struct Parent {
    name: String,
}
#[derive(Deserialize)]
struct Change {
    url: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GhFile {
    schema_version: u32,
    stacks: Vec<GhStack>,
}
#[derive(Deserialize)]
struct GhStack {
    trunk: Branch,
    branches: Vec<Branch>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Commit {
    head: String,
    subject: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Member {
    source: Source,
    commits: Vec<Commit>,
    number: Option<u64>,
    review_id: Option<String>,
}
#[derive(Serialize)]
pub(crate) struct Stack {
    position: usize,
    members: Vec<Member>,
}

#[cfg(test)]
mod tests;

fn spice(repo: &Path) -> Vec<Branch> {
    if git(
        repo,
        &["show-ref", "--verify", "--quiet", "refs/spice/data"],
    )
    .is_err()
    {
        return vec![];
    }
    let Ok(output) = Command::new("git-spice")
        .arg("-C")
        .arg(repo)
        .args([
            "log",
            "short",
            "--all",
            "--json",
            "--no-cr-status",
            "--no-cr-comments",
            "--no-prompt",
        ])
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(Stdio::null())
        .output()
    else {
        return vec![];
    };
    if !output.status.success() {
        return vec![];
    }
    serde_json::Deserializer::from_slice(&output.stdout)
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap_or_default()
}

// The local gh-stack registry works even when the selected branch isn't checked out.
// `gh stack view` only describes the current stack and can query GitHub.
fn github(repo: &Path) -> Option<GhFile> {
    let common = git(
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )
    .ok()?;
    let path = Path::new(std::str::from_utf8(&common).ok()?.trim()).join("gh-stack");
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 4_000_000 {
        return None;
    }
    let data: GhFile = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    (data.schema_version == 1).then_some(data)
}

// Spice emits unordered records. Walk to the trunk, then follow only unambiguous
// children: a sibling based on the same branch isn't the next PR.
fn chain<'a>(branches: &'a [Branch], name: &str) -> Option<(&'a str, Vec<&'a Branch>)> {
    let mut current = branches.iter().find(|b| b.name == name)?;
    let mut seen = HashSet::new();
    let mut members = vec![];
    while let Some(parent) = &current.down {
        if !seen.insert(&current.name) {
            return None;
        }
        members.push(current);
        current = branches.iter().find(|b| b.name == parent.name)?;
    }
    let trunk = current.name.as_str();
    members.reverse();
    loop {
        let last = members.last()?;
        let mut children = branches
            .iter()
            .filter(|b| b.down.as_ref().is_some_and(|d| d.name == last.name));
        let Some(next) = children.next() else { break };
        if children.next().is_some() {
            break;
        }
        members.push(next);
    }
    Some((trunk, members))
}

struct Registry {
    refs: HashMap<String, String>,
    spice: Vec<Branch>,
    gh: Option<GhFile>,
}
impl Registry {
    fn load(repo: &Path) -> Option<Self> {
        let bytes = git(
            repo,
            &[
                "for-each-ref",
                "--format=%(refname:strip=2) %(objectname)",
                "refs/heads/",
            ],
        )
        .ok()?;
        let refs = std::str::from_utf8(&bytes)
            .ok()?
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(k, v)| (k.into(), v.into()))
            .collect();
        Some(Self {
            refs,
            spice: spice(repo),
            gh: github(repo),
        })
    }
    fn resolve(
        &self,
        source: &Source,
        history: &mut HashMap<String, (String, Vec<Commit>)>,
    ) -> Option<Stack> {
        let name = source
            .head_ref
            .strip_prefix("refs/heads/")
            .unwrap_or(&source.head_ref);
        // Interior range endpoints use Git's first-parent branch~N notation.
        let name = name.split_once('~').map_or(name, |(branch, _)| branch);
        let name =
            if name == "HEAD" || (!self.refs.contains_key(name) && source.head.starts_with(name)) {
                let mut matching = self.refs.iter().filter(|(_, sha)| **sha == source.head);
                let (branch, _) = matching.next()?;
                if matching.next().is_some() {
                    return None;
                }
                branch.as_str()
            } else {
                name
            };
        if !source.head_ref.contains('~') && self.refs.get(name)? != &source.head {
            return None;
        }
        let (mut parent, branches) = chain(&self.spice, name).or_else(|| {
            let stack = self
                .gh
                .as_ref()?
                .stacks
                .iter()
                .find(|s| s.branches.iter().any(|b| b.name == name))?;
            Some((stack.trunk.name.as_str(), stack.branches.iter().collect()))
        })?;
        let mut members = vec![];
        for branch in branches {
            let Some(head) = self.refs.get(&branch.name) else {
                break;
            };
            let Some(previous) = self.refs.get(parent) else {
                break;
            };
            let key = format!("{previous}..{head}");
            if !history.contains_key(&key) {
                let Ok(bytes) = git(&source.repo, &["merge-base", previous, head]) else {
                    break;
                };
                let base = std::str::from_utf8(&bytes).ok()?.trim().to_owned();
                let commits = if &base == head {
                    vec![]
                } else {
                    first_parent(&source.repo, &base, head)?
                };
                history.insert(key.clone(), (base, commits));
            }
            let (base, commits) = history.get(&key)?;
            if base == head {
                continue;
            }
            members.push(Member {
                commits: commits.clone(),
                source: Source {
                    repo: source.repo.clone(),
                    base: base.clone(),
                    head: head.clone(),
                    base_ref: parent.into(),
                    head_ref: branch.name.clone(),
                    pr_url: None,
                },
                number: branch
                    .change
                    .as_ref()
                    .and_then(|c| c.url.rsplit('/').next()?.parse().ok()),
                review_id: None,
            });
            parent = &branch.name;
        }
        let position = members.iter().position(|m| m.source.head_ref == name)?;
        if !members[position]
            .commits
            .iter()
            .any(|c| c.head == source.head)
        {
            return None;
        }
        (members.len() > 1).then_some(Stack { position, members })
    }
}

// A merge is one selectable step against its first parent, not a second set of
// commits from the merged branch. Never invent a base for a truncated history.
fn first_parent(repo: &Path, base: &str, head: &str) -> Option<Vec<Commit>> {
    let bytes = git(
        repo,
        &[
            "log",
            "--first-parent",
            "--reverse",
            "--no-show-signature",
            "--format=%H %P%x09%s",
            &format!("{base}..{head}"),
            "--",
        ],
    )
    .ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let mut commits = Vec::new();
    let mut previous = base;
    for line in text.lines() {
        let (hashes, subject) = line.split_once('\t')?;
        let mut parts = hashes.split_whitespace();
        let sha = parts.next()?;
        if parts.next()? != previous {
            return None;
        }
        commits.push(Commit {
            head: sha.into(),
            subject: subject.into(),
        });
        previous = sha;
    }
    (previous == head).then_some(commits)
}

impl Stack {
    fn range(&self, branch: &str, base: &str, head: &str) -> Option<Source> {
        let mut started = false;
        let mut previous = None;
        for member in &self.members {
            let s = &member.source;
            if started && previous != Some(&s.base) {
                return None;
            }
            previous = Some(&s.base);
            for (index, commit) in member.commits.iter().enumerate() {
                started |= previous.is_some_and(|p| p == base);
                if started && commit.head == head && s.head_ref == branch {
                    if s.base == base && s.head == head {
                        return Some(s.clone());
                    }
                    let distance = member.commits.len() - 1 - index;
                    return Some(Source {
                        repo: s.repo.clone(),
                        base: base.into(),
                        head: head.into(),
                        base_ref: base.into(),
                        head_ref: if distance == 0 {
                            branch.to_owned()
                        } else {
                            format!("{branch}~{distance}")
                        },
                        pr_url: None,
                    });
                }
                previous = Some(&commit.head);
            }
        }
        None
    }
}

fn discover(reviews: &[ReviewSummary]) -> BTreeMap<String, Stack> {
    let mut registries = HashMap::new();
    let mut result = BTreeMap::new();
    for review in reviews.iter().filter(|r| r.source.pr_url.is_none()) {
        let repo = &review.source.repo;
        let (registry, history) = registries
            .entry(repo)
            .or_insert_with(|| (Registry::load(repo), HashMap::new()));
        let Some(mut stack) = registry
            .as_ref()
            .and_then(|r| r.resolve(&review.source, history))
        else {
            continue;
        };
        for member in &mut stack.members {
            let s = &member.source;
            member.review_id = reviews
                .iter()
                .filter(|r| {
                    r.source.repo == *repo
                        && r.source.pr_url.is_none()
                        && r.source.base == s.base
                        && r.source.head == s.head
                        && (r.source.head_ref == s.head_ref
                            || r.source.head_ref == "HEAD"
                            || r.source.head_ref == format!("refs/heads/{}", s.head_ref)
                            || r.source.head_ref == s.head)
                })
                .min_by_key(|r| (r.id != review.id, r.complete))
                .map(|r| r.id.clone());
        }
        result.insert(review.id.clone(), stack);
    }
    result
}

#[tauri::command]
pub(crate) async fn review_stacks() -> Result<BTreeMap<String, Stack>, String> {
    tauri::async_runtime::spawn_blocking(|| Ok(discover(&reviews::list(&reviews::root()?)?)))
        .await
        .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub(crate) struct RangeView {
    source: Source,
    identities: BTreeMap<String, String>,
    files: Vec<reviews::ReviewFile>,
}

pub(crate) fn resolve_range(
    origin: &Source,
    branch: &str,
    base: &str,
    head: &str,
) -> Result<Source, String> {
    if origin.pr_url.is_some() {
        return Err("Local review required".into());
    }
    Registry::load(&origin.repo)
        .and_then(|r| r.resolve(origin, &mut HashMap::new()))
        .and_then(|stack| stack.range(branch, base, head))
        .ok_or_else(|| "This range is no longer contiguous. Check the stack and try again.".into())
}

fn view(root: &Path, id: &str, branch: &str, base: &str, head: &str) -> Result<RangeView, String> {
    let origin = reviews::read_request(root, id)?;
    let source = resolve_range(&origin.source, branch, base, head)?;
    let files = reviews::range_files(&source.repo, &source.base, &source.head)?;
    let identities = reviews::patch_identities(&source, &files);
    Ok(RangeView {
        source,
        files,
        identities,
    })
}

mod anchors;
pub(crate) use anchors::validate_historical;

#[tauri::command]
pub(crate) async fn stack_comment(
    id: String,
    branch: String,
    base: String,
    head: String,
    comment: reviews::Comment,
) -> Result<reviews::Comment, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let request = reviews::read_request(&reviews::root()?, &id)?;
        let source = resolve_range(&request.source, &branch, &base, &head)?;
        anchors::map(&request, &source, comment)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn stack_view(
    id: String,
    branch: String,
    base: String,
    head: String,
) -> Result<RangeView, String> {
    tauri::async_runtime::spawn_blocking(move || {
        view(&reviews::root()?, &id, &branch, &base, &head)
    })
    .await
    .map_err(|e| e.to_string())?
}
