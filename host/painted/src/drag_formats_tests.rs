use super::*;

/// `CF_HTML`'s offsets as its header gives them.
fn offsets(data: &[u8]) -> [usize; 4] {
    let text = std::str::from_utf8(data).expect("UTF-8");
    ["StartHTML:", "EndHTML:", "StartFragment:", "EndFragment:"].map(|key| {
        let at = text.find(key).expect("the key") + key.len();
        text[at..at + 10].parse().expect("ten digits")
    })
}

#[test]
fn cf_htmls_offsets_point_at_its_page_and_its_fragment() {
    let fragment = "<p>富士 &amp; <b>Fuji</b></p><div><img src=\"assets/fuji.jpg\"></div>";
    let data = cf_html(
        fragment,
        Some("file:///C:/Users/a/AppData/Local/Temp/drag/"),
    );
    let [start_html, end_html, start, end] = offsets(&data);
    assert!(data.starts_with(b"Version:1.0\r\n"));
    assert!(
        data[start_html..].starts_with(b"<html>"),
        "StartHTML points at the page"
    );
    assert_eq!(end_html, data.len(), "EndHTML is its end");
    assert_eq!(
        &data[start..end],
        fragment.as_bytes(),
        "the fragment, in UTF-8 bytes"
    );
    assert!(data[..start].ends_with(b"<!--StartFragment-->"));
    assert!(data[end..].starts_with(b"<!--EndFragment-->"));
    let page = std::str::from_utf8(&data[start_html..]).unwrap();
    assert!(
        page.contains("<base href=\"file:///C:/Users/a/AppData/Local/Temp/drag/\">"),
        "{page}"
    );
}

#[test]
fn a_file_group_descriptor_holds_each_files_name_and_size() {
    let long = "x".repeat(300);
    let data = file_group_descriptor(&[
        Described {
            name: "Mount Fuji.jpg".into(),
            size: 385_168,
        },
        Described {
            name: long,
            size: 5 << 32,
        },
    ]);
    assert_eq!(data.len(), 4 + 2 * 592, "a count, then 592 bytes a file");
    assert_eq!(u32::from_le_bytes(data[..4].try_into().unwrap()), 2);
    let entry = |n: usize| &data[4 + n * 592..4 + (n + 1) * 592];
    let name = |n: usize| {
        let units: Vec<u16> = entry(n)[72..592]
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|u| *u != 0)
            .collect();
        String::from_utf16(&units).unwrap()
    };
    assert_eq!(name(0), "Mount Fuji.jpg");
    assert_eq!(
        name(1).len(),
        259,
        "a name the shell's 260 units leave room for, with its NUL"
    );
    let low = |n: usize| u32::from_le_bytes(entry(n)[68..72].try_into().unwrap());
    let high = |n: usize| u32::from_le_bytes(entry(n)[64..68].try_into().unwrap());
    assert_eq!((high(0), low(0)), (0, 385_168));
    assert_eq!((high(1), low(1)), (5, 0));
    assert_eq!(
        u32::from_le_bytes(entry(0)[..4].try_into().unwrap()),
        0x40 | 0x4000,
        "FD_FILESIZE | FD_PROGRESSUI"
    );
}

fn cases() -> Vec<(String, String)> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../plan/src/drag_html/cases.json"
    );
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    json["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["name"].as_str().unwrap().to_string(),
                c["html"].as_str().unwrap().to_string(),
            )
        })
        .filter(|(_, html)| !html.is_empty())
        .collect()
}

fn plain(html: &str) -> String {
    rtf(html, &mut |_| None, &mut |why| panic!("{why}"))
}

/// Each case of the file every port's tests read is RTF whose groups close.
#[test]
fn each_shared_cases_rtf_is_whole() {
    for (name, html) in cases() {
        let out = plain(&html);
        assert!(out.starts_with("{\\rtf1"), "{name}");
        let (mut depth, mut escaped) = (0i32, false);
        for c in out.chars() {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '{') => depth += 1,
                (false, '}') => depth -= 1,
                _ => {}
            }
            assert!(depth >= 0, "{name}: a group closes before it opens");
        }
        assert_eq!(depth, 0, "{name}: every group closes");
    }
}

#[test]
fn a_png_is_a_pict_and_another_picture_is_left_out() {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend(2u32.to_be_bytes());
    png.extend(3u32.to_be_bytes());
    let mut left = Vec::new();
    let out = rtf(
        "<div><img src=\"assets/a.png\"><img src=\"assets/b.heic\"></div>",
        &mut |src| {
            Some(Picture {
                bytes: if src.ends_with(".png") {
                    png.clone()
                } else {
                    b"ftypheic".to_vec()
                },
            })
        },
        &mut |why| left.push(why),
    );
    assert!(
        out.contains("{\\pict\\pngblip\\picw2\\pich3\\picwgoal30\\pichgoal45\n89504e47"),
        "{out}"
    );
    assert_eq!(left, ["drag: the picture assets/b.heic is neither a PNG nor a JPEG, which RTF carries, so the RTF leaves it out"]);
}

#[test]
fn text_and_links_are_escaped_as_rtf_reads_them() {
    let out =
        plain("<p>a {b} \\ 富 😀<br>c</p><p><a href=\"https://example.com/a&quot;b c\">x</a></p>");
    assert!(out.contains("a \\{b\\} \\\\ \\u23500?"), "{out}");
    assert!(
        out.contains("\\u-10179?\\u-8704?"),
        "a character past U+FFFF is its two UTF-16 units: {out}"
    );
    assert!(out.contains("\\line "), "{out}");
    assert!(
        out.contains("HYPERLINK \"https://example.com/a%22b%20c\""),
        "{out}"
    );
}

/// D20's stage 18: the RTF reads back through AppKit's reader, each row of
/// both tables checked by what the reader keeps of it (`textutil` writes
/// the attributed string it read as HTML).
#[cfg(target_os = "macos")]
#[test]
fn the_rtf_reads_back_through_appkits_reader() {
    let html = "<h1>Head</h1><p style=\"text-align: center;\"><b>Bold</b> <i>slant</i> <u>under</u> <s>struck</s> "
        .to_string()
        + "<span style=\"color: #336699ff; font-family: &quot;Georgia&quot;;\">Georgia</span> <a href=\"https://example.com\">link</a></p>"
        + "<ul><li>One</li><li>Two</li></ul><ol start=\"4\"><li>Four</li></ol>"
        + "<table><tr><th>Name</th><th>Height</th></tr><tr><td colspan=\"2\" style=\"background-color: #eeeeee;\">Fuji</td></tr></table>";
    let dir = std::env::temp_dir().join(format!("exact-rtf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("drag.rtf");
    std::fs::write(&file, plain(&html)).unwrap();
    let read = std::process::Command::new("textutil")
        .args(["-convert", "html", "-stdout"])
        .arg(&file)
        .output()
        .expect("textutil runs");
    let _ = std::fs::remove_dir_all(&dir);
    let page = String::from_utf8_lossy(&read.stdout).to_string();
    for want in [
        "<b>Bold</b>",
        "<i>slant</i>",
        "text-decoration: underline",
        "text-decoration: line-through",
        "#336699",
        "Georgia",
        "href=\"https://example.com\"",
        "text-align: center",
        "<ul",
        "<li",
        "One",
        "<ol",
        "<table",
        "Fuji",
        "colspan=\"2\"",
        "#eeeeee",
    ] {
        assert!(page.contains(want), "{want} in {page}");
    }
}

#[test]
fn a_pictures_src_is_its_uri_and_one_with_none_is_left_out() {
    let html =
        "<div><img src=\"assets/a &amp; b.jpg\" alt=\"A\"><img src=\"app:/data/c.jpg\"></div>";
    let linked = link_pictures(html, &mut |entry| {
        (entry == "assets/a & b.jpg").then(|| "file:///C:/T/a%20&%20b.jpg".to_string())
    });
    assert_eq!(
        linked,
        "<div><img src=\"file:///C:/T/a%20&amp;%20b.jpg\" alt=\"A\"></div>"
    );
}

#[test]
fn a_page_reads_each_rem_as_px_at_16() {
    let html =
        "<p style=\"font-size: 1.5rem; margin-left: 2em; text-indent: 0.5rem;\">3rem of text</p>";
    assert_eq!(
        page_lengths(html),
        "<p style=\"font-size: 24px; margin-left: 2em; text-indent: 8px;\">3rem of text</p>"
    );
}

#[test]
fn file_group_descriptor_round_trips_and_sanitizes_virtual_names() {
    let mut bytes = file_group_descriptor(&[
        Described {
            name: "Mount Fuji.png".into(),
            size: 0x1_0000_0379,
        },
        Described {
            name: "folder".into(),
            size: 0,
        },
    ]);
    // Mark the second descriptor as a directory (`FD_ATTRIBUTES | FILE_ATTRIBUTE_DIRECTORY`).
    let second = 4 + 592;
    let flags = u32::from_le_bytes(bytes[second..second + 4].try_into().unwrap()) | 0x04;
    bytes[second..second + 4].copy_from_slice(&flags.to_le_bytes());
    bytes[second + 36..second + 40].copy_from_slice(&0x10u32.to_le_bytes());

    let parsed = parse_file_group_descriptor(&bytes);
    assert_eq!(
        parsed,
        vec![
            FileDescriptor {
                name: "Mount Fuji.png".into(),
                size: Some(0x1_0000_0379),
                is_directory: false,
            },
            FileDescriptor {
                name: "folder".into(),
                size: Some(0),
                is_directory: true,
            },
        ]
    );
    assert!(parse_file_group_descriptor(&[1, 0]).is_empty());
    assert_eq!(safe_virtual_filename(r"..\sub/pic:1?.png."), "pic_1_.png");
    assert_eq!(safe_virtual_filename("CON.txt"), "_CON.txt");
    assert_eq!(safe_virtual_filename(".."), "dropped-file");
    assert_eq!(safe_virtual_filename(""), "dropped-file");
}
