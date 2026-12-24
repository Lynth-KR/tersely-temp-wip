// SPDX-License-Identifier: MIT
//! This file tests that the walk of a folder discovers the same files with Git and without it, and survives symbolic
//! links.

use std::os::unix::fs::symlink;

use crate::harness::{TestResult, ceiling_dir, git_init, run_cli, run_cli_outside_git, write_file};

fn linked_tree() -> TestResult<tempfile::TempDir> {
    let temp_dir = tempfile::tempdir()?;
    write_file(temp_dir.path(), "a.md", "Text.\n")?;
    write_file(temp_dir.path(), "sub/b.md", "Text.\n")?;
    write_file(temp_dir.path(), "real/c.md", "Text.\n")?;
    symlink("a.md", temp_dir.path().join("link_file.md"))?;
    symlink("real", temp_dir.path().join("link_dir"))?;
    symlink(".", temp_dir.path().join("sub/loop"))?;
    Ok(temp_dir)
}

#[test]
fn the_walk_without_git_discovers_the_files_that_git_lists_and_does_not_loop_on_links() -> TestResult {
    let temp_dir = linked_tree()?;
    let without_git = run_cli_outside_git(temp_dir.path(), &ceiling_dir(temp_dir.path())?, &["check", "--show-files"])?;
    assert_eq!((without_git.code, without_git.stderr.as_str()), (0, ""));
    git_init(temp_dir.path())?;
    let with_git = run_cli(temp_dir.path(), &["check", "--show-files"])?;
    assert_eq!((with_git.code, with_git.stderr.as_str()), (0, ""));
    assert_eq!(without_git.stdout, with_git.stdout);
    assert_eq!(with_git.stdout, "a.md\nlink_file.md\nreal/c.md\nsub/b.md\n");
    Ok(())
}
