//! Multi-repo review: a folder that is no git repo, reviewed as one tree of every folder under it.
//!
//! A *git unit* is a folder with its own `.git`. A *plain unit* is the topmost folder without one
//! that holds files directly. The root is read through one shadow repository in the plugin's
//! state dir, `git --git-dir=<shadow> --work-tree=<root>`. Its `HEAD` is the baseline every diff
//! reads against: the plain files as a snapshot taken when the root was first opened, and each git
//! unit's own `HEAD` tree grafted at its path (its objects borrowed through `alternates`). So one
//! file list shows every folder's changes, a new file in a plain folder and an uncommitted edit in
//! a repo alike. When a unit's `HEAD` moves, its graft follows ([`sync`]). Nothing is written into
//! the reviewed folders (AGENTS.md, No writes).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

/// How a unit is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A folder with its own `.git`: its baseline is its own `HEAD`.
    Git,
    /// A folder without one: its baseline is the snapshot.
    Plain,
}

/// One folder under the root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unit {
    /// Canonical.
    pub path: PathBuf,
    /// Relative to the root, `/`-separated; empty for the root itself.
    pub rel: String,
    pub kind: Kind,
}

impl Unit {
    /// The unit's name: the relative path, or the root's own name.
    #[must_use]
    pub fn label(&self) -> String {
        if self.rel.is_empty() {
            self.path.file_name().map_or_else(|| ".".into(), |n| n.to_string_lossy().into_owned())
        } else {
            self.rel.clone()
        }
    }
}

/// How deep discovery looks below the root.
pub const MAX_DEPTH: usize = 4;
/// At most this many units, so a pane opened on a huge tree still starts.
pub const MAX_UNITS: usize = 200;
/// More plain files than this get no snapshot: the root is likely a home or build dir.
pub const MAX_PLAIN_FILES: usize = 20_000;

/// Folders never descended into nor snapshotted: dependencies and build output.
const SKIPPED_DIRS: &[&str] = &["node_modules", "target", "dist", "build", "__pycache__", "venv"];

fn skipped_dir(name: &str) -> bool {
    name.starts_with('.') || SKIPPED_DIRS.contains(&name)
}

/// The units under `root`, sorted by relative path; empty when `root` is no folder.
#[must_use]
pub fn discover(root: &Path) -> Vec<Unit> {
    let root = crate::git::canonical(root);
    let mut out = Vec::new();
    visit(&root, &root, 0, false, &mut out);
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    out
}

fn visit(root: &Path, dir: &Path, depth: usize, claimed: bool, out: &mut Vec<Unit>) {
    if out.len() >= MAX_UNITS {
        return;
    }
    let rel = relative(root, dir);
    if dir.join(".git").exists() {
        out.push(Unit { path: dir.to_path_buf(), rel, kind: Kind::Git });
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut subdirs = Vec::new();
    let mut has_files = false;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // A symlink is neither: following one could loop.
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            if !skipped_dir(&name) {
                subdirs.push(entry.path());
            }
        } else if kind.is_file() && !name.starts_with('.') {
            has_files = true;
        }
    }
    let claims = !claimed && has_files;
    if claims {
        out.push(Unit { path: dir.to_path_buf(), rel, kind: Kind::Plain });
    }
    if depth >= MAX_DEPTH {
        return;
    }
    subdirs.sort();
    for sub in subdirs {
        visit(root, &sub, depth + 1, claimed || claims, out);
    }
}

fn relative(root: &Path, dir: &Path) -> String {
    dir.strip_prefix(root)
        .map(|r| {
            r.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
        })
        .unwrap_or_default()
}

/// The units `dir` would open on: none for `/` or the home dir, whose units would be every
/// project on the machine.
fn units_of(dir: &Path) -> Vec<Unit> {
    let dir = crate::git::canonical(dir);
    if !dir.is_dir()
        || dir.parent().is_none()
        || dirs::home_dir().is_some_and(|h| crate::git::canonical(&h) == dir)
    {
        return Vec::new();
    }
    discover(&dir)
}

/// Whether `dir` is no git repo but a folder worth reviewing.
#[must_use]
pub fn reviewable(dir: &Path) -> bool {
    !units_of(dir).is_empty()
}

/// Whether `dir` holds repos: a git unit, or more than one unit. A lone plain folder is not,
/// so a shell sitting in one still yields to an agent's repo.
#[must_use]
pub fn holds_repos(dir: &Path) -> bool {
    let units = units_of(dir);
    units.len() > 1 || units.iter().any(|u| u.kind == Kind::Git)
}

// --- The session -------------------------------------------------------------------------------

/// A git unit as the shadow grafts it.
#[derive(Clone, Debug)]
struct Graft {
    rel: String,
    path: PathBuf,
    git_dir: PathBuf,
    common_dir: PathBuf,
    /// What `HEAD` read as at the last graft; a change re-grafts.
    stamp: String,
}

/// The root this pane opened on, the units under it, and its shadow.
#[derive(Clone, Debug)]
pub struct Session {
    pub root: PathBuf,
    pub units: Vec<Unit>,
    pub git_dir: PathBuf,
    grafts: Vec<Graft>,
}

/// A folder read through a shadow: the work tree and the git dir that holds its baseline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shadow {
    pub folder: PathBuf,
    pub git_dir: PathBuf,
}

fn session_cell() -> &'static Mutex<Option<Session>> {
    static SESSION: OnceLock<Mutex<Option<Session>>> = OnceLock::new();
    SESSION.get_or_init(|| Mutex::new(None))
}

/// The multi-repo session, when this pane opened on a folder that is no repo.
#[must_use]
pub fn session() -> Option<Session> {
    session_cell().lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Whether this pane reviews a folder of repos.
#[must_use]
pub fn active() -> bool {
    session_cell().lock().unwrap_or_else(PoisonError::into_inner).is_some()
}

/// The shadow `path` is read through: the session's root, for the root or a path under it, unless
/// a `.git` comes first (a path inside a git unit reads that unit's own repo).
#[must_use]
pub fn shadow_for(path: &Path) -> Option<Shadow> {
    let (root, git_dir) = {
        let cell = session_cell().lock().unwrap_or_else(PoisonError::into_inner);
        let session = cell.as_ref()?;
        (session.root.clone(), session.git_dir.clone())
    };
    let path = crate::git::canonical(path);
    for dir in path.ancestors() {
        if dir == root {
            return Some(Shadow { folder: root, git_dir });
        }
        if dir.join(".git").exists() {
            return None;
        }
    }
    None
}

/// Start a multi-repo session when `repo` is no git repo but holds units: from then on `repo` reads
/// through the root's shadow, and the returned note says what opened. A git repo, or a folder with
/// no units, is left as it is and gets no note.
pub fn start(repo: &Path) -> Option<String> {
    if crate::git::toplevel(repo).is_some() || !reviewable(repo) {
        return None;
    }
    let root = crate::git::canonical(repo);
    let units = discover(&root);
    match open_shadow(&root, &units) {
        Ok(session) => {
            let repos = session.grafts.len();
            let plain = units.iter().filter(|u| u.kind == Kind::Plain).count();
            *session_cell().lock().unwrap_or_else(PoisonError::into_inner) = Some(session);
            Some(format!("{repos} repos and {plain} folders without git, in one tree"))
        }
        Err(e) => {
            crate::logln!("units: no shadow for {}: {e}", root.display());
            Some(format!("cannot review {}: {e}", root.display()))
        }
    }
}

/// Follow every git unit whose `HEAD` moved since its last graft, when `repo` is the session's root.
/// Cheap when nothing moved: it reads a few small files per unit and spawns nothing.
pub fn sync(repo: &Path) {
    static SYNC: Mutex<()> = Mutex::new(());
    let _one_at_a_time = SYNC.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(mut session) = session() else { return };
    if crate::git::canonical(repo) != session.root {
        return;
    }
    let moved: Vec<usize> = session
        .grafts
        .iter()
        .enumerate()
        .filter(|(_, g)| head_stamp(&g.git_dir, &g.common_dir) != g.stamp)
        .map(|(i, _)| i)
        .collect();
    if moved.is_empty() {
        return;
    }
    let regrafted = lock(&session.git_dir)
        .and_then(|_lock| regraft(&session.git_dir, &session.root, &mut session.grafts, &moved));
    match regrafted {
        Ok(()) => {
            crate::logln!("units: re-grafted {} of {}", moved.len(), session.grafts.len());
            *session_cell().lock().unwrap_or_else(PoisonError::into_inner) = Some(session);
        }
        Err(e) => crate::logln!("units: re-graft failed: {e}"),
    }
}

/// Take the snapshot of the folder of repos at or above `dir`, or retake it ("mark reviewed"):
/// the plain folders' files as they are now become the baseline. A repo's baseline stays its own
/// `HEAD`, which only a commit moves. Returns the note to show.
///
/// # Errors
/// When `dir` is in no folder of repos, or git fails on the shadow.
pub fn snapshot(dir: &Path) -> Result<String, String> {
    let (root, units) = snapshot_units(dir)?;
    let git_dir = shadow_dir(&root);
    let _lock = lock(&git_dir)?;
    let mut grafts = grafts_of(&units);
    let fresh = !git_dir.join("HEAD").exists();
    if fresh {
        create(&git_dir, &root, &grafts)?;
    } else {
        check_size(&root, &grafts)?;
    }
    write_alternates(&git_dir, &grafts)?;
    baseline(&git_dir, &root, &mut grafts)?;
    let mut cell = session_cell().lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(session) = cell.as_mut().filter(|s| s.root == root) {
        session.grafts = grafts;
    }
    let plain = units.iter().filter(|u| u.kind == Kind::Plain).count();
    let what = if fresh { "snapshot taken" } else { "marked reviewed" };
    Ok(format!("{what}: {plain} folders without git in {}", root.display()))
}

/// The root a snapshot of `dir` acts on: the session's root, else the nearest folder at or above
/// `dir` that already has a shadow, else `dir` itself when it is a folder of repos.
///
/// # Errors
/// Why `dir` has no root to snapshot.
pub fn snapshot_root(dir: &Path) -> Result<PathBuf, String> {
    snapshot_units(dir).map(|(root, _)| root)
}

fn snapshot_units(dir: &Path) -> Result<(PathBuf, Vec<Unit>), String> {
    let dir = crate::git::canonical(dir);
    if let Some(session) = session().filter(|s| dir.starts_with(&s.root)) {
        return Ok((session.root, session.units));
    }
    if let Some(root) = dir.ancestors().find(|a| shadow_dir(a).join("HEAD").exists()) {
        return Ok((root.to_path_buf(), discover(root)));
    }
    if crate::git::toplevel(&dir).is_some() {
        return Err(format!("{} is a git repo: a commit marks it reviewed", dir.display()));
    }
    let units = units_of(&dir);
    if units.is_empty() {
        return Err(format!("no folders to snapshot in {}", dir.display()));
    }
    Ok((dir, units))
}

// --- The shadow ---------------------------------------------------------------------------------

fn state_override() -> &'static Mutex<Option<PathBuf>> {
    static OVERRIDE: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
    OVERRIDE.get_or_init(|| Mutex::new(None))
}

/// Keep shadows under `dir` instead of the plugin's state dir; for tests.
pub fn use_state_dir(dir: &Path) {
    *state_override().lock().unwrap_or_else(PoisonError::into_inner) = Some(dir.to_path_buf());
}

/// Where shadows live: the plugin's state dir, else `~/.local/state/herdr-diff-reviewer`.
fn state_dir() -> PathBuf {
    if let Some(dir) = state_override().lock().unwrap_or_else(PoisonError::into_inner).clone() {
        return dir;
    }
    if let Some(dir) = std::env::var_os("HERDR_PLUGIN_STATE_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    let home = dirs::home_dir().unwrap_or_else(std::env::temp_dir);
    home.join(".local").join("state").join("herdr-diff-reviewer")
}

/// `folder`'s shadow git dir, named by a stable hash of its canonical path.
#[must_use]
pub fn shadow_dir(folder: &Path) -> PathBuf {
    let folder = crate::git::canonical(folder);
    let hash = fnv1a(folder.as_os_str().as_encoded_bytes());
    state_dir().join("shadow").join(format!("{hash:016x}"))
}

/// FNV-1a: stable across builds, unlike the std hasher.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// The git units `units` graft, each with its repo's dirs; a repo whose dirs don't resolve is left out.
fn grafts_of(units: &[Unit]) -> Vec<Graft> {
    units
        .iter()
        .filter(|u| u.kind == Kind::Git)
        .filter_map(|u| {
            let (git_dir, common_dir) = crate::git::git_dirs(&u.path)?;
            Some(Graft {
                rel: u.rel.clone(),
                path: u.path.clone(),
                git_dir,
                common_dir,
                stamp: String::new(),
            })
        })
        .collect()
}

/// The root's shadow, made with its baseline the first time, its grafts brought up to date after.
fn open_shadow(root: &Path, units: &[Unit]) -> Result<Session, String> {
    let git_dir = shadow_dir(root);
    let _lock = lock(&git_dir)?;
    let mut grafts = grafts_of(units);
    if git_dir.join("HEAD").exists() {
        write_alternates(&git_dir, &grafts)?;
        write_excludes(&git_dir, &[])?;
        let all: Vec<usize> = (0..grafts.len()).collect();
        regraft(&git_dir, root, &mut grafts, &all)?;
    } else {
        create(&git_dir, root, &grafts)?;
        write_alternates(&git_dir, &grafts)?;
        baseline(&git_dir, root, &mut grafts)?;
    }
    Ok(Session { root: root.to_path_buf(), units: units.to_vec(), git_dir, grafts })
}

/// Make an empty shadow for `root`, unless its plain files are too many to snapshot.
fn create(git_dir: &Path, root: &Path, grafts: &[Graft]) -> Result<(), String> {
    check_size(root, grafts)?;
    std::fs::create_dir_all(git_dir).map_err(|e| e.to_string())?;
    shadow_git(git_dir, None, &["init", "-q"])?;
    let _ = std::fs::write(git_dir.join("diff-reviewer-folder"), root.to_string_lossy().as_bytes());
    Ok(())
}

fn check_size(root: &Path, grafts: &[Graft]) -> Result<(), String> {
    let skip: Vec<PathBuf> = grafts.iter().map(|g| g.path.clone()).collect();
    if count_files(root, &skip, MAX_PLAIN_FILES + 1) > MAX_PLAIN_FILES {
        return Err(format!("over {MAX_PLAIN_FILES} files outside its repos"));
    }
    Ok(())
}

/// Snapshot the plain files as they are now, graft every repo's `HEAD`, and commit that as the
/// baseline when it differs from the last one.
fn baseline(git_dir: &Path, root: &Path, grafts: &mut [Graft]) -> Result<(), String> {
    // The repos are left out of the snapshot: they are grafted, never added.
    write_excludes(git_dir, grafts)?;
    let added = shadow_git(git_dir, Some(root), &["read-tree", "--empty"])
        .and_then(|()| shadow_git(git_dir, Some(root), &["add", "-A"]));
    // From now on a repo's untracked files show: its own `.gitignore` still applies.
    write_excludes(git_dir, &[])?;
    added?;
    let all: Vec<usize> = (0..grafts.len()).collect();
    graft(git_dir, root, grafts, &all)?;
    let tree = shadow_out(git_dir, Some(root), &["write-tree"])?;
    let head_tree =
        shadow_out(git_dir, Some(root), &["rev-parse", "-q", "--verify", "HEAD^{tree}"]);
    if head_tree.as_deref() != Ok(tree.as_str()) {
        commit(git_dir, root, &tree)?;
    }
    Ok(())
}

/// The shadow's lock, held while its index or `HEAD` changes, so a pane and an action never
/// write one shadow at once.
fn lock(git_dir: &Path) -> Result<std::fs::File, String> {
    let path = git_dir.with_extension("lock");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    file.lock().map_err(|e| format!("cannot lock {}: {e}", path.display()))?;
    Ok(file)
}

/// Start the index from `HEAD`, swap in the `which` grafts' current trees, and commit if it moved.
fn regraft(
    git_dir: &Path,
    root: &Path,
    grafts: &mut [Graft],
    which: &[usize],
) -> Result<(), String> {
    shadow_git(git_dir, Some(root), &["read-tree", "HEAD"])?;
    for &i in which {
        let rel = grafts[i].rel.clone();
        shadow_git(
            git_dir,
            Some(root),
            &["rm", "-r", "-q", "--cached", "--ignore-unmatch", "--", &rel],
        )?;
    }
    graft(git_dir, root, grafts, which)?;
    let tree = shadow_out(git_dir, Some(root), &["write-tree"])?;
    let head_tree = shadow_out(git_dir, Some(root), &["rev-parse", "HEAD^{tree}"])?;
    if tree != head_tree {
        commit(git_dir, root, &tree)?;
    }
    Ok(())
}

/// Read each `which` graft's `HEAD` tree into the index at its path; a repo with no commit yet
/// is left out, so its files show as new.
fn graft(git_dir: &Path, root: &Path, grafts: &mut [Graft], which: &[usize]) -> Result<(), String> {
    for &i in which {
        let g = &mut grafts[i];
        g.stamp = head_stamp(&g.git_dir, &g.common_dir);
        let Some(tree) = unit_tree(&g.path) else { continue };
        let prefix = format!("--prefix={}/", g.rel);
        shadow_git(git_dir, Some(root), &["read-tree", &prefix, &tree])?;
    }
    Ok(())
}

/// Commit `tree` as the shadow's new `HEAD`.
fn commit(git_dir: &Path, root: &Path, tree: &str) -> Result<(), String> {
    let mut args = vec!["commit-tree", tree, "-m", "diff-reviewer baseline"];
    let parent = shadow_out(git_dir, Some(root), &["rev-parse", "-q", "--verify", "HEAD"]).ok();
    if let Some(parent) = &parent {
        args.extend(["-p", parent.as_str()]);
    }
    let sha = shadow_out(git_dir, Some(root), &args)?;
    shadow_git(git_dir, Some(root), &["update-ref", "HEAD", &sha])?;
    Ok(())
}

/// A git unit's `HEAD` tree, asked of the unit's own repo.
fn unit_tree(path: &Path) -> Option<String> {
    let out = crate::proc::command("git")
        .arg("-C")
        .arg(path)
        .args(["rev-parse", "-q", "--verify", "HEAD^{tree}"])
        .output()
        .ok()?;
    let tree = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !tree.is_empty()).then_some(tree)
}

/// What `HEAD` names, read from files: `HEAD` itself, and the ref it points at (loose, or the
/// packed-refs file's size and mtime). Equal stamps mean an unmoved `HEAD`.
fn head_stamp(git_dir: &Path, common_dir: &Path) -> String {
    let head = std::fs::read_to_string(git_dir.join("HEAD")).unwrap_or_default();
    let Some(name) = head.trim().strip_prefix("ref: ") else { return head };
    let loose = [git_dir.join(name), common_dir.join(name)]
        .into_iter()
        .find_map(|p| std::fs::read_to_string(p).ok());
    let target = loose.unwrap_or_else(|| {
        let packed = std::fs::metadata(common_dir.join("packed-refs"));
        packed.map(|m| format!("{} {:?}", m.len(), m.modified().ok())).unwrap_or_default()
    });
    format!("{head}{target}")
}

fn write_alternates(git_dir: &Path, grafts: &[Graft]) -> Result<(), String> {
    let lines: Vec<String> = grafts
        .iter()
        .map(|g| g.common_dir.join("objects").to_string_lossy().into_owned())
        .collect();
    let info = git_dir.join("objects").join("info");
    std::fs::create_dir_all(&info).map_err(|e| e.to_string())?;
    std::fs::write(info.join("alternates"), lines.join("\n") + "\n").map_err(|e| e.to_string())
}

/// The shadow's ignore rules: dependency and build dirs, and the `skipped` repos.
fn write_excludes(git_dir: &Path, skipped: &[Graft]) -> Result<(), String> {
    let mut lines = vec!["# Written by diff-reviewer.".to_string(), ".DS_Store".to_string()];
    lines.extend(SKIPPED_DIRS.iter().map(|d| format!("{d}/")));
    lines.extend(skipped.iter().map(|g| format!("/{}/", g.rel)));
    let info = git_dir.join("info");
    std::fs::create_dir_all(&info).map_err(|e| e.to_string())?;
    std::fs::write(info.join("exclude"), lines.join("\n") + "\n").map_err(|e| e.to_string())
}

fn shadow_command(git_dir: &Path, root: Option<&Path>, args: &[&str]) -> std::process::Command {
    let mut cmd = crate::proc::command("git");
    let mut dir_arg = std::ffi::OsString::from("--git-dir=");
    dir_arg.push(git_dir);
    cmd.arg(dir_arg);
    if let Some(root) = root {
        let mut tree_arg = std::ffi::OsString::from("--work-tree=");
        tree_arg.push(root);
        cmd.arg(tree_arg).current_dir(root);
    }
    cmd.args(["-c", "core.hooksPath=/dev/null", "-c", "commit.gpgSign=false"])
        .args(["-c", "user.name=diff-reviewer", "-c", "user.email=diff-reviewer@localhost"])
        .args(["-c", "init.defaultBranch=snapshot", "-c", "core.fsmonitor=false"])
        .args(["-c", "advice.addEmbeddedRepo=false"])
        .args(args)
        .stdin(std::process::Stdio::null());
    cmd
}

/// Run git on the shadow, with an identity of its own and no hook or signing.
fn shadow_git(git_dir: &Path, root: Option<&Path>, args: &[&str]) -> Result<(), String> {
    shadow_out(git_dir, root, args).map(drop)
}

/// [`shadow_git`]'s trimmed stdout.
fn shadow_out(git_dir: &Path, root: Option<&Path>, args: &[&str]) -> Result<String, String> {
    let out = shadow_command(git_dir, root, args)
        .output()
        .map_err(|e| format!("git {}: {e}", args[0]))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(format!("git {} failed: {}", args[0], String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// Files under `dir` outside the `skip` folders and the skipped dirs, counted up to `limit`.
fn count_files(dir: &Path, skip: &[PathBuf], limit: usize) -> usize {
    let mut count = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let path = entry.path();
                if !SKIPPED_DIRS.contains(&name.as_ref()) && name != ".git" && !skip.contains(&path)
                {
                    stack.push(path);
                }
            } else {
                count += 1;
                if count >= limit {
                    return count;
                }
            }
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mk = |rel: &str, file: Option<&str>| {
            let d = root.join(rel);
            std::fs::create_dir_all(&d).unwrap();
            if let Some(f) = file {
                std::fs::write(d.join(f), "x\n").unwrap();
            }
        };
        mk("folderA/subfolderA1", Some("notes.md"));
        mk("folderA/subfolderA1/deeper", Some("more.md"));
        mk("folderA/subfolderA2/.git", None);
        mk("folderA/subfolderA3/.git", None);
        mk("folderB/subfolderB1/.git", None);
        mk("folderB/subfolderB2", Some("plan.md"));
        mk("folderB/subfolderB2/node_modules/x", Some("dep.js"));
        mk("folderB/.hidden", Some("h.md"));
        dir
    }

    #[test]
    fn discovery_finds_git_and_plain_units_and_a_plain_one_claims_its_subtree() {
        let dir = tree();
        let units: Vec<(String, Kind)> =
            discover(dir.path()).into_iter().map(|u| (u.rel, u.kind)).collect();
        assert_eq!(
            units,
            [
                ("folderA/subfolderA1".to_string(), Kind::Plain),
                ("folderA/subfolderA2".to_string(), Kind::Git),
                ("folderA/subfolderA3".to_string(), Kind::Git),
                ("folderB/subfolderB1".to_string(), Kind::Git),
                ("folderB/subfolderB2".to_string(), Kind::Plain),
            ]
        );
    }

    #[test]
    fn a_root_with_files_is_one_plain_unit_beside_the_git_units_in_it() {
        let dir = tree();
        std::fs::write(dir.path().join("README.md"), "x\n").unwrap();
        let units: Vec<(String, Kind)> =
            discover(dir.path()).into_iter().map(|u| (u.rel, u.kind)).collect();
        assert_eq!(units[0], (String::new(), Kind::Plain));
        assert!(units.iter().all(|(rel, kind)| rel.is_empty() || *kind == Kind::Git), "{units:?}");
    }

    #[test]
    fn the_shadow_path_is_stable_and_distinct_per_folder() {
        assert_eq!(fnv1a(b"/a"), fnv1a(b"/a"));
        assert_ne!(fnv1a(b"/a"), fnv1a(b"/b"));
    }
}
