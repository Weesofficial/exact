//! The drag's one item (LLP 1094.000 D20): a data object of Exact's with
//! the whole formatted text and every file. It offers `CF_UNICODETEXT` and
//! `CF_TEXT` from `text`, the shell's `UniformResourceLocatorW` and
//! `UniformResourceLocator` from `url`, `CF_HTML` and "Rich Text Format"
//! from the formatted text, and the files as `FileGroupDescriptorW` with one
//! `FileContents` stream a file, then as `CF_HDROP` once every copy is done.
//! No call waits: `GetData` arrives on the window's thread. It keeps any
//! format another gives it (`SetData`), as the shell's drag-image manager
//! stores the drag's picture in it, and answers it back.

use super::copies::{self, Copies, Dragged};
use exact_painted::drag_formats::{
    cf_html, file_group_descriptor, page_lengths, rtf, Described, Picture,
};
use exact_painted::{image::Assets, picker::AppFiles, presenter::drag_out::Lift};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};
use windows::{
    core::{implement, Ref, Result, BOOL, HRESULT, HSTRING},
    Win32::{
        Foundation::{
            GlobalFree, DATA_S_SAMEFORMATETC, DV_E_FORMATETC, DV_E_LINDEX, DV_E_TYMED,
            E_INVALIDARG, E_NOTIMPL, HANDLE, OLE_E_ADVISENOTSUPPORTED, POINT, S_OK,
        },
        Globalization::{WideCharToMultiByte, CP_ACP},
        Graphics::Gdi::HBITMAP,
        System::{
            Com::{
                IAdviseSink, IBindCtx, IDataObject, IDataObject_Impl, IEnumFORMATETC,
                IEnumSTATDATA, IStream, DATADIR_GET, DVASPECT_CONTENT, FORMATETC, STGMEDIUM,
                STGMEDIUM_0, STGM_READ, STGM_SHARE_DENY_NONE, TYMED_GDI, TYMED_HGLOBAL,
                TYMED_ISTREAM,
            },
            DataExchange::RegisterClipboardFormatW,
            Memory::{
                GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GLOBAL_ALLOC_FLAGS,
                GMEM_MOVEABLE,
            },
            Ole::{
                OleDuplicateData, ReleaseStgMedium, CF_BITMAP, CF_HDROP, CF_TEXT, CF_UNICODETEXT,
            },
        },
        UI::Shell::{
            IDataObjectAsyncCapability, IDataObjectAsyncCapability_Impl, SHCreateMemStream,
            SHCreateStdEnumFmtEtc, SHCreateStreamOnFileEx, DROPFILES,
        },
    },
};

/// The lines a drag journals while it runs, written once it ends.
#[derive(Clone, Default)]
pub(in crate::window::file_drop) struct Journal(Rc<RefCell<Vec<String>>>);

impl Journal {
    /// A line, once: a receiver may ask for a form many times over a drag.
    pub fn say(&self, line: String) {
        let mut lines = self.0.borrow_mut();
        if !lines.contains(&line) {
            lines.push(line);
        }
    }

    pub fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

/// A format the data object offers.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    Drop,
    Group,
    Contents,
    Rich,
    Html,
    Text,
    Ansi,
    Url,
    AnsiUrl,
}

fn registered(name: &str) -> u16 {
    unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) as u16 }
}

impl Form {
    fn format(self) -> u16 {
        match self {
            Form::Drop => CF_HDROP.0,
            Form::Group => registered("FileGroupDescriptorW"),
            Form::Contents => registered("FileContents"),
            Form::Rich => registered("Rich Text Format"),
            Form::Html => registered("HTML Format"),
            Form::Text => CF_UNICODETEXT.0,
            Form::Ansi => CF_TEXT.0,
            Form::Url => registered("UniformResourceLocatorW"),
            Form::AnsiUrl => registered("UniformResourceLocator"),
        }
    }

    fn tymed(self) -> u32 {
        match self {
            Form::Contents => TYMED_ISTREAM.0 as u32,
            _ => TYMED_HGLOBAL.0 as u32,
        }
    }
}

#[implement(IDataObject, IDataObjectAsyncCapability)]
pub(in crate::window::file_drop) struct DataObject {
    text: String,
    url: String,
    html: String,
    files: Vec<Dragged>,
    /// The formatted text's pictures while the drag has no file, copied
    /// for `CF_HTML` as files are.
    pictures: Vec<Dragged>,
    copies: Arc<Copies>,
    assets: Assets,
    app: Option<AppFiles>,
    /// What `SetData` gave it, kept until it goes.
    kept: RefCell<Vec<(FORMATETC, STGMEDIUM)>>,
    asynchronous: Cell<bool>,
    operating: Cell<bool>,
    journal: Journal,
}

impl DataObject {
    pub fn new(lift: &Lift, journal: Journal) -> DataObject {
        let files: Vec<Dragged> = lift
            .files
            .iter()
            .map(|f| Dragged::of(&f.entry, &f.name, &lift.assets))
            .collect();
        let pictures: Vec<Dragged> = match files.is_empty() {
            true => lift
                .pictures
                .iter()
                .map(|p| Dragged::of(p, p.rsplit('/').next().unwrap_or(p), &lift.assets))
                .collect(),
            false => Vec::new(),
        };
        let copied: Vec<Dragged> = files.iter().chain(&pictures).cloned().collect();
        DataObject {
            text: lift.text.clone(),
            url: lift.url.clone(),
            html: lift.html.clone(),
            copies: Copies::start(&copied, &lift.assets, lift.app.clone()),
            files,
            pictures,
            assets: lift.assets.clone(),
            app: lift.app.clone(),
            kept: RefCell::default(),
            asynchronous: Cell::new(true),
            operating: Cell::new(false),
            journal,
        }
    }

    /// The forms offered now, in the order a receiver is offered them.
    fn forms(&self) -> Vec<Form> {
        let mut out = Vec::new();
        if !self.files.is_empty() {
            if self.copies.done() && self.files.iter().any(|f| self.copies.path(f).is_some()) {
                out.push(Form::Drop);
            }
            out.extend([Form::Group, Form::Contents]);
        }
        if !self.html.is_empty() {
            out.extend([Form::Rich, Form::Html]);
        }
        if !self.text.is_empty() {
            out.extend([Form::Text, Form::Ansi]);
        }
        if !self.url.is_empty() {
            out.extend([Form::Url, Form::AnsiUrl]);
        }
        out
    }

    fn form(&self, format: &FORMATETC) -> Option<Form> {
        self.forms()
            .into_iter()
            .find(|f| f.format() == format.cfFormat && format.tymed & f.tymed() != 0)
    }

    /// The journal hears each copy that failed, once.
    fn heard_copies(&self) {
        for line in self.copies.take_failures() {
            self.journal.say(line);
        }
    }

    fn medium(&self, form: Form, index: i32) -> Result<STGMEDIUM> {
        self.heard_copies();
        match form {
            Form::Drop => {
                let resolved: Vec<_> = self
                    .files
                    .iter()
                    .filter_map(|f| self.copies.path(f))
                    .collect();
                if resolved.is_empty() {
                    return Err(DV_E_FORMATETC.into());
                }
                global(&drop_files(&resolved))
            }
            Form::Group => {
                let described: Vec<Described> = (self.files.iter())
                    .map(|f| Described {
                        name: f.name.clone(),
                        size: copies::size(f, &self.assets, self.app.as_ref()),
                    })
                    .collect();
                global(&file_group_descriptor(&described))
            }
            Form::Contents => {
                let file = usize::try_from(index)
                    .ok()
                    .and_then(|i| self.files.get(i))
                    .ok_or(DV_E_LINDEX)?;
                Ok(STGMEDIUM {
                    tymed: TYMED_ISTREAM.0 as u32,
                    u: STGMEDIUM_0 {
                        pstm: std::mem::ManuallyDrop::new(Some(self.stream(file)?)),
                    },
                    pUnkForRelease: std::mem::ManuallyDrop::new(None),
                })
            }
            Form::Html => {
                let linked = page_lengths(&self.linked());
                global(&nul(cf_html(&linked, None)))
            }
            Form::Rich => {
                let shown: Vec<&Dragged> = self.files.iter().chain(&self.pictures).collect();
                let journal = self.journal.clone();
                let made = rtf(
                    &self.html,
                    &mut |src| {
                        let file = shown.iter().find(|f| f.entry == src)?;
                        // D19's bound on a picture the rich forms carry
                        if copies::size(file, &self.assets, self.app.as_ref()) > PICTURE_BYTES {
                            journal.say(format!("drag: the picture {src} is larger than 32 MiB, so the RTF leaves it out"));
                            return None;
                        }
                        copies::read(file, &self.assets, self.app.as_ref())
                            .ok()
                            .map(|bytes| Picture { bytes })
                    },
                    &mut |why| journal.say(why),
                );
                global(&nul(made.into_bytes()))
            }
            Form::Text => global(&wide(&self.text)),
            Form::Url => global(&wide(&self.url)),
            Form::Ansi => global(&ansi(&self.text)),
            Form::AnsiUrl => global(&ansi(&self.url)),
        }
    }

    /// A file's bytes as a stream, read only: its own file or its copy when
    /// there is one, else the app's own file at its path, or a shipped one's
    /// bytes when it has no path.
    fn stream(&self, file: &Dragged) -> Result<IStream> {
        let on = |path: &std::path::Path| unsafe {
            SHCreateStreamOnFileEx(
                &HSTRING::from(path.as_os_str()),
                (STGM_READ | STGM_SHARE_DENY_NONE).0,
                0,
                false,
                None,
            )
        };
        if let Some(path) = self
            .copies
            .path(file)
            .or_else(|| copies::app_path(file, self.app.as_ref()))
        {
            return on(&path);
        }
        let bytes = copies::read(file, &self.assets, self.app.as_ref()).map_err(|why| {
            self.journal
                .say(format!("drag: {} could not be read: {why}", file.entry));
            windows::core::Error::from(E_INVALIDARG)
        })?;
        unsafe { SHCreateMemStream(Some(&bytes)) }.ok_or_else(|| E_INVALIDARG.into())
    }

    /// The formatted text with each picture's `src` the `file:` URI of its
    /// own file or its copy, one whose copy is not done left out, journaled.
    fn linked(&self) -> String {
        let shown: Vec<&Dragged> = self.files.iter().chain(&self.pictures).collect();
        let journal = self.journal.clone();
        exact_painted::drag_formats::link_pictures(&self.html, &mut |src| {
            let path = shown
                .iter()
                .find(|f| f.entry == src)
                .and_then(|f| self.copies.path(f));
            if path.is_none() {
                journal.say(format!(
                    "drag: the picture {src} is not copied yet, so the HTML leaves it out"
                ));
            }
            path.map(|p| file_uri(&p))
        })
    }
}

/// Strip Windows' `\\?\` and `\\?\UNC\` verbatim prefixes returned by
/// `canonicalize` so `CF_HDROP` and `file:` URIs carry ordinary Win32 paths.
fn plain_path(path: &std::path::Path) -> String {
    let raw = path.to_string_lossy();
    if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        raw.into_owned()
    }
}

/// `path` as a `file:` URI (RFC 8089): its drive and its parts, `/` between
/// them, every byte but RFC 3986's unreserved characters and `:`
/// percent-encoded.
fn file_uri(path: &std::path::Path) -> String {
    let plain = plain_path(path);
    let (prefix, tail) = match plain.strip_prefix(r"\\") {
        Some(unc) => ("file://", unc),
        None => ("file:///", plain.as_str()),
    };
    let mut out = String::from(prefix);
    for b in tail.replace('\\', "/").bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/:".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A picture's bound in the rich forms (D19).
const PICTURE_BYTES: u64 = 32 << 20;

/// `bytes` and a NUL, as other writers end an RTF or a `CF_HTML` in global
/// memory; each format's own length or offsets end what it is.
fn nul(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes.push(0);
    bytes
}

/// UTF-16 with its NUL, as bytes.
fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// The system's ANSI code page's bytes with a NUL, a character it lacks
/// as its default character.
fn ansi(text: &str) -> Vec<u8> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let length = unsafe { WideCharToMultiByte(CP_ACP, 0, &units, None, None, None) };
    let mut out = vec![0u8; usize::try_from(length).unwrap_or(0) + 1];
    let room = out.len() - 1;
    let written =
        unsafe { WideCharToMultiByte(CP_ACP, 0, &units, Some(&mut out[..room]), None, None) };
    out.truncate(usize::try_from(written).unwrap_or(0));
    out.push(0);
    out
}

/// `CF_HDROP`'s `DROPFILES`, wide, each path then a NUL, and a NUL to end.
fn drop_files(paths: &[std::path::PathBuf]) -> Vec<u8> {
    let header = DROPFILES {
        pFiles: std::mem::size_of::<DROPFILES>() as u32,
        pt: POINT::default(),
        fNC: BOOL(0),
        fWide: BOOL(1),
    };
    let mut out = unsafe {
        std::slice::from_raw_parts(
            (&header as *const DROPFILES).cast::<u8>(),
            std::mem::size_of::<DROPFILES>(),
        )
        .to_vec()
    };
    for path in paths {
        out.extend(wide(&plain_path(path)));
    }
    out.extend([0, 0]);
    out
}

/// `bytes` in global memory a receiver releases.
fn global(bytes: &[u8]) -> Result<STGMEDIUM> {
    let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))? };
    let at = unsafe { GlobalLock(memory) }.cast::<u8>();
    if at.is_null() {
        let _ = unsafe { GlobalFree(Some(memory)) };
        return Err(E_INVALIDARG.into());
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
        let _ = GlobalUnlock(memory);
    }
    Ok(STGMEDIUM {
        tymed: TYMED_HGLOBAL.0 as u32,
        u: STGMEDIUM_0 { hGlobal: memory },
        pUnkForRelease: std::mem::ManuallyDrop::new(None),
    })
}

/// A copy of a kept medium for a caller to release: its global memory
/// copied, its GDI bitmap duplicated, or its stream shared.
fn copied(medium: &STGMEDIUM) -> Result<STGMEDIUM> {
    if medium.tymed == TYMED_HGLOBAL.0 as u32 {
        let memory = unsafe { medium.u.hGlobal };
        let size = unsafe { GlobalSize(memory) };
        let at = unsafe { GlobalLock(memory) }.cast::<u8>();
        if at.is_null() {
            return Err(DV_E_FORMATETC.into());
        }
        let bytes = unsafe { std::slice::from_raw_parts(at, size) }.to_vec();
        let _ = unsafe { GlobalUnlock(memory) };
        return global(&bytes);
    }
    if medium.tymed == TYMED_ISTREAM.0 as u32 {
        let stream = unsafe { (*medium.u.pstm).clone() };
        return Ok(STGMEDIUM {
            tymed: medium.tymed,
            u: STGMEDIUM_0 {
                pstm: std::mem::ManuallyDrop::new(stream),
            },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        });
    }
    if medium.tymed == TYMED_GDI.0 as u32 {
        let bitmap = unsafe { medium.u.hBitmap };
        let dup = unsafe { OleDuplicateData(HANDLE(bitmap.0), CF_BITMAP, GLOBAL_ALLOC_FLAGS(0)) };
        if dup.is_invalid() {
            return Err(DV_E_FORMATETC.into());
        }
        return Ok(STGMEDIUM {
            tymed: TYMED_GDI.0 as u32,
            u: STGMEDIUM_0 {
                hBitmap: HBITMAP(dup.0),
            },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        });
    }
    Err(DV_E_TYMED.into())
}

impl Drop for DataObject {
    fn drop(&mut self) {
        for (_, mut medium) in self.kept.take() {
            unsafe { ReleaseStgMedium(&mut medium) };
        }
    }
}

#[allow(non_snake_case)]
impl IDataObject_Impl for DataObject_Impl {
    fn GetData(&self, format: *const FORMATETC) -> Result<STGMEDIUM> {
        let format = unsafe { format.as_ref() }.ok_or(E_INVALIDARG)?;
        if format.dwAspect != DVASPECT_CONTENT.0 {
            return Err(DV_E_FORMATETC.into());
        }
        if let Some(form) = self.form(format) {
            return self.medium(form, format.lindex);
        }
        let kept = self.kept.borrow();
        match kept
            .iter()
            .find(|(f, m)| f.cfFormat == format.cfFormat && format.tymed & m.tymed != 0)
        {
            Some((_, medium)) => copied(medium),
            None => Err(DV_E_FORMATETC.into()),
        }
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, format: *const FORMATETC) -> HRESULT {
        let Some(format) = (unsafe { format.as_ref() }) else {
            return E_INVALIDARG;
        };
        if format.dwAspect != DVASPECT_CONTENT.0 {
            return DV_E_FORMATETC;
        }
        if let Some(form) = self.form(format) {
            if form == Form::Contents
                && format.lindex != -1
                && usize::try_from(format.lindex)
                    .ok()
                    .is_none_or(|i| i >= self.files.len())
            {
                return DV_E_LINDEX;
            }
            return S_OK;
        }
        let kept = self
            .kept
            .borrow()
            .iter()
            .any(|(f, m)| f.cfFormat == format.cfFormat && format.tymed & m.tymed != 0);
        if kept {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, out: *mut FORMATETC) -> HRESULT {
        if let Some(out) = unsafe { out.as_mut() } {
            out.ptd = std::ptr::null_mut();
        }
        DATA_S_SAMEFORMATETC
    }

    fn SetData(
        &self,
        format: *const FORMATETC,
        medium: *const STGMEDIUM,
        release: BOOL,
    ) -> Result<()> {
        let (Some(format), Some(medium)) = (unsafe { format.as_ref() }, unsafe { medium.as_ref() })
        else {
            return Err(E_INVALIDARG.into());
        };
        // A medium the caller keeps is copied; one it hands over is ours to release
        let medium = if release.as_bool() {
            unsafe { std::ptr::read(medium) }
        } else {
            copied(medium)?
        };
        let mut kept = self.kept.borrow_mut();
        if let Some(at) = kept.iter().position(|(f, _)| f.cfFormat == format.cfFormat) {
            let (_, mut old) = kept.remove(at);
            unsafe { ReleaseStgMedium(&mut old) };
        }
        kept.push((*format, medium));
        Ok(())
    }

    fn EnumFormatEtc(&self, direction: u32) -> Result<IEnumFORMATETC> {
        if direction != DATADIR_GET.0 as u32 {
            return Err(E_NOTIMPL.into());
        }
        let mut formats: Vec<FORMATETC> = (self.forms().into_iter())
            .map(|f| FORMATETC {
                cfFormat: f.format(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: f.tymed(),
                ..Default::default()
            })
            .collect();
        formats.extend(self.kept.borrow().iter().map(|(f, _)| *f));
        unsafe { SHCreateStdEnumFmtEtc(&formats) }
    }

    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }

    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(OLE_E_ADVISENOTSUPPORTED.into())
    }
}

/// The shell's asynchronous transfer: Explorer reads the streams on a
/// thread of its own after the drop, the window's loop running meanwhile.
#[allow(non_snake_case)]
impl IDataObjectAsyncCapability_Impl for DataObject_Impl {
    fn SetAsyncMode(&self, asynchronous: BOOL) -> Result<()> {
        self.asynchronous.set(asynchronous.as_bool());
        Ok(())
    }

    fn GetAsyncMode(&self) -> Result<BOOL> {
        Ok(self.asynchronous.get().into())
    }

    fn StartOperation(&self, _: Ref<IBindCtx>) -> Result<()> {
        self.operating.set(true);
        Ok(())
    }

    fn InOperation(&self) -> Result<BOOL> {
        Ok(self.operating.get().into())
    }

    fn EndOperation(&self, _: HRESULT, _: Ref<IBindCtx>, _: u32) -> Result<()> {
        self.operating.set(false);
        Ok(())
    }
}

#[cfg(test)]
#[path = "data_tests.rs"]
mod tests;
