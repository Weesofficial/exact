#![cfg(all(windows, feature = "decorations"))]

#[path = "../../tests/field/window.rs"]
mod desktop;
#[path = "../../tests/field/layout.rs"]
mod layout;
#[path = "../../tests/field/readback.rs"]
mod readback;

use exact_windows_editor::{
    tsf::{Contrast, Line, Store, Typeface},
    Decoration, Document, Field, SourceStyle,
};
use windows::{
    core::Result,
    Win32::{
        Foundation::*,
        Graphics::{DirectWrite::*, Gdi::*},
    },
};

#[test]
#[ignore = "requires a private Windows desktop"]
fn comment_runs_follow_typing_and_undo() -> Result<()> {
    let window = desktop::window()?;
    let hwnd = window.0;
    desktop::show(hwnd)?;
    let text = "let x = 1;\n// note";
    let field = Field {
        session: 1,
        generation: 1,
        node: 1,
    };
    let store = Store::multiline(hwnd, Document::new(field, 1, text).unwrap());
    store.enable_history();
    let line = Line::new()?;
    let area = RECT {
        left: 4,
        top: 4,
        right: 204,
        bottom: 84,
    };
    let pixels = || -> Result<_> {
        line.paint(&store, area, 96)?;
        readback::pixels_across(hwnd, area, 200)
    };
    let plain = pixels()?;
    let run = Decoration {
        range: 11..18,
        source: Some(SourceStyle::default()),
        ..Default::default()
    };
    store.decorate(text, vec![run.clone()])?;
    let inherited = pixels()?;
    store.decorate(
        text,
        vec![Decoration {
            rgba: 0xff,
            ..run.clone()
        }],
    )?;
    assert!(
        pixels()? == inherited,
        "a run without a colour must inherit the field ink"
    );
    store.decorate(
        text,
        vec![Decoration {
            rgba: 0x15803d00,
            ..run.clone()
        }],
    )?;
    assert!(pixels()? == inherited, "zero alpha must inherit field ink");
    for weight in [0, 1000] {
        let mut invalid = run.clone();
        invalid.source.as_mut().unwrap().weight = Some(weight);
        store.decorate(text, vec![invalid])?;
        pixels()?;
    }
    check_typeface_and_contrast(hwnd, field, area)?;
    check_deferred_underline(hwnd, field, area)?;
    let mut comment = Decoration {
        range: 11..18,
        rgba: 0x15803dff,
        italic: true,
        source: Some(SourceStyle::default()),
        ..Default::default()
    };
    assert!(store.decorate(text, vec![comment.clone()])?);
    let original = pixels()?;
    assert!(plain != original);
    let rect = store.span_rects(14..15)?[0];
    assert_eq!(
        store.span_at(POINT {
            x: rect.left + 1,
            y: rect.top + 2
        })?,
        14
    );
    for at in [11, 14, 18] {
        store.select_span(at..at)?;
        store.insert("x")?;
        assert_eq!(store.selection(), at + 1..at + 1);
        assert!(pixels()? != original);
        assert!(store.undo()?);
        assert_eq!(store.value()?, text);
        assert_eq!(store.selection(), at..at);
        assert!(!store.decorate(text, vec![comment.clone()])?);
        assert!(pixels()? == original);
    }
    for range in [11..14, 11..18] {
        store.select_span(range)?;
        store.insert("")?;
        let deleted = store.value()?;
        let after = pixels()?;
        store.decorate(&deleted, vec![])?;
        assert!(store.undo()?);
        assert!(store.redo()?);
        assert_eq!(store.value()?, deleted);
        assert!(pixels()? == after);
        assert!(store.undo()?);
        assert_eq!(store.value()?, text);
        store.select_span(11..11)?;
        assert!(pixels()? == original);
        assert!(!store.decorate(text, vec![comment.clone()])?);
    }
    let mut marked = Document::new(field, 2, text).unwrap();
    marked.decorate(text, vec![comment.clone()]).unwrap();
    marked.mark(Some(10..13)).unwrap();
    marked.select(10..13).unwrap();
    let composing = Store::multiline(hwnd, marked);
    composing.insert("東京")?;
    let converted = "let x = 1;東京 note";
    assert!(composing.is_composing());
    assert_eq!(composing.value()?, converted);
    assert!(!composing.decorate(converted, Vec::new())?);
    line.paint(&composing, area, 96)?;
    assert_eq!(
        composing.span_text(10..12, -1)?,
        "東京".encode_utf16().collect::<Vec<_>>()
    );
    assert!(composing.is_composing());

    let mut last = original;
    for change in 0..5 {
        let style = comment.source.as_mut().unwrap();
        match change {
            0 => comment.italic = false,
            1 => style.weight = Some(700),
            2 => style.underline = true,
            3 => comment.strike = true,
            _ => style.background = 0xffee22ff,
        }
        assert!(store.decorate(text, vec![comment.clone()])?);
        let next = pixels()?;
        assert!(next != last, "change {change} did not change the pixels");
        last = next;
    }
    assert!(last.contains(&0x22eeff));

    let input = Store::new(hwnd, Document::new(field, 2, "// note").unwrap());
    comment.range = 0..7;
    comment.italic = true;
    assert!(input.decorate("// note", vec![comment.clone()])?);
    line.paint(&input, area, 96)?;
    let single = readback::pixels_across(hwnd, area, 200)?;
    assert!(single.contains(&0x22eeff));
    comment.italic = false;
    comment.source.as_mut().unwrap().weight = None;
    assert!(!input.decorate("// note", vec![comment])?);
    assert!(input.decorate("// note", vec![])?);
    line.paint(&input, area, 96)?;
    assert!(!readback::pixels_across(hwnd, area, 200)?.contains(&0x22eeff));
    Ok(())
}

fn check_typeface_and_contrast(hwnd: HWND, field: Field, area: RECT) -> Result<()> {
    let line = Line::new()?;
    let mut face = Typeface {
        family: windows_core::w!("Segoe UI"),
        list: None,
        size: 16.,
        weight: 400,
        italic: false,
        rtl: false,
        spacing: 0.,
        tabular: false,
        height: 22.,
        baseline: 17.,
        wrap: None,
    };
    let sample = "// note";
    let styled = Store::multiline(hwnd, Document::new(field, 1, sample).unwrap());
    let render = || -> Result<_> {
        line.paint(&styled, area, 96)?;
        readback::pixels_across(hwnd, area, 200)
    };
    styled.set_typeface(Some(face.clone()))?;
    let upright = render()?;
    face.italic = true;
    styled.set_typeface(Some(face))?;
    assert!(render()? != upright);
    let mut run = Decoration {
        range: 0..7,
        rgba: 0x000000ff,
        source: Some(SourceStyle {
            normal: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    styled.decorate(sample, vec![run.clone()])?;
    assert!(render()? == upright);
    run.rgba = 0x15803dff;
    run.source.as_mut().unwrap().background = 0xffee22ff;
    styled.decorate(sample, vec![run.clone()])?;

    line.set_contrast(Some(Contrast {
        paper: COLORREF(0),
        text: COLORREF(0xffffff),
    }));
    let contrast = render()?;
    assert!(!contrast.contains(&0x22eeff));
    assert!(contrast.contains(&0xffffff));
    line.keep_hint_color();
    let authored = render()?;
    assert!(authored.contains(&0x22eeff));
    assert!(authored.contains(&0x3d8015));
    styled.select_span(0..7)?;
    let selected = render()?;
    assert!(selected.contains(&unsafe { GetSysColor(COLOR_HIGHLIGHT) }));
    assert!(selected.contains(&unsafe { GetSysColor(COLOR_HIGHLIGHTTEXT) }));
    assert!(!selected.contains(&0x22eeff));
    assert!(!selected.contains(&0x3d8015));
    styled.select_span(0..0)?;
    line.set_contrast(None);
    assert!(render()?.contains(&0x22eeff));

    Ok(())
}

fn check_deferred_underline(hwnd: HWND, field: Field, area: RECT) -> Result<()> {
    let line = Line::new()?;
    let long = "abc אבג ".repeat(600);
    let wrapped = Store::multiline(hwnd, Document::new(field, 1, &long).unwrap());
    let mut run = Decoration {
        range: 0..long.encode_utf16().count(),
        rgba: 0x000000ff,
        source: Some(SourceStyle {
            underline: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    wrapped.decorate(&long, vec![run.clone()])?;
    let interactive = Line::interactive(hwnd)?;
    assert!(interactive.multithread_protected()?);
    layout::draw_at(hwnd, &interactive, &wrapped, area, 96)?;
    let clipped = readback::pixels_across(hwnd, area, 200)?;
    line.paint(&wrapped, area, 96)?;
    let direct = readback::pixels_across(hwnd, area, 200)?;
    assert!(direct == clipped, "clipping changed the underline");
    run.source.as_mut().unwrap().underline = false;
    wrapped.decorate(&long, vec![run])?;
    line.paint(&wrapped, area, 96)?;
    let whole = readback::pixels_across(hwnd, area, 200)?;
    assert!(whole != direct);
    Ok(())
}
