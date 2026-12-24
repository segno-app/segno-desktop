//! Covers as textures: read and decoded off the main thread, the last ones kept in memory (REQ-BRW-11, REQ-SPD-03).

use std::{cell::RefCell, collections::HashMap, path::Path, rc::Rc};

use gtk::{gdk, gio, glib, prelude::*};
use segno_client::{api::Cover, library::Library};

use crate::theme;

/// About 160 covers of Home, Albums and lists and a few large ones.
const MOST_BYTES: usize = 160 << 20;

type Key = (String, u32);

#[derive(Default)]
struct Memory {
    textures: HashMap<Key, (gdk::Texture, u64)>,
    bytes: usize,
    clock: u64,
}

pub struct Pictures {
    library: Library,
    memory: RefCell<Memory>,
}

/// In which of Segno's sizes a place shows its cover: always the same one, whatever the window and the screen's scale,
/// so that no cover gets sharper while the window changes its size (design guide, Pictures).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Picture {
    /// The queue, the player bar, songs and artists in rows, what Show All adds in Search, and the backdrop.
    #[default]
    Small = 192,
    /// Every cover that opens an album or a playlist. The page shows it until its own is here.
    Middle = 472,
    /// The large cover of an album, artist or playlist page.
    Page = 960,
    NowPlaying = 1440,
}

impl Pictures {
    pub fn new(library: Library) -> Rc<Self> {
        Rc::new(Self { library, memory: RefCell::default() })
    }

    /// The next larger one when this Segno does not have it.
    pub fn size_of(&self, picture: Picture) -> u32 {
        self.library.cover_size(picture as u32)
    }

    /// Without waiting, when it was shown a moment ago. A larger one is as good.
    pub fn ready(&self, cover: &Cover, size: u32) -> Option<gdk::Texture> {
        let memory = &mut *self.memory.borrow_mut();
        memory.clock += 1;
        let large_enough = memory.textures.keys().filter(|(id, had)| *id == cover.id && *had >= size);
        let key = large_enough.min_by_key(|(_, had)| *had)?.clone();
        let (texture, used) = memory.textures.get_mut(&key)?;
        *used = memory.clock;
        Some(texture.clone())
    }

    /// The largest that is in memory, whatever size was asked for.
    pub fn any(&self, cover: &Cover) -> Option<gdk::Texture> {
        let memory = self.memory.borrow();
        let same = memory.textures.iter().filter(|((id, _), _)| *id == cover.id);
        same.max_by_key(|((_, size), _)| *size).map(|(_, (texture, _))| texture.clone())
    }

    /// `None` when Segno has none or does not answer.
    pub async fn load(&self, cover: &Cover, size: u32) -> Option<gdk::Texture> {
        if let Some(texture) = self.ready(cover, size) {
            return Some(texture);
        }
        let picture = self.picture(cover, size).await?;
        let (width, height) = (picture.width() as i32, picture.height() as i32);
        let bytes = glib::Bytes::from_owned(picture.into_raw());
        let format = gdk::MemoryFormat::R8g8b8a8;
        let texture = gdk::MemoryTexture::new(width, height, format, &bytes, width as usize * 4).upcast();
        self.keep((cover.id.clone(), size), &texture);
        Some(texture)
    }

    /// Reads it already, because it will probably be shown soon.
    pub fn expect(self: &Rc<Self>, cover: &Cover, picture: Picture) -> glib::JoinHandle<()> {
        let (this, cover, size) = (self.clone(), cover.clone(), self.size_of(picture));
        glib::spawn_future_local(async move { _ = this.load(&cover, size).await })
    }

    pub async fn few_colours(&self, cover: &Cover) -> Option<[[f32; 3]; 64]> {
        self.picture(cover, self.size_of(Picture::Small)).await.map(|picture| theme::few_colours(&picture))
    }

    async fn picture(&self, cover: &Cover, size: u32) -> Option<image::RgbaImage> {
        #[cfg(debug_assertions)]
        let cover = &crate::driving::original(cover);
        let file = self.library.cover(cover, size).await.ok()?;
        if let Some(picture) = decode(&file).await {
            return Some(picture);
        }
        // The file is damaged.
        let file = self.library.cover_again(cover, size).await.ok()?;
        decode(&file).await
    }

    fn keep(&self, key: Key, texture: &gdk::Texture) {
        let size = |texture: &gdk::Texture| texture.width() as usize * texture.height() as usize * 4;
        let memory = &mut *self.memory.borrow_mut();
        memory.clock += 1;
        memory.bytes += size(texture);
        if let Some((old, _)) = memory.textures.insert(key, (texture.clone(), memory.clock)) {
            memory.bytes -= size(&old);
        }
        if memory.bytes > MOST_BYTES {
            let mut oldest: Vec<_> =
                memory.textures.iter().map(|(key, (_, used))| (*used, key.clone())).collect();
            oldest.sort_unstable();
            for (_, key) in oldest {
                if memory.bytes <= MOST_BYTES / 4 * 3 {
                    break;
                }
                if let Some((old, _)) = memory.textures.remove(&key) {
                    memory.bytes -= size(&old);
                }
            }
        }
    }
}

async fn decode(file: &Path) -> Option<image::RgbaImage> {
    let file = file.to_owned();
    let read = move || {
        let reader = image::ImageReader::open(&file).ok()?.with_guessed_format().ok()?;
        reader.decode().inspect_err(|error| tracing::warn!(?file, %error, "a cover is damaged")).ok()
    };
    gio::spawn_blocking(read).await.ok()?.map(image::DynamicImage::into_rgba8)
}
