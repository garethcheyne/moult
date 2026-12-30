//! Every folder on a drive, with its size on disk.
//!
//! Reads directory listings that include each file's ID and the space it takes
//! up, so files with several names count once and online-only files count as
//! nothing. Works without administrator rights, but some folders stay closed.

mod built;
pub use built::Builder;

use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};

use rayon::prelude::*;
use serde::Serialize;

use crate::Progress;

/// Smaller folders are counted in their parent but not kept, to save memory.
const KEEP_FOLDER: u64 = 1 << 20;
/// Files at least this big are kept by name.
const KEEP_FILE: u64 = 16 << 20;
const BIGGEST: usize = 200;
/// How deep the folders go that can be shown before the walk ends.
const LIVE_DEPTH: usize = 6;

#[derive(Debug, Default, Clone)]
struct Dir {
    name: Box<str>,
    bytes: u64,
    files: u64,
    newest: u64,
    unreadable: u64,
    /// Largest first.
    dirs: Vec<Dir>,
    big: Vec<Big>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Big {
    bytes: u64,
    modified: u64,
    name: Box<str>,
}

#[derive(Debug, Default, Clone)]
pub struct Tree {
    root: Dir,
    path: PathBuf,
    biggest: Vec<Entry>,
}

/// A folder or file, as the interface shows it.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub folder: bool,
    pub bytes: u64,
    pub files: u64,
    /// Unix milliseconds of the newest thing inside.
    pub modified: u64,
    pub unreadable: u64,
    pub children: Vec<Entry>,
}

/// A walk of one drive. `snapshot` can be called from another thread while `run` works.
pub struct DriveScan {
    path: PathBuf,
    pub progress: Progress,
    live: Arc<Live>,
    seen: Option<Seen>,
    biggest: Mutex<BinaryHeap<Reverse<(Big, PathBuf)>>>,
    /// Files smaller than this can't be among the biggest.
    floor: AtomicU64,
    /// The pnpm store, walked first so files shared with it count there.
    first: Mutex<Option<(PathBuf, Dir, Arc<Live>)>>,
}

/// A folder's running totals while the walk goes on. Folders deeper than
/// `LIVE_DEPTH` add to the one above them.
#[derive(Default)]
struct Live {
    name: Box<str>,
    bytes: AtomicU64,
    files: AtomicU64,
    newest: AtomicU64,
    unreadable: AtomicU64,
    big: Mutex<Vec<Big>>,
    dirs: Mutex<Vec<Arc<Live>>>,
}

impl Live {
    fn named(name: &str) -> Arc<Live> {
        Arc::new(Live {
            name: name.into(),
            ..Live::default()
        })
    }
    fn totals(&self) -> Dir {
        let get = |a: &AtomicU64| a.load(Ordering::Relaxed);
        let mut out = Dir {
            name: self.name.clone(),
            bytes: get(&self.bytes),
            files: get(&self.files),
            newest: get(&self.newest),
            unreadable: get(&self.unreadable),
            big: self.big.lock().unwrap().clone(),
            dirs: Vec::new(),
        };
        let dirs = self.dirs.lock().unwrap().clone();
        out.adopt(dirs.iter().map(|d| d.totals()).collect());
        out
    }
}

/// Which files have been counted, one bit per NTFS file record.
struct Seen(Vec<AtomicU64>);
impl Seen {
    fn new() -> Seen {
        // 268 million files; untouched pages of this never use real memory.
        Seen((0..1 << 22).map(|_| AtomicU64::new(0)).collect())
    }
    /// Whether this is the first time. The low 48 bits of an ID are its record number.
    fn first(&self, id: u64) -> bool {
        let n = (id & 0xffff_ffff_ffff) as usize;
        self.0
            .get(n / 64)
            .is_none_or(|w| w.fetch_or(1 << (n % 64), Ordering::Relaxed) & (1 << (n % 64)) == 0)
    }
}

impl DriveScan {
    /// For a drive such as `C:`.
    pub fn new(drive: &str) -> DriveScan {
        let path = PathBuf::from(format!("{drive}\\"));
        // Servers often call their disks NTFS, but their file numbers can repeat.
        let ntfs = crate::drive_kind(&path) != Some(crate::DriveKind::Network) && sys::is_ntfs(&path);
        DriveScan::folder(path, ntfs)
    }
    fn folder(path: PathBuf, ntfs: bool) -> DriveScan {
        DriveScan {
            live: Live::named(path.to_string_lossy().trim_end_matches('\\')),
            path,
            progress: Progress::default(),
            seen: ntfs.then(Seen::new),
            biggest: Mutex::default(),
            floor: AtomicU64::new(KEEP_FILE),
            first: Mutex::default(),
        }
    }

    /// Reads the whole drive. `None` if it was cancelled or can't be read.
    pub fn run(&self) -> Option<Tree> {
        let pool = rayon::ThreadPoolBuilder::new()
            .stack_size(16 * 1024 * 1024)
            .build()
            .ok()?;
        let root = pool.install(|| {
            if let Some(store) = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join(r"pnpm\store")) {
                if store.starts_with(&self.path) && store.is_dir() {
                    let live = Live::named("store");
                    let dir = self.dir(&store, "store".into(), &live, LIVE_DEPTH);
                    *self.first.lock().unwrap() = Some((store, dir, live));
                }
            }
            self.dir(&self.path, self.live.name.clone(), &self.live, 0)
        });
        if self.progress.is_cancelled() || (root.unreadable > 0 && root.files == 0) {
            return None;
        }
        Some(self.tree(root))
    }

    /// What has been read so far.
    pub fn snapshot(&self) -> Tree {
        self.tree(self.live.totals())
    }

    fn tree(&self, root: Dir) -> Tree {
        let found = self.biggest.lock().unwrap().clone();
        let mut biggest: Vec<_> = found.into_iter().map(|Reverse((b, p))| b.entry(&p)).collect();
        biggest.sort_by_key(|e| Reverse(e.bytes));
        Tree {
            root,
            path: self.path.clone(),
            biggest,
        }
    }

    fn dir(&self, path: &Path, name: Box<str>, live: &Arc<Live>, depth: usize) -> Dir {
        let mut out = Dir { name, ..Dir::default() };
        if self.progress.is_cancelled() {
            return out;
        }
        let mut subs: Vec<Box<str>> = Vec::new();
        let read = sys::list(path, |f| {
            out.newest = out.newest.max(f.modified);
            if f.folder {
                subs.push(f.name.into());
                return;
            }
            out.files += 1;
            if f.bytes == 0 || self.seen.as_ref().is_some_and(|s| !s.first(f.id)) {
                return;
            }
            out.bytes += f.bytes;
            if f.bytes >= KEEP_FILE {
                let big = Big {
                    bytes: f.bytes,
                    modified: f.modified,
                    name: f.name.into(),
                };
                self.offer(&big, path);
                out.big.push(big);
            }
        });
        out.unreadable += u64::from(!read);
        self.progress.files.fetch_add(out.files, Ordering::Relaxed);
        live.bytes.fetch_add(out.bytes, Ordering::Relaxed);
        live.files.fetch_add(out.files, Ordering::Relaxed);
        live.newest.fetch_max(out.newest, Ordering::Relaxed);
        live.unreadable.fetch_add(out.unreadable, Ordering::Relaxed);
        if depth <= LIVE_DEPTH && !out.big.is_empty() {
            live.big.lock().unwrap().extend(out.big.iter().cloned());
        }

        // Windows keeps second names for its files in WinSxS. Walk that last, so they count where they are used.
        let late = subs
            .iter()
            .position(|s| s.eq_ignore_ascii_case("WinSxS"))
            .map(|i| subs.swap_remove(i));
        let mut dirs: Vec<Dir> = subs
            .into_par_iter()
            .map(|n| self.sub(path, n, live, depth + 1))
            .collect();
        dirs.extend(late.map(|n| self.sub(path, n, live, depth + 1)));
        out.adopt(dirs);
        out.big.sort_by_key(|b| Reverse(b.bytes));
        out
    }

    fn sub(&self, parent: &Path, name: Box<str>, above: &Arc<Live>, depth: usize) -> Dir {
        let path = parent.join(&*name);
        if &*name == "store" {
            let mut first = self.first.lock().unwrap();
            if first.as_ref().is_some_and(|(p, ..)| *p == path) {
                let (_, dir, live) = first.take().expect("checked above");
                above.dirs.lock().unwrap().push(live);
                return dir;
            }
        }
        if depth > LIVE_DEPTH {
            return self.dir(&path, name, above, depth);
        }
        let live = Live::named(&name);
        above.dirs.lock().unwrap().push(live.clone());
        self.dir(&path, name, &live, depth)
    }

    fn offer(&self, big: &Big, parent: &Path) {
        if big.bytes < self.floor.load(Ordering::Relaxed) {
            return;
        }
        let mut heap = self.biggest.lock().unwrap();
        heap.push(Reverse((big.clone(), parent.into())));
        if heap.len() > BIGGEST {
            heap.pop();
            if let Some(Reverse((b, _))) = heap.peek() {
                self.floor.store(b.bytes, Ordering::Relaxed);
            }
        }
    }
}

/// Whether a path is on a server, where names are joined with `/` and case matters.
fn remote(path: &Path) -> bool {
    path.to_str().is_some_and(|p| p.starts_with('/'))
}

fn join(parent: &Path, name: &str) -> PathBuf {
    if remote(parent) {
        let p = parent.to_string_lossy();
        return format!("{}/{name}", p.trim_end_matches('/')).into();
    }
    parent.join(name)
}

impl Big {
    fn entry(&self, parent: &Path) -> Entry {
        Entry {
            name: self.name.to_string(),
            path: join(parent, &self.name),
            bytes: self.bytes,
            files: 1,
            modified: self.modified,
            ..Entry::default()
        }
    }
}

impl Dir {
    /// Adds folders to this one's totals, and keeps those worth keeping.
    fn adopt(&mut self, mut dirs: Vec<Dir>) {
        for d in &dirs {
            self.bytes += d.bytes;
            self.files += d.files;
            self.newest = self.newest.max(d.newest);
            self.unreadable += d.unreadable;
        }
        dirs.retain(|d| d.bytes >= KEEP_FOLDER);
        dirs.sort_by_key(|d| Reverse(d.bytes));
        dirs.shrink_to_fit();
        self.dirs = dirs;
    }
    fn entry(&self, path: PathBuf) -> Entry {
        Entry {
            name: self.name.to_string(),
            path,
            folder: true,
            bytes: self.bytes,
            files: self.files,
            modified: self.newest,
            unreadable: self.unreadable,
            children: Vec::new(),
        }
    }
    /// Children worth drawing: at least `min` bytes, for `depth` levels.
    fn nested(&self, path: PathBuf, depth: u32, min: u64) -> Entry {
        let mut e = self.entry(path);
        if depth > 0 {
            let dirs = self.dirs.iter().take_while(|d| d.bytes >= min);
            e.children = dirs.map(|d| d.nested(join(&e.path, &d.name), depth - 1, min)).collect();
            e.children
                .extend(self.big.iter().take_while(|b| b.bytes >= min).map(|b| b.entry(&e.path)));
            e.children.sort_by_key(|c| Reverse(c.bytes));
        }
        e
    }
}

impl Tree {
    pub fn bytes(&self) -> u64 {
        self.root.bytes
    }
    pub fn biggest(&self) -> &[Entry] {
        &self.biggest
    }
    /// Takes something that was deleted out of the totals.
    pub fn forget(&mut self, path: &Path, size: u64) {
        fn cut(d: &mut Dir, names: &[String], size: u64) -> (u64, u64) {
            let Some((name, below)) = names.split_first() else {
                return (0, 0);
            };
            let same = |n: &str| n.to_lowercase() == *name;
            let gone = if below.is_empty() {
                if let Some(i) = d.dirs.iter().position(|x| same(&x.name)) {
                    let x = d.dirs.remove(i);
                    (x.bytes, x.files)
                } else {
                    d.big.retain(|b| !same(&b.name));
                    (size, 1)
                }
            } else {
                d.dirs
                    .iter_mut()
                    .find(|x| same(&x.name))
                    .map_or((size, 1), |x| cut(x, below, size))
            };
            d.bytes = d.bytes.saturating_sub(gone.0);
            d.files = d.files.saturating_sub(gone.1);
            d.dirs.sort_by_key(|x| Reverse(x.bytes));
            gone
        }
        let Ok(inside) = path.strip_prefix(&self.path) else {
            return;
        };
        let names: Vec<_> = inside
            .components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect();
        cut(&mut self.root, &names, size);
        self.biggest.retain(|f| !f.path.starts_with(path));
    }
    fn find(&self, path: &Path) -> Option<&Dir> {
        if remote(&self.path) {
            let root = self.path.to_str()?.trim_end_matches('/');
            let inside = path.to_str()?.strip_prefix(root)?;
            if !inside.is_empty() && !inside.starts_with('/') {
                return None;
            }
            return inside
                .split('/')
                .filter(|n| !n.is_empty())
                .try_fold(&self.root, |d, n| d.dirs.iter().find(|x| *x.name == *n));
        }
        path.strip_prefix(&self.path)
            .ok()?
            .components()
            .try_fold(&self.root, |d, c| {
                let name = c.as_os_str().to_str()?;
                d.dirs.iter().find(|x| x.name.eq_ignore_ascii_case(name))
            })
    }
    /// A folder's size, or 0 if it is small or wasn't found.
    pub fn size(&self, path: &Path) -> u64 {
        self.find(path).map_or(0, |d| d.bytes)
    }
    /// A folder and three levels below it, for the map.
    pub fn map(&self, path: &Path) -> Option<Entry> {
        let d = self.find(path)?;
        Some(d.nested(path.into(), 3, (d.bytes / 400).max(1)))
    }
    /// What is directly inside a folder, largest first, at most `limit` entries.
    /// Folders have their size from the scan; files are read now, except on a server.
    pub fn list(&self, path: &Path, limit: usize) -> Option<Entry> {
        let d = self.find(path)?;
        let mut e = d.entry(path.into());
        e.children = d.dirs.iter().map(|d| d.entry(join(path, &d.name))).collect();
        if remote(path) {
            e.children.extend(d.big.iter().map(|b| b.entry(path)));
        } else {
            sys::list(path, |f| {
                if !f.folder && f.bytes > 0 {
                    let big = Big {
                        bytes: f.bytes,
                        modified: f.modified,
                        name: f.name.into(),
                    };
                    e.children.push(big.entry(path));
                }
            });
        }
        e.children.sort_by_key(|c| Reverse(c.bytes));
        e.children.truncate(limit);
        Some(e)
    }
}

struct File<'a> {
    name: &'a str,
    id: u64,
    /// Space taken up on disk.
    bytes: u64,
    modified: u64,
    folder: bool,
}

#[cfg(windows)]
mod sys {
    use std::{
        cell::RefCell,
        mem::{offset_of, size_of},
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
        path::Path,
        ptr,
    };

    use windows_sys::Win32::Storage::FileSystem::{
        FileIdBothDirectoryInfo, GetFileInformationByHandleEx, GetVolumeInformationW, FILE_ID_BOTH_DIR_INFO,
    };

    use super::File;

    const FOLDER: u32 = 0x10;
    const LINK: u32 = 0x400;
    /// Opening it would fetch it from the cloud.
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    /// The tag bit for links that stand for another place.
    const SURROGATE: u32 = 0x2000_0000;

    pub fn is_ntfs(root: &Path) -> bool {
        let root: Vec<u16> = root.to_string_lossy().encode_utf16().chain([0]).collect();
        let mut fs = [0u16; 16];
        // SAFETY: `root` ends in a null, `fs` is passed with its length, and the rest may be null.
        let ok = unsafe {
            GetVolumeInformationW(
                root.as_ptr(),
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                fs.as_mut_ptr(),
                fs.len() as u32,
            )
        };
        ok != 0 && String::from_utf16_lossy(&fs).starts_with("NTFS")
    }

    /// Calls `each` for everything in a folder except links. False if it couldn't be read.
    pub fn list(path: &Path, mut each: impl FnMut(File)) -> bool {
        thread_local!(static BUFFER: RefCell<Vec<u64>> = RefCell::new(vec![0; 8192]));
        let Ok(dir) = std::fs::OpenOptions::new()
            .access_mode(1) // FILE_LIST_DIRECTORY
            .share_mode(7)
            .custom_flags(0x0200_0000 | 0x0020_0000) // BACKUP_SEMANTICS | OPEN_REPARSE_POINT
            .open(path)
        else {
            return false;
        };
        BUFFER.with_borrow_mut(|buffer| {
            let size = buffer.len() * size_of::<u64>();
            loop {
                // SAFETY: the handle is open and the buffer is `size` writable bytes, aligned to 8.
                let ok = unsafe {
                    GetFileInformationByHandleEx(
                        dir.as_raw_handle() as _,
                        FileIdBothDirectoryInfo,
                        buffer.as_mut_ptr().cast(),
                        size as u32,
                    )
                };
                if ok == 0 {
                    const NO_MORE_FILES: i32 = 18;
                    return std::io::Error::last_os_error().raw_os_error() == Some(NO_MORE_FILES);
                }
                let mut at = 0usize;
                loop {
                    // SAFETY: Windows filled the buffer with entries linked by `NextEntryOffset`,
                    // each followed by `FileNameLength` bytes of name.
                    let (info, name) = unsafe {
                        let p = buffer.as_ptr().cast::<u8>().add(at);
                        let info = p.cast::<FILE_ID_BOTH_DIR_INFO>();
                        let len = (*info).FileNameLength as usize / 2;
                        let name = p.add(offset_of!(FILE_ID_BOTH_DIR_INFO, FileName)).cast::<u16>();
                        (&*info, std::slice::from_raw_parts(name, len))
                    };
                    let name = String::from_utf16_lossy(name);
                    let a = info.FileAttributes;
                    // For links, this field holds the kind of link.
                    let link = a & LINK != 0 && info.EaSize & SURROGATE != 0;
                    let folder = a & FOLDER != 0;
                    if name != "." && name != ".." && !link && !(folder && a & RECALL_ON_OPEN != 0) {
                        each(File {
                            name: &name,
                            id: info.FileId as u64,
                            bytes: info.AllocationSize.max(0) as u64,
                            // From 100 ns ticks since 1601 to milliseconds since 1970.
                            modified: (info.LastWriteTime / 10_000 - 11_644_473_600_000).max(0) as u64,
                            folder,
                        });
                    }
                    match info.NextEntryOffset as usize {
                        0 => break,
                        n => at += n,
                    }
                }
            }
        })
    }
}

#[cfg(not(windows))]
mod sys {
    use super::File;
    pub fn is_ntfs(_: &std::path::Path) -> bool {
        false
    }
    pub fn list(_: &std::path::Path, _: impl FnMut(File)) -> bool {
        false
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn counts_linked_files_once_and_never_follows_links() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path();
        fs::create_dir_all(p.join("a/deep")).unwrap();
        fs::create_dir(p.join("b")).unwrap();
        fs::write(p.join("a/deep/big"), vec![1; 20 << 20]).unwrap();
        fs::hard_link(p.join("a/deep/big"), p.join("b/again")).unwrap();
        fs::write(p.join("a/small"), vec![1; 2 << 20]).unwrap();
        let link = p.join("loop");
        let made = crate::quiet("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(p)
            .output()
            .unwrap();
        assert!(made.status.success());

        let scan = DriveScan::folder(p.into(), true);
        let tree = scan.run().unwrap();
        let live = scan.snapshot();
        assert_eq!(
            (live.bytes(), live.root.files),
            (22 << 20, 3),
            "running totals must match"
        );
        assert_eq!(live.map(p).unwrap().children.len(), tree.map(p).unwrap().children.len());
        assert_eq!(tree.bytes(), 22 << 20);
        assert_eq!(tree.root.files, 3);
        assert_eq!(tree.biggest().len(), 1);
        // The linked file counts under whichever name was read first.
        assert!(tree
            .list(p, 10)
            .unwrap()
            .children
            .iter()
            .any(|c| c.name == "a" && c.bytes >= 2 << 20));
        let a = tree.list(&p.join("A"), 10).unwrap();
        assert!(a
            .children
            .iter()
            .any(|c| c.name == "small" && c.bytes == 2 << 20 && !c.folder));
        let map = tree.map(p).unwrap();
        assert_eq!(map.bytes, 22 << 20);
        assert!(tree.map(&p.join("nope")).is_none());

        let mut tree = tree;
        let before = (tree.bytes(), tree.list(&p.join("a"), 9).unwrap().bytes);
        tree.forget(&p.join("a").join("small"), 2 << 20);
        assert_eq!(tree.bytes(), before.0 - (2 << 20));
        tree.forget(&p.join("a"), 0);
        assert_eq!(
            (tree.bytes(), tree.map(&p.join("a")).is_none()),
            (before.0 - before.1, true)
        );
    }
}
