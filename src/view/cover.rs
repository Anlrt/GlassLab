use std::cell::Cell;
use std::collections::HashMap;
use wgpu::{TextureDimension, TextureFormat, TextureUsages, TextureView};

/// An immutable snapshot of a host-provided view and its content version.
/// Draw it with [super::Canvas::cover]. Cloning retains a handle, never pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Cover {
    id: u64,
    revision: u64,
    pub(super) view: TextureView,
}

impl Cover {
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn size(&self) -> super::Size {
        let t = self.view.texture();
        (t.width(), t.height())
    }

    fn bytes(&self) -> u64 {
        let (w, h) = self.size();
        u64::from(w) * u64::from(h) * 4
    }
}

struct Entry {
    cover: Cover,
    touched: Cell<u64>,
}

/// Bounded, least-recently-used cover views for one device. The host owns
/// loading, uploads and revision assignment. Entries are keyed by stable IDs,
/// independent of grid slots. See `docs/covers.md` for the lifetime contract.
pub struct CoverCache {
    entries: HashMap<u64, Entry>,
    max_entries: usize,
    max_bytes: u64,
    bytes: u64,
    clock: Cell<u64>,
}

impl CoverCache {
    /// Either limit may be zero to disable caching.
    pub fn new(max_entries: usize, max_bytes: u64) -> Self {
        Self {
            entries: HashMap::new(),
            max_entries,
            max_bytes,
            bytes: 0,
            clock: Cell::new(0),
        }
    }

    fn tick(&self) -> u64 {
        let t = self.clock.get().wrapping_add(1);
        self.clock.set(t);
        t
    }

    /// Touch and return only the exact requested version. On a miss, draw
    /// your placeholder and schedule a load outside the composition pass.
    pub fn get(&self, id: u64, revision: u64) -> Option<&Cover> {
        let entry = self.entries.get(&id)?;
        if entry.cover.revision != revision {
            return None;
        }
        entry.touched.set(self.tick());
        Some(&entry.cover)
    }

    /// Retain the default view of a single-sample, single-mip 2D RGBA8 or
    /// BGRA8 Unorm texture (linear or sRGB, straight alpha). It must support
    /// TEXTURE_BINDING and belong to the renderer's device. No upload occurs.
    ///
    /// Rejects unsuitable parent textures, oversized entries, regressions
    /// and different views at the same revision without evicting any entry.
    /// Check asynchronous completions against the host's current revision
    /// before insertion. Eviction removes all history for an ID.
    pub fn insert(&mut self, id: u64, revision: u64, view: &TextureView) -> bool {
        let t = view.texture();
        if self.max_entries == 0
            || t.dimension() != TextureDimension::D2
            || t.depth_or_array_layers() != 1
            || t.sample_count() != 1
            || t.mip_level_count() != 1
            || !t.usage().contains(TextureUsages::TEXTURE_BINDING)
            || !matches!(
                t.format(),
                TextureFormat::Rgba8Unorm
                    | TextureFormat::Rgba8UnormSrgb
                    | TextureFormat::Bgra8Unorm
                    | TextureFormat::Bgra8UnormSrgb
            )
        {
            return false;
        }
        if let Some(entry) = self.entries.get(&id) {
            if revision < entry.cover.revision {
                return false;
            }
            if revision == entry.cover.revision {
                if view != &entry.cover.view {
                    return false;
                }
                entry.touched.set(self.tick());
                return true;
            }
        }
        let cover = Cover {
            id,
            revision,
            view: view.clone(),
        };
        let bytes = cover.bytes();
        if bytes > self.max_bytes {
            return false;
        }
        self.remove(id);
        while self.len() >= self.max_entries || self.bytes > self.max_bytes - bytes {
            let (&victim, _) = self
                .entries
                .iter()
                .min_by_key(|(id, e)| (e.touched.get(), **id))
                .expect("a single entry fits both limits");
            self.remove(victim);
        }
        self.bytes += bytes;
        self.entries.insert(
            id,
            Entry {
                cover,
                touched: Cell::new(self.tick()),
            },
        );
        true
    }

    /// Forget a cover. Drawings and in-flight frames retain their own handles.
    pub fn remove(&mut self, id: u64) {
        if let Some(entry) = self.entries.remove(&id) {
            self.bytes -= entry.cover.bytes();
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Pixel payload of resident entries, excluding driver alignment and
    /// references held elsewhere. Shared textures count once per entry.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Drop all cache references before switching devices.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
        self.clock.set(0);
    }
}
