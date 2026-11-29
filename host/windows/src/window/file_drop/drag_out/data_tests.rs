//! The data object as a receiver reads it (LLP 1094.000 D20): what it
//! offers before and after its copies, each form's bytes, and a format
//! another gives it answered back, as the shell's drag-image manager's is.

use super::*;
use exact_painted::presenter::drag_out::DragFile;
use std::path::PathBuf;
use windows::Win32::System::Com::{IEnumFORMATETC, FORMATETC};

fn lift(files: Vec<DragFile>, root: PathBuf) -> Lift {
    Lift {
        id: 1,
        text: "Fuji".into(),
        url: "https://example.com/fuji".into(),
        files,
        html: "<p><b>富士</b></p><div><img src=\"assets/fuji.png\"></div>".into(),
        pictures: Vec::new(),
        assets: Assets::embedded(root),
        app: None,
        picture: None,
        hotspot: (0., 0.),
    }
}

fn asked(format: u16, tymed: u32) -> FORMATETC {
    FORMATETC {
        cfFormat: format,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed,
        ..Default::default()
    }
}

fn bytes(object: &IDataObject, format: u16) -> Vec<u8> {
    let mut medium =
        unsafe { object.GetData(&asked(format, TYMED_HGLOBAL.0 as u32)) }.expect("the form");
    let memory = unsafe { medium.u.hGlobal };
    let at = unsafe { GlobalLock(memory) }.cast::<u8>();
    let out = unsafe { std::slice::from_raw_parts(at, GlobalSize(memory)) }.to_vec();
    unsafe {
        let _ = GlobalUnlock(memory);
        ReleaseStgMedium(&mut medium);
    }
    out
}

fn offered(object: &IDataObject) -> Vec<u16> {
    let formats: IEnumFORMATETC = unsafe { object.EnumFormatEtc(DATADIR_GET.0 as u32) }.unwrap();
    let mut out = Vec::new();
    loop {
        let mut one = [FORMATETC::default()];
        let mut fetched = 0;
        if unsafe { formats.Next(&mut one, Some(&mut fetched)) } != S_OK || fetched == 0 {
            break;
        }
        out.push(one[0].cfFormat);
    }
    out
}

#[test]
fn the_text_link_and_formatted_text_are_each_their_forms() {
    let object: IDataObject =
        DataObject::new(&lift(Vec::new(), PathBuf::new()), Journal::default()).into();
    let forms = offered(&object);
    for form in [
        Form::Rich,
        Form::Html,
        Form::Text,
        Form::Ansi,
        Form::Url,
        Form::AnsiUrl,
    ] {
        assert!(forms.contains(&form.format()), "offered in order");
        assert_eq!(
            unsafe { object.QueryGetData(&asked(form.format(), form.tymed())) },
            S_OK
        );
    }
    assert_eq!(
        unsafe { object.QueryGetData(&asked(CF_HDROP.0, TYMED_HGLOBAL.0 as u32)) },
        DV_E_FORMATETC,
        "no file, no CF_HDROP"
    );
    let text = bytes(&object, CF_UNICODETEXT.0);
    assert_eq!(text, wide("Fuji"));
    let html = bytes(&object, Form::Html.format());
    let page = String::from_utf8_lossy(&html);
    assert!(
        page.contains("<!--StartFragment--><p><b>富士</b></p><div></div><!--EndFragment-->"),
        "a picture with no copy is left out: {page}"
    );
    let rich = String::from_utf8_lossy(&bytes(&object, Form::Rich.format())).to_string();
    assert!(
        rich.starts_with("{\\rtf1") && rich.contains("\\b") && rich.contains("\\u23500?"),
        "{rich}"
    );
}

#[test]
fn a_shipped_file_is_its_own_path_and_a_named_one_waits_for_its_copy() {
    let root = std::env::temp_dir().join(format!("exact-drag-data-{}", std::process::id()));
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(root.join("assets/fuji.png"), b"\x89PNG").unwrap();
    let shipped = DataObject::new(
        &lift(
            vec![DragFile {
                entry: "assets/fuji.png".into(),
                name: "fuji.png".into(),
            }],
            root.clone(),
        ),
        Journal::default(),
    );
    assert!(
        shipped.copies.done(),
        "a shipped file under its own name is not copied"
    );
    let object: IDataObject = shipped.into();
    assert!(offered(&object).contains(&CF_HDROP.0));
    let group = bytes(&object, Form::Group.format());
    assert_eq!(u32::from_le_bytes(group[..4].try_into().unwrap()), 1);
    let named = DataObject::new(
        &lift(
            vec![DragFile {
                entry: "assets/fuji.png".into(),
                name: "Mount Fuji.png".into(),
            }],
            root.clone(),
        ),
        Journal::default(),
    );
    // The copy is made on a thread of its own; until then CF_HDROP is not offered, and no call waits
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !named.copies.done() && std::time::Instant::now() < deadline {
        std::thread::yield_now();
    }
    let copy = named.copies.path(&named.files[0]).expect("the copy");
    assert_eq!(copy.file_name().unwrap(), "Mount Fuji.png");
    assert_eq!(std::fs::read(&copy).unwrap(), b"\x89PNG");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_format_another_gives_it_is_answered_back() {
    let object: IDataObject =
        DataObject::new(&lift(Vec::new(), PathBuf::new()), Journal::default()).into();
    let format = registered("DragImageBits");
    let given = global(b"image").unwrap();
    unsafe { object.SetData(&asked(format, TYMED_HGLOBAL.0 as u32), &given, true) }.unwrap();
    assert_eq!(
        unsafe { object.QueryGetData(&asked(format, TYMED_HGLOBAL.0 as u32)) },
        S_OK
    );
    assert_eq!(bytes(&object, format), b"image");
    assert!(offered(&object).contains(&format));
}

#[test]
fn verbatim_prefixes_are_stripped_from_hdrop_and_file_uris() {
    let local = PathBuf::from(r"\\?\C:\Users\Test User\Mount Fuji.png");
    let unc = PathBuf::from(r"\\?\UNC\server\share\Mount Fuji.png");
    assert_eq!(
        file_uri(&local),
        "file:///C:/Users/Test%20User/Mount%20Fuji.png"
    );
    assert_eq!(file_uri(&unc), "file://server/share/Mount%20Fuji.png");
    let hdrop = drop_files(&[local, unc]);
    let header = std::mem::size_of::<DROPFILES>();
    let units: Vec<u16> = hdrop[header..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    let decoded = String::from_utf16(&units).unwrap();
    assert_eq!(
        decoded,
        "C:\\Users\\Test User\\Mount Fuji.png\0\\\\server\\share\\Mount Fuji.png\0\0"
    );
}

#[test]
fn drag_source_helper_stores_and_reads_back_drag_image_bits() {
    use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
    unsafe { OleInitialize(None) }.unwrap();
    let object: IDataObject =
        DataObject::new(&lift(Vec::new(), PathBuf::new()), Journal::default()).into();
    let picture = exact_painted::presenter::drag_out::LiftPicture {
        width: 4,
        height: 4,
        scale: 1.0,
        rgba: vec![0x80; 4 * 4 * 4],
    };
    super::super::image(&picture, (1., 2.), &object).unwrap();
    let drag_image = registered("DragImageBits");
    assert_eq!(
        unsafe { object.QueryGetData(&asked(drag_image, TYMED_HGLOBAL.0 as u32)) },
        S_OK
    );
    assert!(!bytes(&object, drag_image).is_empty());
    unsafe { OleUninitialize() };
}

#[test]
fn an_app_file_without_pinned_storage_is_refused_and_journaled() {
    let journal = Journal::default();
    let data = DataObject::new(
        &lift(
            vec![DragFile {
                entry: "app:/data/secret.txt".into(),
                name: "secret.txt".into(),
            }],
            PathBuf::new(),
        ),
        journal.clone(),
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !data.copies.done() && std::time::Instant::now() < deadline {
        std::thread::yield_now();
    }
    let object: IDataObject = data.into();
    assert_eq!(
        unsafe { object.QueryGetData(&asked(CF_HDROP.0, TYMED_HGLOBAL.0 as u32)) },
        DV_E_FORMATETC
    );
    let mut contents = asked(Form::Contents.format(), TYMED_ISTREAM.0 as u32);
    contents.lindex = 0;
    assert!(unsafe { object.GetData(&contents) }.is_err());
    assert!(
        journal
            .take()
            .iter()
            .any(|l| l.contains("app:/data/secret.txt")),
        "copy failure is journaled"
    );
}
