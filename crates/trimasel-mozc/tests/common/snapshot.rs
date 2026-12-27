use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

type Listing = BTreeMap<PathBuf, (u64, SystemTime)>;

/// Only a missing profile root counts as absent. A partial traversal cannot
/// establish that an existing desktop IME profile was left untouched.
pub fn snapshot(dir: &Path) -> io::Result<Option<Listing>> {
    if !dir.try_exists()? {
        return Ok(None);
    }
    let mut map = Listing::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(d)? {
            let entry = entry?;
            let path = entry.path();
            let metadata = entry.metadata()?;
            let relative = path.strip_prefix(dir).unwrap().to_path_buf();
            map.insert(relative, (metadata.len(), metadata.modified()?));
            if metadata.is_dir() {
                stack.push(path);
            }
        }
    }
    Ok(Some(map))
}
