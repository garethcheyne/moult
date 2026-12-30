//! Builds a `Tree` from a listing made somewhere else, such as on a server.

use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashSet},
    path::{Path, PathBuf},
};

use super::{join, Big, Dir, Tree, BIGGEST, KEEP_FOLDER};

/// Takes folders and files in the order `find` lists them: each folder before
/// what is inside it. `depth` counts from the root, whose own depth is 0.
pub struct Builder {
    path: PathBuf,
    /// The folder being read and those around it, from the root down.
    open: Vec<Dir>,
    seen: HashSet<u64>,
    biggest: BinaryHeap<Reverse<(Big, PathBuf)>>,
    pub files: u64,
}

impl Builder {
    pub fn new(root: &str) -> Builder {
        Builder {
            path: root.into(),
            open: vec![Dir {
                name: root.into(),
                ..Dir::default()
            }],
            seen: HashSet::new(),
            biggest: BinaryHeap::new(),
            files: 0,
        }
    }

    pub fn folder(&mut self, depth: usize, name: &str, modified: u64) {
        if depth == 0 || depth > self.open.len() {
            return;
        }
        close(&mut self.open, depth);
        self.open.push(Dir {
            name: name.into(),
            newest: modified,
            ..Dir::default()
        });
    }

    /// `linked` is the file's number if it has several names, so it counts
    /// once. `name` is only needed for files worth showing by themselves.
    pub fn file(&mut self, depth: usize, bytes: u64, modified: u64, linked: Option<u64>, name: Option<&str>) {
        if depth == 0 || depth > self.open.len() {
            return;
        }
        close(&mut self.open, depth);
        self.files += 1;
        let again = linked.is_some_and(|id| !self.seen.insert(id));
        let dir = self.open.last_mut().expect("the root stays open");
        dir.files += 1;
        dir.newest = dir.newest.max(modified);
        if again {
            return;
        }
        dir.bytes += bytes;
        let Some(name) = name.filter(|_| bytes >= KEEP_FOLDER) else {
            return;
        };
        let big = Big {
            bytes,
            modified,
            name: name.into(),
        };
        dir.big.push(big.clone());
        let small =
            self.biggest.len() >= BIGGEST && self.biggest.peek().is_some_and(|Reverse((b, _))| b.bytes >= bytes);
        if !small {
            let parent = self.open[1..].iter().fold(self.path.clone(), |p, d| join(&p, &d.name));
            offer(&mut self.biggest, big, parent);
        }
    }

    /// Folders that couldn't be opened. Which ones isn't known.
    pub fn unreadable(&mut self, count: u64) {
        self.open[0].unreadable = count;
    }

    /// What has been listed so far.
    pub fn snapshot(&self) -> Tree {
        let mut open = self.open.clone();
        close(&mut open, 1);
        finish(self.path.clone(), open.remove(0), self.biggest.clone())
    }

    /// Builds from totals, as `du` gives them: the bytes of each folder with
    /// everything in it, and the larger files.
    pub fn totals(root: &str, folders: &[(String, u64)], files: &[(String, u64)], unreadable: u64) -> Tree {
        let base = root.trim_end_matches('/');
        let names = |path: &str| -> Option<Vec<String>> {
            let inside = path.strip_prefix(base)?;
            (inside.is_empty() || inside.starts_with('/'))
                .then(|| inside.split('/').filter(|n| !n.is_empty()).map(Into::into).collect())
        };
        let mut top = Dir {
            name: root.into(),
            ..Dir::default()
        };
        for (path, bytes) in folders {
            let Some(names) = names(path) else { continue };
            // A folder is never smaller than what is in it, so its parents are kept too.
            if names.is_empty() || *bytes >= KEEP_FOLDER {
                at(&mut top, &names).bytes = *bytes;
            }
        }
        let mut biggest = BinaryHeap::new();
        for (path, bytes) in files {
            let Some(mut names) = names(path) else { continue };
            let Some(name) = names.pop().filter(|_| *bytes >= KEEP_FOLDER) else {
                continue;
            };
            let big = Big {
                bytes: *bytes,
                modified: 0,
                name: name.into(),
            };
            at(&mut top, &names).big.push(big.clone());
            let parent = names.iter().fold(PathBuf::from(root), |p, n| join(&p, n));
            offer(&mut biggest, big, parent);
        }
        top.unreadable = unreadable;
        finish(root.into(), top, biggest)
    }
}

fn at<'a>(dir: &'a mut Dir, names: &[String]) -> &'a mut Dir {
    names.iter().fold(dir, |d, n| {
        let i = d.dirs.iter().position(|x| *x.name == **n).unwrap_or_else(|| {
            d.dirs.push(Dir {
                name: n.as_str().into(),
                ..Dir::default()
            });
            d.dirs.len() - 1
        });
        &mut d.dirs[i]
    })
}

fn offer(heap: &mut BinaryHeap<Reverse<(Big, PathBuf)>>, big: Big, parent: PathBuf) {
    heap.push(Reverse((big, parent)));
    if heap.len() > BIGGEST {
        heap.pop();
    }
}

/// Adds the innermost folders to those around them until `keep` are open.
fn close(open: &mut Vec<Dir>, keep: usize) {
    while open.len() > keep.max(1) {
        let done = open.pop().expect("longer than one");
        let above = open.last_mut().expect("the root stays open");
        above.bytes += done.bytes;
        above.files += done.files;
        above.newest = above.newest.max(done.newest);
        if done.bytes >= KEEP_FOLDER {
            above.dirs.push(done);
        }
    }
}

fn finish(path: PathBuf, mut root: Dir, biggest: BinaryHeap<Reverse<(Big, PathBuf)>>) -> Tree {
    fn sort(d: &mut Dir) {
        d.dirs.sort_by_key(|x| Reverse(x.bytes));
        d.big.sort_by_key(|x| Reverse(x.bytes));
        d.dirs.iter_mut().for_each(sort);
    }
    sort(&mut root);
    let mut biggest: Vec<_> = biggest
        .into_iter()
        .map(|Reverse((b, p))| b.entry(Path::new(&p)))
        .collect();
    biggest.sort_by_key(|e| Reverse(e.bytes));
    Tree { root, path, biggest }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn adds_up_a_listing_and_counts_linked_files_once() {
        let mut b = Builder::new("/");
        b.folder(1, "var", 5);
        b.folder(2, "lib", 5);
        b.file(3, 4 * MB, 9, Some(7), Some("db"));
        b.file(3, 10, 9, None, None);
        b.folder(2, "Lib", 5);
        b.file(3, 4 * MB, 9, Some(7), Some("db-again"));
        b.file(2, 2 * MB, 9, None, Some("top.log"));
        let half = b.snapshot();
        b.file(1, 3 * MB, 1, None, Some("swap.img"));
        let t = b.snapshot();
        assert_eq!((half.bytes(), t.bytes()), (6 * MB + 10, 9 * MB + 10));
        assert_eq!(b.files, 5);
        assert_eq!(t.size(Path::new("/var/lib")), 4 * MB + 10);
        assert_eq!(t.size(Path::new("/var/LIB")), 0, "case matters on a server");
        let var = t.list(Path::new("/var"), 9).unwrap();
        let paths: Vec<_> = var.children.iter().map(|c| c.path.to_str().unwrap()).collect();
        assert_eq!(paths, ["/var/lib", "/var/top.log"]);
        assert_eq!(t.biggest()[0].path.to_str(), Some("/var/lib/db"));
        assert_eq!(t.map(Path::new("/")).unwrap().children.len(), 2);
    }

    #[test]
    fn builds_from_totals() {
        let folders = [
            ("/data/a/b", 5 * MB),
            ("/data/a", 7 * MB),
            ("/data/tiny", 9),
            ("/data", 8 * MB),
        ];
        let folders = folders.map(|(p, n)| (p.to_string(), n));
        let t = Builder::totals("/data", &folders, &[("/data/a/b/x.iso".into(), 4 * MB)], 2);
        assert_eq!((t.bytes(), t.size(Path::new("/data/a/b"))), (8 * MB, 5 * MB));
        assert_eq!(t.biggest()[0].path.to_str(), Some("/data/a/b/x.iso"));
        assert_eq!(t.list(Path::new("/data"), 9).unwrap().children.len(), 1);
        assert!(t.map(Path::new("/database")).is_none());
    }
}
