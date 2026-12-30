//! HEIC and AVIF stills, decoded by the GDK-Pixbuf loaders installed on the computer.
//! GTK links GDK-Pixbuf already. A loader opens with the first such photo.
use super::*;
use gdk_pixbuf::{ffi, InterpType, Pixbuf, PixbufLoader};
use glib::translate::from_glib_full;
use gtk4::gdk_pixbuf;
use raster::Loaded;
use std::sync::{Arc, Mutex, PoisonError};

/// The longer side of a photo from the web or from a file that the person chose.
pub(super) const EDGE: u16 = 1024;

const NEEDS: &str = "On Debian and Ubuntu install heif-gdk-pixbuf and libheif-plugin-libde265. \
                     Fedora shows AVIF, and HEIC with libheif-freeworld from RPM Fusion.";

/// The pixels, their longer side no longer than asked, and the upright size of the file.
pub(super) type Decode = fn(&[u8], u16) -> Result<(api::Raster, (u32, u32)), String>;

/// A window decodes one photo at a time, because a loader holds the whole photo, some
/// 70 MB for 16 megapixels.
#[derive(Clone)]
pub(super) struct Codec(Arc<Mutex<Decode>>);

impl Default for Codec {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(installed)))
    }
}

#[cfg(test)]
impl Codec {
    pub fn decoding(decode: Decode) -> Self {
        Self(Arc::new(Mutex::new(decode)))
    }
}

pub(super) type Read = Box<dyn FnOnce() -> Option<Arc<Vec<u8>>> + Send>;

/// One picture on its way to the window's cache.
pub(super) struct Load {
    pub source: String,
    pub serial: u64,
    /// The device pixels that the picture has to cover, 0 along a side that is not known.
    pub cover: (u32, u32),
    pub codec: Codec,
    #[cfg(feature = "providers")]
    pub decoder: Option<api::providers::Decoder>,
    pub events: Sender<Action>,
}

impl Load {
    /// Read and decode on a thread of its own. False means that none could start.
    pub fn spawn(self, edge: u16, read: Read) -> bool {
        thread::Builder::new()
            .spawn(move || self.decode(read(), edge))
            .is_ok()
    }

    /// Take the bytes on a network worker. A photo leaves it free for the data reads.
    pub fn fetched(self, bytes: Option<Vec<u8>>) {
        let bytes = bytes.map(Arc::new);
        if !bytes.as_ref().is_some_and(|b| api::heif(b)) {
            return self.decode(bytes, EDGE);
        }
        let (source, serial, events) = (self.source.clone(), self.serial, self.events.clone());
        if !self.spawn(EDGE, Box::new(move || bytes)) {
            let _ = events.send(Action::Image(source, serial, Loaded::failed()));
        }
    }

    fn decode(self, bytes: Option<Arc<Vec<u8>>>, edge: u16) {
        let read = bytes.is_some();
        #[cfg(feature = "providers")]
        let fallback = self
            .decoder
            .and_then(|decode| bytes.clone().map(|file| (decode, file)));
        let image = match bytes {
            Some(bytes) if api::heif(&bytes) => match api::heif_fits(&bytes) {
                Ok(()) => {
                    let decode = self.codec.0.lock().unwrap_or_else(PoisonError::into_inner);
                    match decode(&bytes, edge) {
                        Ok((raster, natural)) => Loaded::Ready(raster, natural, None),
                        Err(error) => Loaded::Undecoded(error),
                    }
                }
                Err(error) => Loaded::Failed(error),
            },
            #[cfg(feature = "uniform")]
            Some(bytes) => match api::still_size(&bytes) {
                Ok(natural) => Loaded::File(bytes, natural),
                Err(error) => Loaded::Failed(error),
            },
            #[cfg(not(feature = "uniform"))]
            Some(bytes) => {
                let source = self.source.trim_start_matches(raster::ICON);
                let own = cfg!(feature = "providers") && api::own_file(source)
                    || cfg!(feature = "reads") && source.starts_with(api::SOURCE_PICTURE);
                #[cfg(feature = "clipboard-paste")]
                let own = own || api::pasted::names(source);
                let still = match own {
                    true => api::own_still(&bytes, self.cover),
                    false => api::still(&bytes, self.cover),
                };
                match still {
                    Ok(still) => {
                        let still = still.fitted(self.cover);
                        let again = still.more.then_some((bytes, self.cover));
                        Loaded::Ready(still.raster, still.natural, again)
                    }
                    Err(error) => Loaded::Failed(error),
                }
            }
            None => Loaded::failed(),
        };
        #[cfg(feature = "providers")]
        let image = match (fallback, &image) {
            (Some((decode, bytes)), Loaded::Failed(_) | Loaded::Undecoded(_))
                if api::providers::Saved::accepts(&bytes) =>
            {
                let _guard = self.codec.0.lock().unwrap_or_else(PoisonError::into_inner);
                // The uniform renderer keeps one file for boxes of every size.
                let known = self.cover.0 > 0 && self.cover.1 > 0;
                let cover = match known && !cfg!(feature = "uniform") {
                    true => self.cover,
                    false => (api::PACKAGED_EDGE.into(), api::PACKAGED_EDGE.into()),
                };
                match decode(&bytes, cover) {
                    #[cfg(feature = "uniform")]
                    Some(Ok((raster, natural))) => match raster.png() {
                        Ok(file) => Loaded::File(Arc::new(file), natural),
                        Err(error) => Loaded::Failed(error),
                    },
                    #[cfg(not(feature = "uniform"))]
                    Some(Ok((raster, natural))) => {
                        let more = raster.width < natural.0 || raster.height < natural.1;
                        Loaded::Ready(raster, natural, more.then_some((bytes, cover)))
                    }
                    Some(Err(error)) => Loaded::Failed(error),
                    None => image,
                }
            }
            _ => image,
        };
        if let (true, Loaded::Failed(error) | Loaded::Undecoded(error)) = (read, &image) {
            // What follows the address can be a secret.
            let address = self.source.split(['?', '#']).next().unwrap_or_default();
            eprintln!("Linux cannot show {address}: {error}");
        }
        let _ = self
            .events
            .send(Action::Image(self.source, self.serial, image));
    }
}

/// The upright size of a photo that the installed loaders decode.
#[cfg(feature = "reads")]
pub(crate) fn decoded_size(bytes: &[u8]) -> Result<(u32, u32), String> {
    installed(bytes, 1).map(|(_, natural)| natural)
}

fn installed(bytes: &[u8], edge: u16) -> Result<(api::Raster, (u32, u32)), String> {
    // The loaders decode the whole photo before they report its size.
    api::heif_size(bytes)?;
    let photo = pixels(bytes).map_err(|e| format!("{e}. {NEEDS}"))?;
    reduced(photo, edge)
}

/// A loader is not part of the app, so check its picture before reading a pixel.
fn reduced(photo: Pixbuf, edge: u16) -> Result<(api::Raster, (u32, u32)), String> {
    api::own_dimensions(photo.width() as u32, photo.height() as u32)?;
    let channels = photo.n_channels() as usize;
    let line = photo.width() as usize * channels;
    if !matches!(channels, 3 | 4)
        || photo.bits_per_sample() != 8
        || usize::try_from(photo.rowstride()).map_or(true, |stride| stride < line)
    {
        return Err("the installed decoder gave pixels of an unknown form".into());
    }
    // Some loaders turn the photo. The others leave the turn in an option.
    let photo = photo.apply_embedded_orientation().unwrap_or(photo);
    let natural = (photo.width() as u32, photo.height() as u32);
    let (w, h) = api::scaled(natural, edge);
    // Reduce here, because the HEIF loader would drop rows and columns instead of
    // averaging them.
    let photo = if (w, h) == natural {
        photo
    } else {
        photo
            .scale_simple(w as i32, h as i32, InterpType::Bilinear)
            .ok_or("out of memory")?
    };
    let data = photo.read_pixel_bytes();
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in data.chunks(photo.rowstride() as usize).take(h as usize) {
        for pixel in row.chunks_exact(channels).take(w as usize) {
            let alpha = pixel.get(3).copied().unwrap_or(255);
            rgba.extend([pixel[0], pixel[1], pixel[2], alpha]);
        }
    }
    if rgba.len() != (w * h * 4) as usize {
        return Err("the installed decoder gave too few pixels".into());
    }
    let raster = api::Raster {
        width: w,
        height: h,
        rgba,
    };
    Ok((raster, natural))
}

fn pixels(bytes: &[u8]) -> Result<Pixbuf, String> {
    let loader = PixbufLoader::new();
    let written = loader.write(bytes).map_err(|e| e.to_string());
    let mut error = std::ptr::null_mut();
    // A loader can fail without an error, which the safe `close` does not allow.
    // SAFETY: `loader` is alive, and an error that it sets belongs to the caller.
    let closed = unsafe {
        let closed = ffi::gdk_pixbuf_loader_close(loader.as_ptr(), &mut error);
        if !error.is_null() {
            let error: glib::Error = from_glib_full(error);
            return Err(error.to_string());
        }
        closed != glib::ffi::GFALSE
    };
    written?;
    loader
        .pixbuf()
        .filter(|_| closed)
        .ok_or_else(|| "the installed decoder gave no picture".into())
}

#[cfg(test)]
#[path = "../../tests/desktop/heif.rs"]
mod tests;
