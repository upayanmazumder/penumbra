//! Finding plugin and hook files.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Lists regular files that pass `keep`, by file name.
///
/// Later directories override earlier ones when a file name repeats. Missing directories are
/// skipped. The result is sorted by file name.
pub(crate) fn collect(dirs: &[PathBuf], keep: impl Fn(&Path) -> bool) -> Vec<(String, PathBuf)> {
    let mut files = BTreeMap::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let is_file = fs::metadata(&path).is_ok_and(|meta| meta.is_file());
            let name = entry.file_name().into_string();
            if let (true, Ok(name)) = (is_file && keep(&path), name) {
                files.insert(name, path);
            }
        }
    }
    files.into_iter().collect()
}

/// Returns true for a file with any execute bit.
pub(crate) fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
}

/// Returns true when the file has the extension.
pub(crate) fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension().is_some_and(|e| e == ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, mode: u32) {
        let path = dir.join(name);
        fs::write(&path, "x").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn later_dirs_override_by_name() {
        let system = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        write(system.path(), "b.lua", 0o644);
        write(system.path(), "a.lua", 0o644);
        write(user.path(), "b.lua", 0o644);
        write(user.path(), "c.txt", 0o644);
        let missing = system.path().join("missing");
        let dirs = [missing, system.path().to_owned(), user.path().to_owned()];
        let found = collect(&dirs, |path| has_extension(path, "lua"));
        assert_eq!(
            found,
            vec![
                ("a.lua".to_owned(), system.path().join("a.lua")),
                ("b.lua".to_owned(), user.path().join("b.lua")),
            ]
        );
    }

    #[test]
    fn skips_directories_and_plain_files_for_hooks() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "run", 0o755);
        write(dir.path(), "notes", 0o644);
        fs::create_dir(dir.path().join("sub")).unwrap();
        let found = collect(&[dir.path().to_owned()], is_executable);
        assert_eq!(found, vec![("run".to_owned(), dir.path().join("run"))]);
    }
}
