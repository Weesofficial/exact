//! The text fields in scrollers. They are views of the host, and whole frames show pictures that the host
//! draws of them, so that a scroll moves no view (LLP 1172.023.007 D17).
use exact_painted::{Drawing, Figure};
use exact_uniform::{Bytes, Image, Picture, Pictures, QuickMap, RasterKey};
use std::hash::{DefaultHasher, Hash, Hasher};

struct Field {
    /// The number of its picture, and how large that is in device pixels.
    number: u32,
    size: [u32; 2],
    /// The surface that shows it, and as what.
    shown: Option<(u32, RasterKey)>,
    /// Stands for the picture's pixels, once the host has drawn them.
    drawn: Option<u64>,
    /// Those pixels, until the surface has them.
    pixels: Option<Bytes>,
}

#[derive(Default)]
pub struct Fields {
    all: QuickMap<u32, Option<Field>>,
}

impl Fields {
    /// Takes the nodes of all fields in scrollers. Whether they are others than before.
    pub fn set(&mut self, nodes: &[u32], pictures: &mut Pictures) -> bool {
        let same = nodes.len() == self.all.len();
        if same && nodes.iter().all(|node| self.all.contains_key(node)) {
            return false;
        }
        self.all.retain(|node, _| {
            let stays = nodes.contains(node);
            if !stays {
                pictures.remove(&source(*node));
            }
            stays
        });
        for node in nodes {
            self.all.entry(*node).or_default();
        }
        true
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Whether the host is to draw a field, as the surface that shows it does not have its picture.
    pub fn lacks(&self, node: u32, has: impl Fn(u32, &RasterKey) -> bool) -> bool {
        let Some(Some(field)) = self.all.get(&node) else {
            return self.all.contains_key(&node);
        };
        let has = || field.shown.is_some_and(|(surface, key)| has(surface, &key));
        field.pixels.is_none() && (field.drawn.is_none() || !has())
    }

    /// Takes the pixels of a field, multiplied by their alpha. Whether what shows it is to be lowered
    /// again.
    pub fn draw(
        &mut self,
        node: u32,
        size: [u32; 2],
        pixels: Vec<u8>,
        pictures: &mut Pictures,
    ) -> bool {
        let Some(known) = self.all.get_mut(&node) else {
            return false;
        };
        let mut hasher = DefaultHasher::new();
        pixels.hash(&mut hasher);
        let drawn = hasher.finish();
        let same = known
            .as_mut()
            .filter(|field| field.size == size && field.drawn.is_none_or(|before| before == drawn));
        if let Some(field) = same {
            (field.drawn, field.pixels) = (Some(drawn), Some(pixels.into()));
            return false;
        }
        *known = Some(Field {
            number: pictures.insert(&source(node), size),
            size,
            shown: None,
            drawn: Some(drawn),
            pixels: Some(pixels.into()),
        });
        true
    }

    /// Puts a picture in the place of each field, whether the host has drawn it or not, so that one that
    /// comes into view later changes nothing else.
    pub fn show<'a>(
        &mut self,
        display: impl Iterator<Item = &'a mut Drawing>,
        scale: f32,
        pictures: &mut Pictures,
    ) {
        for drawing in display {
            let Some(field) = self.all.get_mut(&drawing.node) else {
                continue;
            };
            let (x, y, width, height) = drawing.rectangle;
            let size = [width, height].map(|side| (side * scale).round().max(1.) as u32);
            let own = field
                .as_ref()
                .filter(|it| it.drawn.is_some() || it.size == size);
            let size = own.map_or(size, |it| it.size);
            if own.is_none() {
                let number = pictures.insert(&source(drawing.node), size);
                *field = Some(Field {
                    number,
                    size,
                    shown: None,
                    drawn: None,
                    pixels: None,
                });
            }
            // On whole pixels, as the host draws it.
            let [left, top] = [x, y].map(|at| (at * scale).round());
            let [right, bottom] = [left + size[0] as f32, top + size[1] as f32];
            let [left, top, right, bottom] =
                [left, top, right, bottom].map(|pixel| on_pixel(pixel, scale));
            *drawing = Drawing {
                node: drawing.node,
                rectangle: (left, top, right - left, bottom - top),
                figure: Some(Box::new(Figure::Picture(exact_painted::Picture {
                    kind: 0,
                    source: source(drawing.node),
                    fit: 1,
                    tinted: false,
                    extend: 0,
                }))),
                clip: drawing.clip,
                within: drawing.within,
                faded: drawing.faded.take(),
                paint: None,
                patterns: 0,
                decor: None,
                text: None,
                glyphs: None,
                font: None,
                heading: None,
                colour: None,
                drawn_by_role: None,
                unread: None,
            };
        }
    }

    /// Takes what a surface shows.
    pub fn place(&mut self, surface: u32, images: &[Image]) {
        for field in self.all.values_mut().flatten() {
            let mut keys = images.iter().map(|image| image.key);
            if let Some(key) = keys.find(|key| key.picture == field.number) {
                field.shown = Some((surface, key));
            }
        }
    }

    /// Gives each surface the pixels of the fields that it shows.
    pub fn give(&mut self, mut to: impl FnMut(u32, RasterKey, Bytes)) {
        for field in self.all.values_mut().flatten() {
            let Some((surface, key)) = field.shown else {
                continue;
            };
            if let Some(pixels) = field.pixels.take() {
                let size = field.size;
                let pixels = match key.size == size {
                    true => pixels,
                    false => key.resample(&Picture::from_premultiplied(size, pixels)),
                };
                to(surface, key, pixels);
            }
        }
    }

    /// Whether one of them is a node.
    pub fn holds(&self, node: u32) -> bool {
        self.all.contains_key(&node)
    }

    /// Whether a picture is of a field.
    pub fn has(&self, key: &RasterKey) -> bool {
        let mut all = self.all.values().flatten();
        all.any(|field| field.number == key.picture)
    }
}

/// The position in points of the edge of a device pixel. The renderer rounds what it makes of that to a
/// 256th of a pixel, and far down a page not each `f32` comes out at the edge.
fn on_pixel(pixel: f32, scale: f32) -> f32 {
    let at = pixel / scale;
    let is_there = |at: &f32| (at * scale * 256.).round() == pixel * 256.;
    let near = [at, at.next_up(), at.next_down()];
    near.into_iter().find(is_there).unwrap_or(at)
}

/// What stands for the picture of a field among the sources of pictures.
fn source(node: u32) -> String {
    format!("field {node}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_painted::{Clip, RoleDrawing};
    use exact_uniform::{Scheme, Vectors, lower};

    const NODE: u32 = 7;

    fn field(rectangle: (f32, f32, f32, f32)) -> Drawing {
        Drawing {
            node: NODE,
            rectangle,
            paint: None,
            patterns: 0,
            decor: None,
            text: None,
            glyphs: None,
            font: None,
            heading: None,
            colour: None,
            figure: None,
            drawn_by_role: Some(RoleDrawing {
                role: exact_scene::Kind::Field.role(),
                flags: 0,
            }),
            unread: None,
            clip: Clip::Unclipped,
            within: None,
            faded: None,
        }
    }

    /// How a page shows its one field.
    fn shown(fields: &mut Fields, pictures: &mut Pictures, scale: f32, at: [f32; 2]) -> RasterKey {
        let mut display = [field((at[0], at[1], 300., 44.))];
        fields.show(display.iter_mut(), scale, pictures);
        let page = lower(
            &display,
            &[],
            pictures,
            &Vectors::default(),
            Scheme::Light,
            scale,
        );
        let images = page.unwrap().images;
        fields.place(0, &images);
        images[0].key
    }

    #[test]
    fn a_field_is_shown_with_the_pixels_that_the_host_draws() {
        for scale in [1., 1.5, 2., 2.625, 2.75, 3., 3.5] {
            for step in 0..1_000 {
                let (mut fields, mut pictures) = (Fields::default(), Pictures::default());
                fields.set(&[NODE], &mut pictures);
                let at = [16.3 + step as f32 * 0.07, step as f32 * 11.37];
                let size = [300., 44.].map(|side: f32| (side * scale).round() as u32);
                let key = shown(&mut fields, &mut pictures, scale, at);
                assert_eq!(key, RasterKey::whole(key.picture, size), "{scale} {at:?}");
            }
        }
    }

    #[test]
    fn a_field_is_shown_however_far_down_it_is() {
        let (mut fields, mut pictures) = (Fields::default(), Pictures::default());
        fields.set(&[NODE], &mut pictures);
        for step in 0..1_000 {
            let key = shown(
                &mut fields,
                &mut pictures,
                2.625,
                [0., 60_000. + step as f32 * 7.3],
            );
            fields.draw(
                NODE,
                [788, 116],
                vec![step as u8; 788 * 116 * 4],
                &mut pictures,
            );
            let key = match step {
                0 => key,
                _ => shown(
                    &mut fields,
                    &mut pictures,
                    2.625,
                    [0., 60_000. + step as f32 * 7.3],
                ),
            };
            let mut given = vec![];
            fields.give(|surface, key, pixels| given.push((surface, key, pixels.len())));
            assert_eq!(given, [(0, key, (key.size[0] * key.size[1] * 4) as usize)]);
        }
    }

    #[test]
    fn the_page_is_lowered_again_only_for_a_field_that_looks_different() {
        let (mut fields, mut pictures) = (Fields::default(), Pictures::default());
        assert!(fields.set(&[NODE], &mut pictures));
        assert!(!fields.set(&[NODE], &mut pictures));
        let key = shown(&mut fields, &mut pictures, 1., [0.; 2]);
        assert!(!fields.is_empty() && fields.holds(NODE) && fields.has(&key));
        assert!(fields.lacks(NODE, |_, _| false));
        let mut draw = |fields: &mut Fields, size: [u32; 2], shade| {
            let pixels = vec![shade; (size[0] * size[1] * 4) as usize];
            fields.draw(NODE, size, pixels, &mut pictures)
        };
        assert!(
            !draw(&mut fields, [300, 44], 1),
            "It is the first picture of it"
        );
        assert!(
            !fields.lacks(NODE, |_, _| false),
            "It waits for the next frame"
        );
        fields.give(|_, given, _| assert_eq!(given, key));
        assert!(!fields.lacks(NODE, |_, it| *it == key));
        assert!(
            fields.lacks(NODE, |_, _| false),
            "The surface has let go of it"
        );
        assert!(!draw(&mut fields, [300, 44], 1), "It is the same");
        assert!(draw(&mut fields, [300, 44], 2), "Its text is another");
        assert!(draw(&mut fields, [300, 60], 2), "It is taller");
        assert_ne!(shown(&mut fields, &mut pictures, 1., [0.; 2]), key);
        assert!(fields.set(&[], &mut pictures));
        assert!(!fields.lacks(NODE, |_, _| false));
        assert_eq!(pictures.size(&source(NODE)), None);
    }
}
