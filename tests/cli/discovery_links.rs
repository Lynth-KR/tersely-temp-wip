// SPDX-License-Identifier: MIT
//! Tests that the walk of a folder finds the same files with Git and without it, and survives symbolic links.

use std::os::unix::fs::symlink;

use crate::common::{TestResult, ceiling_dir, git_init, run_cli, run_cli_outside_git, write_file};

fn linked_tree() -> TestResult<tempfile::TempDir> {
    let tmp = tempfile::tempdir()?;
    write_file(tmp.path(), "a.md", "Text.\n")?;
    write_file(tmp.path(), "sub/b.md", "Text.\n")?;
    write_file(tmp.path(), "real/c.md", "Text.\n")?;
    symlink("a.md", tmp.path().join("link_file.md"))?;
    symlink("real", tmp.path().join("link_dir"))?;
    symlink(".", tmp.path().join("sub/loop"))?;
    Ok(tmp)
}

#[test]
fn the_walk_without_git_finds_the_files_that_git_lists_and_does_not_loop_on_links() -> TestResult {
    let tmp = linked_tree()?;
    let without = run_cli_outside_git(tmp.path(), &ceiling_dir(tmp.path())?, &["check", "--show-files"])?;
    assert_eq!((without.code, without.stderr.as_str()), (0, ""));
    git_init(tmp.path())?;
    let with = run_cli(tmp.path(), &["check", "--show-files"])?;
    assert_eq!((with.code, with.stderr.as_str()), (0, ""));
    assert_eq!(without.stdout, with.stdout);
    assert_eq!(with.stdout, "a.md\nlink_file.md\nreal/c.md\nsub/b.md\n");
    Ok(())
}
