// Lazy Web `<chart>` renderer (<= 2.5 KiB Br; combined Chunk 1 + 2 + chart <= 9.0 KiB Br).
// Hardened 11 core + 4 local-defs SVG DOM with SubArenaId-namespaced `<defs>` IDs,
// native HTML text axes/legends, in-place `update(points)`, and main-thread scrubbing
// (`LLP 1210.000` D6.2, `LLP 1222.002` D2).
const SVG_NS = "http://www.w3.org/2000/svg", M = Math, S = String, N = Number, f2 = (v) => v.toFixed(2);
const err = (m) => { throw Error(m); };
const ALLOWED_TAGS = new Set("svg,g,path,rect,circle,ellipse,line,polyline,polygon,defs,linearGradient,stop,clipPath".split(","));
const ALLOWED_ATTRS = new Set("viewBox,preserveAspectRatio,d,x,y,width,height,rx,ry,cx,cy,r,x1,y1,x2,y2,fill,stroke,stroke-width,stroke-linecap,stroke-linejoin,opacity,offset,stop-color,stop-opacity,id,clip-path,aria-hidden".split(","));
const PALETTE = ["#2563eb", "#0d9488", "#d97706", "#dc2626", "#7c3aed"];

export function svgDefId(arenaId, localId) {
  const clean = S(localId).replace(/[^A-Za-z0-9_-]/g, "");
  if (!clean) err("InvalidSvgDefId");
  return `x3a-${arenaId >>> 0}-${clean}`;
}

export function svgLocalRef(arenaId, localId) {
  return `url(#${svgDefId(arenaId, localId)})`;
}

export function createSafeSvg(doc, tag, attrs = {}) {
  if (!ALLOWED_TAGS.has(tag)) err(`DisallowedSvgTag:${tag}`);
  const el = doc.createElementNS(SVG_NS, tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (!ALLOWED_ATTRS.has(k)) err(`DisallowedSvgAttr:${k}`);
    const s = S(v);
    if (k === "fill" || k === "stroke" || k === "clip-path") {
      const t = s.trim();
      if (/[\x00-\x1f\x7f\\]/.test(s) || (/url\s*\(|image-set\s*\(/i.test(t) && !/^url\(#x3a-[0-9]+-[A-Za-z0-9_-]+\)$/.test(t))) err("UnsafeSvgRef");
    }
    el.setAttribute(k, s);
  }
  return el;
}

export function mountChart(doc, host, spec) {
  const arenaId = spec.arenaId >>> 0, mark = spec.mark | 0;
  const w = M.min(M.max(N(spec.width) || 320, 40), 10000);
  const h = M.min(M.max(N(spec.height) || 160, 32), 10000);
  const pad = mark === 5 ? 2 : 8, pw = M.max(w - 2 * pad, 1), ph = M.max(h - 2 * pad, 1);
  const cx = w / 2, cy = h / 2, r = M.min(pw, ph) / 2;
  const fmt = spec.format || S;
  const ce = (t) => doc.createElement(t), cs = (t, a) => createSafeSvg(doc, t, a), ac = (p, c) => p.appendChild(c);

  const root = ce("div");
  root.className = "exact-chart";

  const svg = cs("svg", { viewBox: `0 0 ${w} ${h}`, preserveAspectRatio: "xMidYMid meet", "aria-hidden": "true" });
  const defs = cs("defs");
  const clip = cs("clipPath", { id: svgDefId(arenaId, "plot") });
  ac(clip, cs("rect", { x: 0, y: 0, width: w, height: h }));
  ac(defs, clip);

  if (mark === 2) {
    const grad = cs("linearGradient", { id: svgDefId(arenaId, "area"), x1: "0", y1: "0", x2: "0", y2: "1" });
    for (const s of [{ offset: "0%", "stop-color": PALETTE[0], "stop-opacity": "0.35" }, { offset: "100%", "stop-color": PALETTE[0], "stop-opacity": "0.02" }]) ac(grad, cs("stop", s));
    ac(defs, grad);
  }
  ac(svg, defs);

  const g = cs("g", { "clip-path": svgLocalRef(arenaId, "plot") });
  const plot = cs("g");
  const reticle = cs("line", { x1: "0", y1: S(pad), x2: "0", y2: S(h - pad), stroke: PALETTE[0], "stroke-width": "1", opacity: "0" });
  ac(g, plot); ac(g, reticle); ac(svg, g); ac(root, svg);

  // Native HTML text nodes for axis ticks, legend, and scrub callout (zero SVG <text>).
  const callout = ce("div");
  callout.className = "exact-chart-callout";
  ac(root, callout);
  const axisSpans = [];
  if (mark !== 5) {
    const axes = ce("div");
    axes.className = "exact-chart-axes";
    for (let i = 0; i < 4; i++) axisSpans.push(ac(axes, ce("span")));
    ac(root, axes);
  }

  const targets = [];
  let last = "", sel;
  const select = (t) => {
    sel = t;
    const x = f2(t ? t.x : 0);
    reticle.setAttribute("x1", x);
    reticle.setAttribute("x2", x);
    reticle.setAttribute("opacity", t ? "1" : "0");
    callout.textContent = t ? t.label : "";
    return t || null;
  };
  const update = (rawPts) => {
    const pts = (rawPts || []).slice(0, 120).filter((p) => N.isFinite(p.x) && N.isFinite(p.y));
    const key = pts.map((p) => [p.x, p.y]).join();
    if (key === last) return;
    last = key;
    if (plot.replaceChildren) plot.replaceChildren();
    else if (plot.children) plot.children.length = 0;
    targets.length = 0;

    let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
    for (const p of pts) { minX = M.min(minX, p.x); maxX = M.max(maxX, p.x); minY = M.min(minY, p.y); maxY = M.max(maxY, p.y); }
    if (mark === 1 || mark === 2) minY = M.min(minY, 0);
    if (mark === 1) maxY = M.max(maxY, 0);
    const dx = M.abs(maxX - minX) < 1e-12 ? 1 : maxX - minX;
    const dy = M.abs(maxY - minY) < 1e-12 ? 1 : maxY - minY;
    const py = (y) => pad + (1 - (y - minY) / dy) * ph;
    const sw = pw / pts.length, bw = M.max(sw * 0.72, 1), by = py(0);
    const tot = mark === 4 && pts.reduce((a, p) => a + M.max(0, p.y), 0) || 1;
    const at = (a) => `${f2(cx + r * M.sin(a))} ${f2(cy - r * M.cos(a))}`;
    const arc = `A${f2(r)} ${f2(r)} 0 0 1 `;
    let d = "", end = 0;
    pts.forEach((p, i) => {
      let x = mark === 1 ? pad + (i + 0.5) * sw : pad + ((p.x - minX) / dx) * pw, y = py(p.y);
      if (mark === 1) {
        // A value too small to see still gets one unit; zero gets none.
        const bh = p.y && M.max(M.abs(by - y), 1);
        ac(plot, cs("rect", { x: f2(x - bw / 2), y: f2(p.y > 0 ? by - bh : by), width: f2(bw), height: f2(bh), rx: "2", fill: PALETTE[0] }));
      } else if (mark === 3) {
        ac(plot, cs("circle", { cx: f2(x), cy: f2(y), r: "3.5", fill: PALETTE[0] }));
      } else if (mark === 4) {
        const sweep = M.max(0, p.y) / tot * M.PI * 2, m = end + sweep / 2;
        if (sweep <= 1e-5) return;
        // Split large slices because SVG omits an arc whose rounded endpoints coincide.
        const half = sweep > M.PI ? arc + at(m) : "";
        ac(plot, cs("path", { d: `M${cx} ${cy}L${at(end)}${half}${arc}${at(end += sweep)}Z`, fill: PALETTE[i % PALETTE.length] }));
        x = cx + r * 0.65 * M.sin(m);
        y = cy - r * 0.65 * M.cos(m);
      } else d += `${i ? "L" : "M"}${f2(x)} ${f2(y)}`;
      targets.push({ x, y, i, p, end, label: `${p.x}: ${fmt(p.y)}` });
    });
    if (d && mark === 2) {
      const base = f2(py(minY));
      ac(plot, cs("path", { d: `M${f2(targets[0].x)} ${base}L${d.slice(1)}L${f2(targets[targets.length - 1].x)} ${base}Z`, fill: svgLocalRef(arenaId, "area"), stroke: "none" }));
    }
    if (d) ac(plot, cs("path", { d, fill: "none", stroke: PALETTE[0], "stroke-width": mark === 5 ? "1.5" : "2", "stroke-linecap": "round", "stroke-linejoin": "round" }));
    // Several points can share an x; the one nearest in order is the same point.
    select(sel && targets.filter((t) => t.p.x === sel.p.x).sort((a, b) => M.abs(a.i - sel.i) - M.abs(b.i - sel.i))[0]);
    const labels = pts.length ? [fmt(minY), fmt(maxY), S(minX), S(maxX)] : "";
    axisSpans.forEach((sp, i) => { sp.textContent = labels[i] || ""; });
  };

  const scrubAt = (x, y) => {
    if (mark === 4) {
      const dx = x - cx, dy = y - cy, a = (M.atan2(dx, -dy) + M.PI * 2) % (M.PI * 2);
      return select(M.hypot(dx, dy) <= r && (targets.find((t) => a < t.end) || targets[targets.length - 1]));
    }
    const far = (t) => M.hypot(t.x - x, mark === 3 && t.y - y || 0);
    // At a step, a press to its right takes the later of the points that share the x.
    return select(N.isFinite(x) && targets.reduce((a, t) => far(t) < far(a) || far(t) === far(a) && t.x < x ? t : a, targets[0]));
  };
  if (svg.addEventListener) {
    const onPtr = (e) => {
      const b = svg.getBoundingClientRect(), k = M.min(b.width / w, b.height / h) || 1;
      scrubAt((e.clientX - b.left - b.width / 2) / k + cx, (e.clientY - b.top - b.height / 2) / k + cy);
    };
    svg.addEventListener("pointermove", onPtr);
    svg.addEventListener("pointerdown", onPtr);
  }
  update(spec.points);
  ac(host, root);
  return { root, svg, targets, scrubAt, callout, update };
}
