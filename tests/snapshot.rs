//! A folder of repos' snapshot taken with no pane open, and retaken to mark it reviewed.

use std::path::Path;
use std::process::Command;

use herdr_diff_reviewer::app::{App, Tab};
use herdr_diff_reviewer::model::Scope;
use herdr_diff_reviewer::{git, units, world};

fn sh_git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgSign=false"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn repo(dir: &Path, file: &str) {
    write(&dir.join(file), "one\n");
    sh_git(dir, &["init", "-q"]);
    sh_git(dir, &["add", "-A"]);
    sh_git(dir, &["commit", "-q", "-m", "init"]);
}

/// The changed paths of the uncommitted scope, as a real build of `root` lists them.
fn changes(root: &Path) -> Vec<String> {
    let top = git::toplevel(root).expect("the root reads as a worktree");
    let mut input = App::new(top, Scope::Uncommitted, None).world_input();
    input.tab = Tab::Changes;
    let built = world::build(&input).expect("the build succeeds");
    built.changeset.files.into_values().map(|f| f.path).collect()
}

#[test]
fn a_snapshot_taken_before_the_pane_opens_is_its_baseline_and_a_retake_marks_reviewed() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    units::use_state_dir(state.path());
    let root = git::canonical(tmp.path());
    let docs = root.join("docs");
    let api = root.join("api");
    write(&docs.join("plan.md"), "plan\n");
    repo(&api, "main.rs");

    // A repo alone has no snapshot to take, unless it sits under a folder that has one.
    let refused = units::snapshot(&api).unwrap_err();
    assert!(refused.contains("is a git repo"), "{refused}");

    // No pane yet: the action takes the snapshot, then the agent writes.
    let note = units::snapshot(&root).unwrap();
    assert_eq!(note, format!("snapshot taken: 1 folders without git in {}", root.display()));
    write(&docs.join("implement.md"), "# steps\n");
    write(&docs.join("plan.md"), "plan\nmore\n");
    write(&api.join("main.rs"), "one\ntwo\n");

    // The pane opens later and still shows everything since the snapshot.
    units::start(&root).expect("a folder of repos starts a session");
    assert_eq!(changes(&root), ["api/main.rs", "docs/implement.md", "docs/plan.md"]);

    // From inside a repo of the folder, the snapshot finds the folder's root.
    assert_eq!(units::snapshot_root(&api).unwrap(), root);

    // Marking reviewed clears the plain folders; a repo's edit waits for its own commit.
    let note = units::snapshot(&api).unwrap();
    assert_eq!(note, format!("marked reviewed: 1 folders without git in {}", root.display()));
    assert_eq!(changes(&root), ["api/main.rs"]);

    // What changes after the mark shows again.
    write(&docs.join("plan.md"), "plan\nmore\nagain\n");
    std::fs::remove_file(docs.join("implement.md")).unwrap();
    assert_eq!(changes(&root), ["api/main.rs", "docs/implement.md", "docs/plan.md"]);
    assert!(!docs.join(".git").exists(), "nothing is written into the folder");
}
