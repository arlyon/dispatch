use super::*;
use std::fs;

fn commit(repo: &Path, content: &str) -> String {
    fs::write(repo.join("source.txt"), content).unwrap();
    git(repo, &["add", "."]).unwrap();
    git(
        repo,
        &[
            "-c",
            "user.name=Dispatch",
            "-c",
            "user.email=test@example.com",
            "commit",
            "--no-gpg-sign",
            "-m",
            "change",
        ],
    )
    .unwrap();
    reviews::revision(repo, "HEAD").unwrap()
}

#[test]
fn traces_net_additions_and_deletions_through_edits_and_shifted_lines() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path();
    git(repo, &["init", "-b", "main"]).unwrap();
    fs::write(
        repo.join(".gitattributes"),
        "source.txt -linguist-generated\n*.snap linguist-generated\n",
    )
    .unwrap();
    fs::write(
        repo.join("README.md"),
        "https://linear.app/acme/issue/ORG-2",
    )
    .unwrap();
    let base = commit(repo, "start\nold\nkeep\nremove\nend\n");
    git(repo, &["switch", "-c", "topic"]).unwrap();
    let first = commit(repo, "start\nintermediate\nkeep\nremove\nend\nadded\n");
    fs::write(repo.join("data.snap"), "generated\n").unwrap();
    let head = commit(repo, "intro\nstart\nfinal\nkeep\nend\nadded\n");
    let source = Source {
        repo: repo.into(),
        base,
        head: head.clone(),
        base_ref: "main".into(),
        head_ref: "topic".into(),
        pr_url: None,
    };
    // The working copy must not affect classification or counts.
    fs::write(
        repo.join(".gitattributes"),
        "source.txt linguist-generated\n",
    )
    .unwrap();
    fs::write(repo.join("source.txt"), "unrelated edit").unwrap();
    let info = details(&source, true).unwrap();
    let file = &info.files["source.txt"];
    assert_eq!((file.added, file.removed), (3, 2));
    assert_eq!(file.by_commit[&first], 2); // removed 'old', added 'added'
    assert_eq!(file.by_commit[&head], 3); // removed 'remove', added 'intro' and 'final'
    assert_eq!(file.shared, 0);
    assert_eq!(file.generated, Some(false));
    assert_eq!(info.files["data.snap"].generated, Some(true));
    assert_eq!(info.workspaces["ORG"], "acme");
    assert_eq!(fresh(&source), Some(true));
    commit(repo, "next\n");
    assert_eq!(fresh(&source), Some(false));
}

#[test]
fn issue_links_stay_on_linear() {
    assert_eq!(
        issue_url("my-team", "ADS-42").unwrap(),
        "https://linear.app/my-team/issue/ADS-42"
    );
    for invalid in ["../", "x?redirect=", "company.com/issue", "x@y", ""] {
        assert!(issue_url(invalid, "ADS-42").is_err());
    }
    assert!(issue_url("team", "ADS-42#fragment").is_err());
}
