// The scroll render bench's cases (LLP 1144 D7): each a screen, the colour space its inks or pictures are in, and the
// container its rows scroll in. Both apps get a case's spec at launch (`spec`) and build the same screen from it and
// from the shared fixture (`fixture/`). Only the dimensions that interact are crossed: the containers in sRGB, the
// colour spaces in a plain scroll.

/** Text and colours: an in-sRGB colour written in sRGB and in Display P3, a P3 colour outside sRGB, and a colour above
 * SDR white (`rec2100-pq`, LLP 1100) */
export const TEXT_SPACES = ['srgb', 'srgb-in-p3', 'p3', 'hdr'];
/** Pictures' sources (fixture/pictures.swift) */
export const PICTURE_SPACES = ['srgb', 'p3', 'deep', 'gainmap', 'pq', 'hlg'];
/** A plain `scroll` (UIKit: a `UIScrollView` of views), a virtualized list (a `UICollectionView` list with reused
 * cells) and an inset-grouped list */
export const CONTAINERS = ['scroll', 'list', 'grouped'];

const SRGB_INKS = [[0xd0, 0x20, 0x30], [0x16, 0x84, 0x48], [0x18, 0x64, 0xd8]];
const P3_INKS = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
/** Above SDR white, in linear Rec. 2020 with SDR white at 1. Clipped to sRGB, each keeps its strongest channel more
 * than twice each of the others, so a capture that clips them still tells their hues (`inkProblems` in run.mjs). */
const HDR_INKS = [[2, 0.4, 0.4], [0.4, 2, 0.4], [0.4, 0.4, 2.4]];

const decode = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const encode = (c) => (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055);
const apply = (m, v) => m.map((row) => row[0] * v[0] + row[1] * v[1] + row[2] * v[2]);
// Linear sRGB to linear Display P3, and linear Rec. 2020 to linear sRGB (both D65)
const SRGB_TO_P3 = [[0.8224621, 0.177538, 0], [0.0331941, 0.9668058, 0], [0.0170827, 0.0723974, 0.9105199]];
const REC2020_TO_SRGB = [[1.6604910, -0.5876411, -0.0728499], [-0.1245505, 1.1328999, -0.0083494], [-0.0181508, -0.1005789, 1.1187297]];
/** BT.2100 PQ of a linear value with SDR white (203 cd/m²) at 1 */
function pq(linear) {
  const y = Math.max(0, (linear * 203) / 10000), m1 = 0.1593017578125, m2 = 78.84375, c1 = 0.8359375, c2 = 18.8515625, c3 = 18.6875;
  return ((c1 + c2 * y ** m1) / (1 + c3 * y ** m1)) ** m2;
}
const fixed = (v) => v.map((c) => Number(c.toFixed(6)));

const P3_TO_SRGB = [[1.2249401, -0.2249404, 0], [-0.0420569, 1.0420571, 0], [-0.0196376, -0.0786361, 1.0982735]];

/** Each space's three inks: `css` for Exact; for the UIKit twin the Core Graphics space and components that paint the
 * same colour (an HDR ink as Exact draws it, in extended linear sRGB) and, above SDR white, the headroom Exact tags it
 * with, its peak in linear Rec. 2020 (`ColorRange.headroom`); and `linear`, the colour in extended linear sRGB, which a
 * capture of it should read */
export function inks(space) {
  return painted(space).map((ink) => ({ ...ink, linear: fixed(toLinear(ink)) }));
}
const toLinear = ({ space, components: c }) => space === 'sRGB' ? c.map(decode) : space === 'displayP3' ? apply(P3_TO_SRGB, c.map(decode)) : c;

function painted(space) {
  const css = (name, v) => `color(${name} ${fixed(v).join(' ')})`;
  switch (space) {
    case 'srgb': return SRGB_INKS.map((c) => ({ css: `rgb(${c.join(' ')})`, space: 'sRGB', components: fixed(c.map((x) => x / 255)) }));
    case 'srgb-in-p3': return SRGB_INKS.map((c) => {
      const p3 = apply(SRGB_TO_P3, c.map((x) => decode(x / 255))).map(encode);
      return { css: css('display-p3', p3), space: 'displayP3', components: fixed(p3) };
    });
    case 'p3': return P3_INKS.map((v) => ({ css: css('display-p3', v), space: 'displayP3', components: v }));
    case 'hdr': return HDR_INKS.map((v) => ({ css: css('rec2100-pq', v.map(pq)), space: 'extendedLinearSRGB', components: fixed(apply(REC2020_TO_SRGB, v)), headroom: Math.max(...v) }));
  }
  throw new Error(`no inks for ${space}`);
}

/** Every case of the matrix, by name */
export function cases() {
  const out = [{ name: 'calibration-base', screen: 'calibration-base' }, { name: 'calibration', screen: 'calibration' }, { name: 'controls', screen: 'controls' }];
  for (const space of TEXT_SPACES) for (const ink of ['single', 'runs']) out.push({ name: `text-${space}-${ink}`, screen: 'text', space, ink, container: 'scroll' });
  for (const variant of ['clamped', 'masked']) out.push({ name: `text-${variant}`, screen: 'text', space: 'srgb', ink: 'single', container: 'scroll', variant });
  for (const space of PICTURE_SPACES) out.push({ name: `pictures-${space}`, screen: 'pictures', space, container: 'scroll' });
  for (const space of TEXT_SPACES) out.push({ name: `colours-${space}`, screen: 'colours', space, container: 'scroll' });
  out.push({ name: 'effects', screen: 'effects', space: 'srgb', container: 'scroll' });
  for (const screen of ['text', 'pictures', 'colours', 'effects']) {
    for (const container of ['list', 'grouped']) out.push({ name: `${screen}-${container}`, screen, space: 'srgb', ink: 'single', container });
  }
  out.push({ name: 'mixed', screen: 'mixed', space: 'srgb', container: 'scroll' });
  out.push({ name: 'changing', screen: 'changing', space: 'srgb', container: 'scroll' });
  // Dark appearance changes the system's backgrounds, label colours and materials, so it crosses one case of each screen
  // it can change; the changing screen is for churn alone (LLP 1144 D7)
  for (const base of ['text-srgb-single', 'pictures-srgb', 'colours-srgb', 'effects', 'mixed']) {
    out.push({ ...out.find((c) => c.name === base), name: `${base}-dark`, appearance: 'dark' });
  }
  return out;
}

/** The admitted case that mounts the most layers, which the walk's cost is checked on (run.mjs's `walkCost`) */
export const WALK_CASE = 'mixed';

/** The hourly set (LLP 1144 D7, "The lane"): sRGB, P3-outside-sRGB and HDR text, sRGB and P3 pictures in a plain
 * scroll, text in a virtualized list, the mixed screen and the changing screen */
export const HOURLY = ['text-srgb-single', 'text-p3-single', 'text-hdr-single', 'pictures-srgb', 'pictures-p3', 'text-list', 'mixed', 'changing'];

/** The scroll distances, in points of a fling's travel, at which the changing screen makes one replacement each; all
 * lie within a qualifying fling's shortest travel (`MIN_FLING_TRAVEL`) */
export const REPLACE_AT = [300, 600, 900, 1200, 1500];
export const MIN_FLING_TRAVEL = 1800;

/** What a launch of `c` hands its app: the case and what the screen draws with */
export const spec = (c) => ({ ...c, inks: c.space && TEXT_SPACES.includes(c.space) ? inks(c.space) : inks('srgb'), replaceAt: REPLACE_AT });
