//! A folder that is no repo opens as one tree of every folder under it: a plain folder's changes
//! read against a snapshot, a repo's against its own `HEAD`, all in one file list.

use std::path::Path;
use std::process::Command;

use herdr_diff_reviewer::app::{App, Tab};
use herdr_diff_reviewer::model::{ChangeKind, Scope};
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
fn changes(root: &Path) -> Vec<(String, ChangeKind)> {
    let top = git::toplevel(root).expect("the root reads as a worktree");
    assert_eq!(git::canonical(&top), root, "the root itself is the reviewed tree");
    let mut input = App::new(top, Scope::Uncommitted, None).world_input();
    input.tab = Tab::Changes;
    let built = world::build(&input).expect("the build succeeds");
    built.changeset.files.into_values().map(|f| (f.path, f.kind)).collect()
}

#[test]
fn a_folder_of_repos_shows_every_folders_changes_in_one_tree() {
    let tmp = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    units::use_state_dir(state.path());
    let root = git::canonical(tmp.path());

    let a1 = root.join("folderA/subfolderA1");
    let a2 = root.join("folderA/subfolderA2");
    let b1 = root.join("folderB/subfolderB1");
    let b2 = root.join("folderB/subfolderB2");
    write(&a1.join("notes.md"), "one\n");
    repo(&a2, "lib.rs");
    repo(&b1, "deploy.sh");
    write(&b2.join("plan.md"), "plan\n");
    write(&b2.join("scratch.txt"), "tmp\n");

    let note = units::start(&root).expect("a folder of repos starts a session");
    assert_eq!(note, "2 repos and 2 folders without git, in one tree");
    assert_eq!(changes(&root), [], "a fresh baseline has nothing to show");

    write(&a1.join("notes.md"), "one\ntwo\n");
    write(&a1.join("implement.md"), "# plan\n");
    write(&a2.join("lib.rs"), "one\ntwo\n");
    write(&a2.join("tests/new.rs"), "x\n");
    std::fs::remove_file(b2.join("scratch.txt")).unwrap();
    assert_eq!(
        changes(&root),
        [
            ("folderA/subfolderA1/implement.md".into(), ChangeKind::Untracked),
            ("folderA/subfolderA1/notes.md".into(), ChangeKind::Modified),
            ("folderA/subfolderA2/lib.rs".into(), ChangeKind::Modified),
            ("folderA/subfolderA2/tests/new.rs".into(), ChangeKind::Untracked),
            ("folderB/subfolderB2/scratch.txt".into(), ChangeKind::Deleted),
        ]
    );
    for plain in [&a1, &b2] {
        assert!(!plain.join(".git").exists(), "nothing is written into {}", plain.display());
    }

    // A commit in a repo moves its baseline: what it committed leaves the list.
    sh_git(&a2, &["add", "-A"]);
    sh_git(&a2, &["commit", "-q", "-m", "work"]);
    let after: Vec<String> = changes(&root).into_iter().map(|(p, _)| p).collect();
    assert_eq!(
        after,
        [
            "folderA/subfolderA1/implement.md",
            "folderA/subfolderA1/notes.md",
            "folderB/subfolderB2/scratch.txt"
        ]
    );
}
