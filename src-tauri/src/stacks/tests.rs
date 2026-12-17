use super::*;

#[test]
fn spice_order_excludes_siblings_and_rejects_cycles() {
    let branches:Vec<Branch>=serde_json::from_str(r##"[
        {"name":"c","down":{"name":"b"},"change":{"id":"#7","url":"https://github.com/example/repo/pull/7"}},
        {"name":"main"},{"name":"a","down":{"name":"main"}},
        {"name":"other","down":{"name":"main"}},{"name":"b","down":{"name":"a"}}
    ]"##).unwrap();
    for name in ["a", "b", "c"] {
        let (trunk, stack) = chain(&branches, name).unwrap();
        assert_eq!(trunk, "main");
        assert_eq!(
            stack.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
    }
    assert!(chain(&branches, "main").is_none());
    let cycle = serde_json::from_str::<Vec<Branch>>(
        r#"[{"name":"x","down":{"name":"y"}},{"name":"y","down":{"name":"x"}}]"#,
    )
    .unwrap();
    assert!(chain(&cycle, "x").is_none());
}

#[test]
fn virtual_ranges_preserve_original_requests_and_validate_historical_feedback() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("reviews");
    let repo = directory.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-b", "main"]).unwrap();
    for branch in ["main", "one", "two", "three", "four", "five"] {
        if branch != "main" {
            git(&repo, &["switch", "-c", branch]).unwrap();
        }
        let content = if branch == "five" {
            std::fs::write(repo.join("temporary"), "disappears").unwrap();
            git(&repo, &["add", "temporary"]).unwrap();
            "five\nunchanged\nblock\nrepeat\nrepeat\n"
        } else {
            branch
        };
        std::fs::write(repo.join(branch), content).unwrap();
        git(&repo, &["add", branch]).unwrap();
        git(
            &repo,
            &[
                "-c",
                "user.name=Dispatch",
                "-c",
                "user.email=test@example.com",
                "commit",
                "--no-gpg-sign",
                "-m",
                branch,
            ],
        )
        .unwrap();
    }
    let interior = git(&repo, &["rev-parse", "HEAD"]).unwrap();
    let interior = std::str::from_utf8(&interior).unwrap().trim();
    std::fs::remove_file(repo.join("temporary")).unwrap();
    std::fs::write(
        repo.join("five"),
        "final\ninserted\nunchanged\nblock\nrepeat\nrepeat\n",
    )
    .unwrap();
    git(
        &repo,
        &[
            "-c",
            "user.name=Dispatch",
            "-c",
            "user.email=test@example.com",
            "commit",
            "--no-gpg-sign",
            "-am",
            "final step",
        ],
    )
    .unwrap();
    git(&repo, &["branch", "empty", "four"]).unwrap();
    let request = reviews::enqueue(&root, &repo, "four", "HEAD").unwrap();
    assert!(discover(&reviews::list(&root).unwrap()).is_empty());
    std::fs::write(repo.join(".git/gh-stack"),r#"{"schemaVersion":1,"stacks":[{"trunk":{"branch":"main"},"branches":[{"branch":"one"},{"branch":"two","pullRequest":{"url":"https://github.com/example/repo/pull/42"}},{"branch":"three"},{"branch":"four"},{"branch":"five","head":"stale"},{"branch":"empty"}]}]}"#).unwrap();
    let stack = discover(&reviews::list(&root).unwrap())
        .remove(&request.id)
        .unwrap();
    assert_eq!(stack.position, 4);
    assert_eq!(stack.members.len(), 5);
    assert_eq!(stack.members[1].number, Some(42));
    assert_eq!(stack.members[4].review_id.as_ref(), Some(&request.id));
    for m in &stack.members {
        let s = &m.source;
        let diff = view(&root, &request.id, &s.head_ref, &s.base, &s.head).unwrap();
        assert_eq!(diff.files.len(), 1);
        assert_eq!(diff.files[0].path, s.head_ref);
    }
    let s = &stack.members[1].source;
    assert!(view(&root, &request.id, "two", &s.base, "moved").is_err());
    assert_eq!(stack.members[4].commits.len(), 2);
    assert_eq!(stack.members[4].commits[1].subject, "final step");
    let snapshot = view(&root, &request.id, "five", &s.head, interior).unwrap();
    assert_eq!(snapshot.source.head_ref, "five~1");
    assert_eq!(snapshot.files.len(), 4);
    assert_eq!(snapshot.source.base, s.head);
    assert_eq!(snapshot.source.head, interior);
    let single = view(&root, &request.id, "five", interior, &request.source.head).unwrap();
    assert!(single.files[0].before.starts_with("five\n"));
    assert!(view(&root, &request.id, "two", interior, &s.head).is_err());
    assert!(view(&root, &request.id, "four", &s.head, interior).is_err());
    assert_eq!(reviews::list(&root).unwrap().len(), 1);
    assert!(reviews::result(&root, &request.id).unwrap().is_none());
    let comment = reviews::Comment {
        path: "five".into(),
        side: reviews::Side::New,
        line: 1,
        end_line: None,
        commit: None,
        body: "Check this".into(),
    };
    let historical = anchors::map(&request, &snapshot.source, comment.clone()).unwrap();
    assert_eq!(historical.commit.as_deref(), Some(interior));
    let mapped = anchors::map(
        &request,
        &snapshot.source,
        reviews::Comment {
            line: 2,
            end_line: Some(3),
            ..comment.clone()
        },
    )
    .unwrap();
    assert_eq!(
        (mapped.line, mapped.end_line, mapped.commit),
        (3, Some(4), None)
    );
    let duplicate = anchors::map(
        &request,
        &snapshot.source,
        reviews::Comment {
            line: 4,
            ..comment.clone()
        },
    )
    .unwrap();
    assert_eq!(duplicate.commit.as_deref(), Some(interior));
    let removed = anchors::map(
        &request,
        &single.source,
        reviews::Comment {
            path: "temporary".into(),
            side: reviews::Side::Old,
            ..comment.clone()
        },
    )
    .unwrap();
    assert_eq!(removed.commit.as_deref(), Some(interior));
    assert!(validate_historical(&request, interior, "temporary", 2, None).is_err());
    assert!(validate_historical(&request, interior, "one", 1, None).is_err());
    assert!(
        anchors::map(&request, &single.source, comment)
            .unwrap()
            .commit
            .is_none()
    );
    let mut feedback = reviews::Feedback {
        head: request.source.head.clone(),
        comments: vec![historical, removed],
        summary: None,
        thread_states: vec![],
    };
    feedback.comments[0].commit = Some(s.head.clone());
    assert!(reviews::submit(&root, &request.id, feedback.clone()).is_err());
    feedback.comments[0].commit = Some(interior.into());
    reviews::submit(&root, &request.id, feedback).unwrap();
}
