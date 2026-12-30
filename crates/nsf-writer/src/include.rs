//! Find the files that LotusScript includes with `%INCLUDE`.

use std::path::{Component, Path, PathBuf};

/// Larger files are not read.
const MAX_SIZE: u64 = 16 << 20;

/// The folders with files for `%INCLUDE`, such as the program folder of Notes.
#[derive(Debug, Clone, Default)]
pub struct IncludeFolders(Vec<PathBuf>);

impl IncludeFolders {
    /// The first folder with a file counts.
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self(folders)
    }

    pub fn folders(&self) -> &[PathBuf] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The contents of a file, as [`compile_scripts`](crate::compile_scripts)
    /// needs them. The name is that in the script.
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let mut paths = self.0.iter().filter_map(|f| include_path(f, name));
        let path = paths.find(|path| {
            let state = std::fs::metadata(path);
            state.is_ok_and(|s| s.is_file() && s.len() <= MAX_SIZE)
        })?;
        std::fs::read(path).ok()
    }
}

/// The path of an included file in a folder. Like Notes, this adds `.lss` to a
/// name without an extension.
///
/// Scripts can come from others, so they must not lead out of the folder or to
/// other computers. For such names, the result is `None`.
pub fn include_path(folder: &Path, name: &str) -> Option<PathBuf> {
    let mut path = PathBuf::from(name.replace('\\', "/"));
    let is_inside = path.components().all(|c| matches!(c, Component::Normal(_)));
    if !is_inside || path.file_name().is_none() {
        return None;
    }
    if path.extension().is_none() {
        path.set_extension("lss");
    }
    Some(folder.join(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_in_the_folder() {
        let folder = Path::new("scripts");
        let path = |name: &str| include_path(folder, name);
        assert_eq!(path("const"), Some(folder.join("const.lss")));
        assert_eq!(path("a\\b.txt"), Some(folder.join("a").join("b.txt")));
        for wrong in ["", "..\\a.lss", "a/../../b", "/a.lss", "\\\\server\\a.lss"] {
            assert_eq!(path(wrong), None, "{wrong}");
        }
        #[cfg(windows)]
        assert_eq!(path("C:\\a.lss"), None);
    }
}
