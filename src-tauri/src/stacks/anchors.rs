//! Map a displayed selection to its original request, never to a moving branch.
use super::{
    Source, first_parent, git,
    reviews::{self, Comment, ReviewRequest, Side},
};
use std::path::Path;

fn text(repo: &Path, commit: &str, path: &str) -> Result<String, String> {
    if path.is_empty() || path.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return Err("Invalid comment path".into());
    }
    let bytes = reviews::blob(repo, commit, path)?;
    if bytes.len() > 2_000_000 || bytes.contains(&0) {
        return Err("File has no text preview".into());
    }
    String::from_utf8(bytes).map_err(|_| "File has no text preview".into())
}

pub(crate) fn validate_historical(
    request: &ReviewRequest,
    commit: &str,
    path: &str,
    line: usize,
    end: Option<usize>,
) -> Result<(), String> {
    let s = &request.source;
    if s.pr_url.is_some()
        || !first_parent(&s.repo, &s.base, &s.head)
            .is_some_and(|history| history.iter().any(|c| c.head == commit))
    {
        return Err("Historical comment is outside this review".into());
    }
    // A file can be introduced and removed entirely within the request. Check
    // its history, not just the net diff, before allowing such an anchor.
    let changes = git(
        &s.repo,
        &[
            "--literal-pathspecs",
            "log",
            "--first-parent",
            "-1",
            "--format=%H",
            &format!("{}..{}", s.base, s.head),
            "--",
            path,
        ],
    )?;
    if changes.is_empty()
        || line == 0
        || end.unwrap_or(line) < line
        || end.unwrap_or(line) > text(&s.repo, commit, path)?.lines().count()
    {
        return Err("Invalid historical comment location".into());
    }
    Ok(())
}

// Compare original (commit, line) pairs. Text alone would silently reattach
// deleted lines to unrelated copies of the same code.
fn provenance(
    repo: &Path,
    hash: &str,
    path: &str,
    start: usize,
    end: usize,
) -> Option<Vec<(String, usize)>> {
    let output = git(
        repo,
        &[
            "--literal-pathspecs",
            "blame",
            "--line-porcelain",
            "-L",
            &format!("{start},{end}"),
            hash,
            "--",
            path,
        ],
    )
    .ok()?;
    let lines = String::from_utf8_lossy(&output);
    let keys: Vec<_> = lines
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let sha = fields.next()?;
            if line.starts_with('\t')
                || sha.len() != hash.len()
                || !sha.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return None;
            }
            Some((sha.to_owned(), fields.next()?.parse().ok()?))
        })
        .collect();
    (keys.len() == end - start + 1).then_some(keys)
}

fn unique_line(lines: &[&str], block: &[&str]) -> Option<usize> {
    let mut matches = lines
        .windows(block.len())
        .enumerate()
        .filter(|(_, candidate)| *candidate == block);
    let (first, _) = matches.next()?;
    matches.next().is_none().then_some(first + 1)
}

pub(super) fn map(
    request: &ReviewRequest,
    view: &Source,
    mut comment: Comment,
) -> Result<Comment, String> {
    let s = &request.source;
    let (from, to) = match comment.side {
        Side::New => (&view.head, &s.head),
        Side::Old => (&view.base, &s.base),
    };
    let value = text(&s.repo, from, &comment.path)?;
    let lines: Vec<_> = value.lines().collect();
    let end = comment.end_line.unwrap_or(comment.line);
    if comment.line == 0
        || end < comment.line
        || end > lines.len()
        || comment.body.trim().is_empty()
    {
        return Err("Invalid comment selection".into());
    }
    let block = &lines[comment.line - 1..end];
    comment.commit = None;
    if let Some(file) = request
        .files
        .iter()
        .find(|f| f.path == comment.path && f.unavailable.is_none())
    {
        let target = match comment.side {
            Side::New => &file.after,
            Side::Old => &file.before,
        };
        if from == to && &value == target {
            return Ok(comment);
        }
        if let Some(line) = unique_line(&target.lines().collect::<Vec<_>>(), block)
            && unique_line(&lines, block).is_some()
            && let Some(original) = provenance(&s.repo, from, &comment.path, comment.line, end)
            && provenance(&s.repo, to, &comment.path, line, line + block.len() - 1)
                == Some(original)
        {
            comment.line = line;
            comment.end_line = comment.end_line.map(|_| line + block.len() - 1);
            return Ok(comment);
        }
    }
    validate_historical(request,from,&comment.path,comment.line,comment.end_line)
        .map_err(|_|"This selection cannot be anchored to that review. Choose the owning review or a narrower range.".to_string())?;
    comment.commit = Some(from.clone());
    Ok(comment)
}
