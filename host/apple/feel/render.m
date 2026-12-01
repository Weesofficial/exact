// Render inventories for the scroll-feel recorder (feel.m; LLP 1144 D6): what an app hands Core Animation, read from
// its model layer tree. The render tree built from it is private, so an inventory says what the render server was
// given, not what it did. It runs only under `FEEL_RENDER`, which also keeps feel.m's display link, stack sampler
// and blank check off, so the recorder drives no update of its own:
//   FEEL_RENDER=rest    a request in `$FEEL_OUT.render` (JSON) moves a scroller and reads the tree once it settles;
//                       `{"op":"idle"}` in any mode waits for the app to settle and reads no tree;
//                       `{"op":"capture", rects}` and `{"op":"inks", rects, inks}` read the screen's colours
//   FEEL_RENDER=moving  while `$FEEL_OUT.mark` exists, a passive UIUpdateLink reads it after each update's commit
//   FEEL_RENDER=churn   while `$FEEL_OUT.mark` exists, a hook on -[CALayer setContents:] counts what is set
// Lines it writes (README.md, "Render inventories", says what each count means):
//   {"k":"inventory", why, …counts}   an inventory: `rest` (with its offset and whether it settled) or `moving`
//   {"k":"idle", t, settled, tries, pending}   an idle request's answer
//   {"k":"capture", t, space, patches}   a capture's colours
//   {"k":"inks", t, space, near, hue}   how much of each ink shows in each rectangle
//   {"k":"mark", t, on}   a mark began or ended
//   {"k":"m", t, u, y, tr, dr, de}   a marked update: the followed scroller's offset and motion
//   {"k":"moved", t, updates, phaseCallbacks}   a moving mark's end
//   {"k":"churn", t, sets, sources, bytes, unknown, unknownKinds, updates, phaseCallbacks}   a churn mark's end
#import <UIKit/UIKit.h>
#import <QuartzCore/QuartzCore.h>
#import <IOSurface/IOSurfaceRef.h>
#import <objc/runtime.h>
#include <os/lock.h>
#include <stdatomic.h>
#import "feel.h"

// ---- one walk of the tree ---------------------------------------------------------------------------------------
static NSString *const kKinds[] = {@"contents", @"background", @"border", @"gradient", @"shape", @"text", @"metal", @"material"};
enum { kContents, kBackground, kBorder, kGradient, kShape, kText, kMetal, kMaterialKind, kKindCount };
static NSString *const kFeatures[] = {@"mask", @"group", @"shadow", @"corner", @"filter", @"rasterize", @"material"};
enum { kMask, kGroup, kShadow, kCorner, kFilter, kRasterize, kMaterial, kFeatureCount };
static NSArray *imageColumns(void) {
  return @[@"x", @"y", @"width", @"height", @"pixelsWide", @"pixelsHigh", @"bitsPerComponent", @"bitsPerPixel", @"bytesPerRow",
           @"space", @"headroom", @"footprint", @"source", @"sourceScale", @"range"];
}

/// The classes only a name can tell (LLP 1035.003: development tools alone name them), nil where this runtime has none
static Class gBackdropClass, gPortalClass;
/// Exact's own text layers: a paragraph's ink, and a single-ink paragraph's coverage mask with a tint (LLP 1100)
static Class gExactInk, gExactCoverage;

static double rounded(double v, double unit) { return round(v / unit) * unit; }

/// A CGColor's content headroom (iOS 26), 0 where it is untagged or the system has no such tag
static double colorHeadroom(CGColorRef c) {
  if (@available(iOS 26.0, *)) return CGColorGetContentHeadroom(c);
  return 0;
}

static NSString *headroomKey(double h) { return h > 0 ? [NSString stringWithFormat:@"%g", rounded(h, 0.01)] : @"untagged"; }
static void bump(NSMutableDictionary *d, NSString *key) { d[key] = @([d[key] integerValue] + 1); }

/// What a source the walk cannot size is: its class, or for a Core Foundation object (a drawing store, an image queue)
/// its type's name
static NSString *kindOf(id contents) {
  NSString *name = NSStringFromClass([contents class]);
  if (![name isEqualToString:@"__NSCFType"]) return name;
  CFStringRef type = CFCopyTypeIDDescription(CFGetTypeID((__bridge CFTypeRef)contents));
  return type ? (__bridge_transfer NSString *)type : name;
}

@interface FeelWalk : NSObject {
@public
  CALayer *root;
  CGFloat scale;
  CGRect viewport;
  NSInteger visited, mounted, layers, animating, held;
  double bounds;
  BOOL settling;  // a read the settle rule compares, which reads a held layer at its model values (`walk`)
  NSInteger kinds[kKindCount];
  NSInteger features[kFeatureCount];
  double featurePixels[kFeatureCount];
  NSInteger backdrops, portals;
  double backdropPixels, portalPixels;
  NSMutableArray *images, *surfaces;
  NSMutableDictionary<NSValue *, NSNumber *> *sources;  // a source's address → its ordinal
  NSMutableDictionary<NSNumber *, NSNumber *> *imageBytes;  // an image source's ordinal → its largest decoded footprint
  NSMutableDictionary *drawn, *unknownKinds, *preferred, *toneMap, *contentsHeadroom, *contentsTags, *colorTags, *colorSpaces;
  double surfaceBytes;
  NSInteger unknown;
}
@end
@implementation FeelWalk
@end

/// `layer`'s bounds in the window's layer space: its own presentation values when it animates
static CGRect windowRect(FeelWalk *w, CALayer *layer, CALayer *read) {
  if (read == layer) return [layer convertRect:layer.bounds toLayer:w->root];
  return [read convertRect:read.bounds toLayer:w->root.presentationLayer ?: w->root];
}

/// Where a picture's contents land in its layer's bounds, as `contentsGravity` places them: the shown size in points
static CGSize shownSize(CALayer *layer, CGSize bounds, CGSize picture) {
  NSString *g = layer.contentsGravity;
  if ([g isEqualToString:kCAGravityResize] || picture.width <= 0 || picture.height <= 0) return bounds;
  if ([g isEqualToString:kCAGravityResizeAspect] || [g isEqualToString:kCAGravityResizeAspectFill]) {
    double sx = bounds.width / picture.width, sy = bounds.height / picture.height;
    double s = [g isEqualToString:kCAGravityResizeAspect] ? MIN(sx, sy) : MAX(sx, sy);
    return CGSizeMake(picture.width * s, picture.height * s);
  }
  return picture;  // the other gravities place the picture at its own size
}

/// A source seen in this walk: its ordinal, the same for every description that shares it
static NSInteger sourceOrdinal(FeelWalk *w, const void *address, BOOL *first) {
  NSValue *key = [NSValue valueWithPointer:address];
  NSNumber *seen = w->sources[key];
  *first = seen == nil;
  if (!seen) w->sources[key] = seen = @(w->sources.count);
  return seen.integerValue;
}

/// What `layer` shows as its contents, sized without reading its pixels: an image's description, a surface's
/// allocation, or for a layer that draws its own, its `contentsFormat` (a hint for a drawing store, CALayer.h)
static void recordContents(FeelWalk *w, CALayer *layer, CGRect rect) {
  id contents = layer.contents;
  if (!contents) return;
  CFTypeRef ref = (__bridge CFTypeRef)contents;
  BOOL first = NO;
  if (CFGetTypeID(ref) == CGImageGetTypeID()) {
    CGImageRef image = (CGImageRef)ref;
    CGDataProviderRef provider = CGImageGetDataProvider(image);
    NSInteger source = sourceOrdinal(w, provider ? (const void *)provider : (const void *)image, &first);
    size_t width = CGImageGetWidth(image), height = CGImageGetHeight(image), perRow = CGImageGetBytesPerRow(image);
    double footprint = (double)perRow * height;
    NSNumber *held = w->imageBytes[@(source)];
    if (!held || held.doubleValue < footprint) w->imageBytes[@(source)] = @(footprint);
    CGColorSpaceRef space = CGImageGetColorSpace(image);
    NSString *spaceName = space ? (__bridge_transfer NSString *)CGColorSpaceCopyName(space) : nil;
    if (!spaceName) spaceName = space ? [NSString stringWithFormat:@"model %d", CGColorSpaceGetModel(space)] : @"none";
    double headroom = 0;
    if (@available(iOS 18.0, *)) headroom = CGImageGetContentHeadroom(image);
    bump(w->contentsTags, headroomKey(headroom));
    // The picture's pixels against the pixels it is shown at, after its crop and gravity
    CGRect crop = layer.contentsRect;
    CGSize cropped = CGSizeMake(width * crop.size.width, height * crop.size.height);
    CGFloat contentsScale = layer.contentsScale > 0 ? layer.contentsScale : 1;
    CGSize shown = shownSize(layer, layer.bounds.size, CGSizeMake(cropped.width / contentsScale, cropped.height / contentsScale));
    double toWindow = layer.bounds.size.width > 0 ? rect.size.width / layer.bounds.size.width : 1;
    double shownWide = shown.width * toWindow * w->scale, shownHigh = shown.height * toWindow * w->scale;
    double sourceScale = shownWide > 0 && shownHigh > 0 ? MAX(cropped.width / shownWide, cropped.height / shownHigh) : 0;
    // The layer's dynamic range: a standard one renders contents tagged above SDR white in SDR (CALayer.h)
    NSString *range = @"unknown";
    if (@available(iOS 26.0, *)) range = layer.preferredDynamicRange ?: @"standard";
    [w->images addObject:@[@(rounded(rect.origin.x, 0.1)), @(rounded(rect.origin.y, 0.1)), @(rounded(rect.size.width, 0.1)),
      @(rounded(rect.size.height, 0.1)), @(width), @(height), @(CGImageGetBitsPerComponent(image)), @(CGImageGetBitsPerPixel(image)),
      @(perRow), spaceName, @(rounded(headroom, 0.01)), @(footprint), @(source), @(rounded(sourceScale, 0.01)), range]];
  } else if (CFGetTypeID(ref) == IOSurfaceGetTypeID()) {
    IOSurfaceRef surface = (IOSurfaceRef)ref;
    NSInteger source = sourceOrdinal(w, surface, &first);
    OSType format = IOSurfaceGetPixelFormat(surface);
    char fourcc[5] = {(char)(format >> 24), (char)(format >> 16), (char)(format >> 8), (char)format, 0};
    size_t alloc = IOSurfaceGetAllocSize(surface);
    if (first) w->surfaceBytes += alloc;
    double headroom = 0;
    if (@available(iOS 18.0, *)) {
      CFTypeRef tag = IOSurfaceCopyValue(surface, kIOSurfaceContentHeadroom);
      if (tag && CFGetTypeID(tag) == CFNumberGetTypeID()) CFNumberGetValue(tag, kCFNumberDoubleType, &headroom);
      if (tag) CFRelease(tag);
    }
    bump(w->contentsTags, headroomKey(headroom));
    [w->surfaces addObject:@[@(IOSurfaceGetWidth(surface)), @(IOSurfaceGetHeight(surface)), @(fourcc), @(alloc), @(source)]];
  } else {
    sourceOrdinal(w, (__bridge const void *)contents, &first);
    if (first) { w->unknown++; bump(w->unknownKinds, kindOf(contents)); }
    bump(w->drawn, layer.contentsFormat ?: @"unknown");
  }
}

/// The headroom tags and spaces of the colours `layer` paints, kept apart from its contents'
static void recordColors(FeelWalk *w, CALayer *layer) {
  NSMutableArray *colors = [NSMutableArray array];
  if (layer.backgroundColor) [colors addObject:(__bridge id)layer.backgroundColor];
  if (layer.borderWidth > 0 && layer.borderColor) [colors addObject:(__bridge id)layer.borderColor];
  if (layer.shadowOpacity > 0 && layer.shadowColor) [colors addObject:(__bridge id)layer.shadowColor];
  if ([layer isKindOfClass:CAGradientLayer.class]) [colors addObjectsFromArray:((CAGradientLayer *)layer).colors ?: @[]];
  for (id c in colors) {
    bump(w->colorTags, headroomKey(colorHeadroom((__bridge CGColorRef)c)));
    CGColorSpaceRef space = CGColorGetColorSpace((__bridge CGColorRef)c);
    NSString *name = space ? (__bridge_transfer NSString *)CGColorSpaceCopyName(space) : nil;
    bump(w->colorSpaces, name ?: @"unnamed");
  }
}

static BOOL visibleColor(CGColorRef c) { return c && CGColorGetAlpha(c) > 0; }

/// Whether a compositing filter blends otherwise than as normal: the same test as RenderInventoryIOS.swift's
static BOOL blends(id filter) { return filter && !([filter isKindOfClass:NSString.class] && [filter isEqualToString:@"normalBlendMode"]); }

/// Whether `layer` draws text: a CATextLayer, a label's or a text view's layers, or Exact's ink, whose class also
/// holds a paragraph's lines and draws nothing there
static BOOL drawsText(CALayer *layer, UIView *view, BOOL inTextView) {
  if ([layer isKindOfClass:CATextLayer.class] || [view isKindOfClass:UILabel.class]) return YES;
  if (gExactInk && [layer isKindOfClass:gExactInk]) return layer.contents != nil;
  if (gExactCoverage && [view isKindOfClass:gExactCoverage]) return YES;
  return inTextView && layer.contents != nil;
}

/// `layer` and what lies under it. `clip` is what the masksToBounds ancestors and the viewport leave, in the window's
/// space; `opacity` the ancestors' product; `inMaterial` holds inside a material's own layers (its backdrop, tint
/// and overlays, all but its content view), where only the material counts; `inTextView` inside a text view or field.
static void walk(FeelWalk *w, CALayer *layer, CGRect clip, float opacity, BOOL inMaterial, BOOL inTextView) {
  w->visited++;
  // A layer under an animation is read where it shows, at its presentation values. One held by animations of infinite
  // duration only, as a system bar's glass is held to another layer's geometry, is counted apart (`held`), and a read
  // the settle rule compares takes its model values: reading its presentation wakes the app's main run loop every time,
  // so a screen with one would never settle.
  BOOL finite = NO;
  for (NSString *key in layer.animationKeys) if (isfinite([layer animationForKey:key].duration)) { finite = YES; break; }
  BOOL heldOnly = layer.animationKeys.count && !finite;
  // Asking for the presentation layer is what wakes the app, so a held layer's is not asked for while settling
  CALayer *read = finite || (heldOnly && !w->settling) ? layer.presentationLayer ?: layer : layer;
  if (finite) w->animating++;
  else if (heldOnly) w->held++;
  float shown = opacity * read.opacity;
  // An empty mask shows nothing of the layer or its sublayers (Exact's canvas child, which its surface draws)
  if (read.hidden || shown <= 0 || (layer.mask && CGRectIsEmpty(layer.mask.bounds))) return;
  w->mounted++;
  CGRect rect = windowRect(w, layer, read), visible = CGRectIntersection(rect, clip);
  BOOL drawn = !CGRectIsNull(visible) && visible.size.width > 0 && visible.size.height > 0;
  double pixels = drawn ? visible.size.width * visible.size.height * w->scale * w->scale : 0;
  UIView *view = [layer.delegate isKindOfClass:UIView.class] ? (UIView *)layer.delegate : nil;
  BOOL material = [view isKindOfClass:UIVisualEffectView.class] && !inMaterial;
  BOOL textView = inTextView || [view isKindOfClass:UITextView.class] || [view isKindOfClass:UITextField.class];
  NSInteger sublayers = read.sublayers.count;
  if (drawn) {
    w->layers++;
    w->bounds += pixels;
    if (gBackdropClass && [layer isKindOfClass:gBackdropClass]) { w->backdrops++; w->backdropPixels += pixels; }
    if (gPortalClass && [layer isKindOfClass:gPortalClass]) { w->portals++; w->portalPixels += pixels; }
    recordContents(w, layer, rect);
    if (layer.mask) recordContents(w, layer.mask, rect);
    if (material) { w->kinds[kMaterialKind]++; w->features[kMaterial]++; w->featurePixels[kMaterial] += pixels; }
    if (!inMaterial && !material) {
      BOOL has[kKindCount] = {
        [kContents] = layer.contents != nil,
        [kBackground] = visibleColor(read.backgroundColor),
        [kBorder] = read.borderWidth > 0 && visibleColor(read.borderColor),
        [kGradient] = [layer isKindOfClass:CAGradientLayer.class],
        [kShape] = [layer isKindOfClass:CAShapeLayer.class],
        [kText] = drawsText(layer, view, textView),
        [kMetal] = [layer isKindOfClass:CAMetalLayer.class],
      };
      for (int k = 0; k < kKindCount; k++) if (has[k]) w->kinds[k]++;
      BOOL needs[kFeatureCount] = {
        [kMask] = layer.mask != nil,
        [kGroup] = read.opacity < 1 && read.allowsGroupOpacity && sublayers > 0,
        [kShadow] = read.shadowOpacity > 0 && read.shadowPath == NULL,
        [kCorner] = read.cornerRadius > 0 && read.masksToBounds && sublayers > 0,
        [kFilter] = read.filters.count > 0 || blends(read.compositingFilter),
        [kRasterize] = read.shouldRasterize,
      };
      for (int f = 0; f < kFeatureCount; f++) if (needs[f]) { w->features[f]++; w->featurePixels[f] += pixels; }
    }
    if (@available(iOS 26.0, *)) {
      bump(w->preferred, layer.preferredDynamicRange ?: @"standard");
      bump(w->contentsHeadroom, headroomKey(layer.contentsHeadroom));
    }
    if (@available(iOS 18.0, *)) bump(w->toneMap, layer.toneMapMode ?: @"automatic");
    recordColors(w, read);
  }
  CGRect inner = read.masksToBounds ? CGRectIntersection(clip, rect) : clip;
  CALayer *content = material ? ((UIVisualEffectView *)view).contentView.layer : nil;
  for (CALayer *sublayer in layer.sublayers) walk(w, sublayer, inner, shown, inMaterial || (material && sublayer != content), textView);
}

static NSArray *tally(NSInteger count, double pixels) { return @[@(count), @(round(pixels))]; }

/// The inventory of `window`: its structural fields only, so two of the same tree are equal. `settling` reads a layer
/// held by animations of infinite duration at its model values, for the settle rule's comparison (`walk`).
static NSMutableDictionary *inventory(UIWindow *window, BOOL settling) {
  FeelWalk *w = [FeelWalk new];
  w->settling = settling;
  w->root = window.layer;
  w->scale = window.traitCollection.displayScale;
  w->viewport = window.bounds;
  w->images = [NSMutableArray array]; w->surfaces = [NSMutableArray array];
  w->sources = [NSMutableDictionary dictionary]; w->imageBytes = [NSMutableDictionary dictionary];
  w->drawn = [NSMutableDictionary dictionary]; w->unknownKinds = [NSMutableDictionary dictionary]; w->preferred = [NSMutableDictionary dictionary];
  w->toneMap = [NSMutableDictionary dictionary]; w->contentsHeadroom = [NSMutableDictionary dictionary];
  w->contentsTags = [NSMutableDictionary dictionary]; w->colorTags = [NSMutableDictionary dictionary];
  w->colorSpaces = [NSMutableDictionary dictionary];
  walk(w, window.layer, window.bounds, 1, NO, NO);
  NSMutableDictionary *kinds = [NSMutableDictionary dictionary], *features = [NSMutableDictionary dictionary];
  for (int k = 0; k < kKindCount; k++) kinds[kKinds[k]] = @(w->kinds[k]);
  for (int f = 0; f < kFeatureCount; f++) features[kFeatures[f]] = tally(w->features[f], w->featurePixels[f]);
  double imageBytes = 0;
  for (NSNumber *b in w->imageBytes.allValues) imageBytes += b.doubleValue;
  double viewportPixels = w->viewport.size.width * w->viewport.size.height * w->scale * w->scale;
  return [@{
    @"style": window.traitCollection.userInterfaceStyle == UIUserInterfaceStyleDark ? @"dark" : @"light",
    @"visited": @(w->visited), @"mounted": @(w->mounted), @"layers": @(w->layers), @"animating": @(w->animating), @"held": @(w->held),
    @"bounds": @(round(w->bounds)), @"boundsPerViewport": @(viewportPixels > 0 ? rounded(w->bounds / viewportPixels, 0.001) : 0),
    @"kinds": kinds, @"features": features,
    @"private": @{@"backdrop": gBackdropClass ? tally(w->backdrops, w->backdropPixels) : @"unavailable",
                  @"portal": gPortalClass ? tally(w->portals, w->portalPixels) : @"unavailable"},
    @"storage": @{@"images": w->images, @"imageColumns": imageColumns(), @"surfaces": w->surfaces,
                  @"surfaceColumns": @[@"pixelsWide", @"pixelsHigh", @"format", @"allocSize", @"source"],
                  @"drawn": w->drawn, @"bytes": @{@"surfaces": @(w->surfaceBytes), @"imageEstimate": @(imageBytes)},
                  @"unknown": @(w->unknown), @"unknownKinds": w->unknownKinds, @"sources": @(w->sources.count)},
    @"range": @{@"preferredDynamicRange": w->preferred, @"toneMapMode": w->toneMap, @"contentsHeadroom": w->contentsHeadroom,
                @"contentsTags": w->contentsTags, @"colorTags": w->colorTags, @"colorSpaces": w->colorSpaces},
  } mutableCopy];
}

/// The key window, else the first shown one: the window the app draws in
static UIWindow *appWindow(void) {
  NSArray<UIWindow *> *windows = FeelWindows();
  for (UIWindow *w in windows) if (w.isKeyWindow) return w;
  return windows.firstObject;
}

/// Whether `s` has content beyond its port on either axis
static BOOL scrolls(UIScrollView *s) {
  UIEdgeInsets in = s.adjustedContentInset;
  return s.contentSize.height + in.top + in.bottom > s.bounds.size.height + 1 || s.contentSize.width + in.left + in.right > s.bounds.size.width + 1;
}

/// The scroll view to move: the innermost shown one at `point` (window points), else the largest shown one with
/// content beyond its port, the deeper of two the same size; at least 40 pt each way
static void findScroller(UIView *v, NSInteger depth, CGPoint p, UIScrollView **best, double *bestArea, NSInteger *bestDepth) {
  if (v.hidden || v.alpha < 0.01) return;
  if ([v isKindOfClass:UIScrollView.class] && v.bounds.size.width >= 40 && v.bounds.size.height >= 40) {
    CGRect f = [v convertRect:v.bounds toView:nil];
    double area = f.size.width * f.size.height;
    BOOL better = isnan(p.x) ? scrolls((UIScrollView *)v) && area >= *bestArea : CGRectContainsPoint(f, p) && depth > *bestDepth;
    if (better) { *best = (UIScrollView *)v; *bestArea = area; *bestDepth = depth; }
  }
  for (UIView *c in v.subviews) findScroller(c, depth + 1, p, best, bestArea, bestDepth);
}

static UIScrollView *scrollerAt(UIWindow *window, NSArray *point) {
  UIScrollView *best = nil;
  double area = 0;
  NSInteger depth = -1;
  CGPoint p = point.count == 2 ? CGPointMake([point[0] doubleValue], [point[1] doubleValue]) : CGPointMake(NAN, NAN);
  findScroller(window, 0, p, &best, &area, &depth);
  return best;
}

/// `offset` within `s`'s scroll range: from its top inset to its content's end
static CGPoint clamped(UIScrollView *s, CGPoint offset) {
  UIEdgeInsets in = s.adjustedContentInset;
  double maxX = MAX(-in.left, s.contentSize.width + in.right - s.bounds.size.width);
  double maxY = MAX(-in.top, s.contentSize.height + in.bottom - s.bounds.size.height);
  return CGPointMake(MIN(MAX(offset.x, -in.left), maxX), MIN(MAX(offset.y, -in.top), maxY));
}

// ---- at rest: a request, read once the tree settles ------------------------------------------------------------
// The work an app reports pending, its text rasters, picture loads and decodes: `+[FeelPendingWork pending]`, a class
// an app names so in the Objective-C runtime (Exact's development build does, PendingWorkIOS.swift); -1 where the app
// has no such class, or cannot count yet
static Class gPendingClass;
static NSInteger pendingWork(void) {
  if (!gPendingClass) return -1;
  NSInteger (*count)(id, SEL) = (NSInteger (*)(id, SEL))[gPendingClass methodForSelector:@selector(pending)];
  return count(gPendingClass, @selector(pending));
}
static id pendingJSON(NSInteger pending) { return pending >= 0 ? @(pending) : @"unreported"; }

/// Read the tree every 100 ms until two reads in a row are equal with the main run loop woken only by the second
/// read and no work pending that the app reports, or `deadline` passes. `most` is the most work pending seen so far.
static void settle(NSDictionary *request, NSDictionary *previous, uint64_t wakes, double deadline, NSInteger tries, NSInteger most) {
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC), dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
    dispatch_async(dispatch_get_main_queue(), ^{
      BOOL idle = FeelWakes() - wakes == 1;
      NSInteger pending = pendingWork(), seen = MAX(most, pending);
      UIWindow *window = appWindow();
      NSMutableDictionary *compared = window ? inventory(window, YES) : [NSMutableDictionary dictionary];
      uint64_t now = FeelWakes();
      BOOL same = previous && [previous isEqualToDictionary:compared];
      if ((same && idle && pending <= 0) || CACurrentMediaTime() > deadline) {
        // The read written is of what shows: a held layer at its presentation values
        double t0 = CACurrentMediaTime();
        NSMutableDictionary *inv = window ? inventory(window, NO) : compared;
        double ms = (CACurrentMediaTime() - t0) * 1000;
        UIScrollView *s = window ? scrollerAt(window, request[@"at"]) : nil;
        inv[@"k"] = @"inventory"; inv[@"why"] = @"rest"; inv[@"t"] = @(t0); inv[@"ms"] = @(rounded(ms, 0.001));
        inv[@"settled"] = @(same && idle && pending <= 0); inv[@"tries"] = @(tries);
        inv[@"pending"] = pendingJSON(pending); inv[@"pendingSeen"] = pendingJSON(seen);
        inv[@"label"] = request[@"label"] ?: @"";
        CGRect frame = s ? [s convertRect:s.bounds toView:nil] : CGRectZero;
        if (s) inv[@"scroller"] = @{@"frame": @[@(frame.origin.x), @(frame.origin.y), @(frame.size.width), @(frame.size.height)],
          @"offset": @[@(s.contentOffset.x), @(s.contentOffset.y)],
          @"contentSize": @[@(s.contentSize.width), @(s.contentSize.height)], @"size": @[@(s.bounds.size.width), @(s.bounds.size.height)],
          @"inset": @[@(s.adjustedContentInset.top), @(s.adjustedContentInset.left), @(s.adjustedContentInset.bottom), @(s.adjustedContentInset.right)]};
        FeelEmit(FeelJSON(inv));
        return;
      }
      settle(request, compared, now, deadline, tries + 1, seen);
    });
  });
}

/// `{"op":"idle"}`: wait, reading no tree, until the main run loop woke only for this check and the app reports no
/// work pending, twice in a row 100 ms apart, or 5 s pass; then `{"k":"idle", settled, tries, pending, style}`, `style`
/// the window's appearance
static void idle(uint64_t wakes, NSInteger quiet, double deadline, NSInteger tries) {
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC), dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
    dispatch_async(dispatch_get_main_queue(), ^{
      NSInteger pending = pendingWork();
      NSInteger now = FeelWakes() - wakes == 1 && pending <= 0 ? quiet + 1 : 0;
      if (now >= 2 || CACurrentMediaTime() > deadline) {
        UIWindow *window = appWindow();
        FeelEmit(FeelJSON(@{@"k": @"idle", @"t": @(CACurrentMediaTime()), @"settled": @(now >= 2), @"tries": @(tries),
                            @"pending": pendingJSON(pending),
                            @"style": window.traitCollection.userInterfaceStyle == UIUserInterfaceStyleDark ? @"dark" : @"light"}));
        return;
      }
      idle(FeelWakes(), now, deadline, tries + 1);
    });
  });
}

/// `{"offset":[x,y], "at":[x,y], "label":…}`: move the scroller at `at` (else the largest) to `offset` and read the
/// tree once it settles, within 5 s
static void rest(NSDictionary *request) {
  UIWindow *window = appWindow();
  UIScrollView *s = window ? scrollerAt(window, request[@"at"]) : nil;
  NSArray *offset = request[@"offset"];
  if (s && offset.count == 2) [s setContentOffset:clamped(s, CGPointMake([offset[0] doubleValue], [offset[1] doubleValue])) animated:NO];
  double deadline = CACurrentMediaTime() + 5;
  // The first count of pending work, taken in a block queued after the move
  dispatch_async(dispatch_get_main_queue(), ^{ settle(request, nil, FeelWakes(), deadline, 1, pendingWork()); });
}

// ---- colours: the screen as it shows, in extended linear sRGB --------------------------------------------------

/// The window as it shows (`drawViewHierarchyInRect:afterScreenUpdates:`) drawn into an extended-range renderer, so
/// colours outside sRGB and above SDR white survive where the snapshot has them, as extended linear sRGB pixels, top
/// row first, `scale` pixels a point; saved as a PNG at `file` when given. NULL where the window does not draw. The
/// caller frees the pixels.
static float *snapshot(UIWindow *window, NSString *file, size_t *width, size_t *height, double *scale, NSString **spaceName) {
  UIGraphicsImageRendererFormat *format = [UIGraphicsImageRendererFormat formatForTraitCollection:window.traitCollection];
  format.preferredRange = UIGraphicsImageRendererFormatRangeExtended;
  __block BOOL drawn = NO;
  UIImage *shot = [[[UIGraphicsImageRenderer alloc] initWithBounds:window.bounds format:format] imageWithActions:^(UIGraphicsImageRendererContext *c) {
    drawn = [window drawViewHierarchyInRect:window.bounds afterScreenUpdates:NO];
  }];
  if (!drawn) return NULL;
  if ([file isKindOfClass:NSString.class]) [UIImagePNGRepresentation(shot) writeToFile:file atomically:YES];
  CGImageRef image = shot.CGImage;
  *width = CGImageGetWidth(image); *height = CGImageGetHeight(image); *scale = *width / window.bounds.size.width;
  CGColorSpaceRef space = CGImageGetColorSpace(image);
  NSString *name = space ? (__bridge_transfer NSString *)CGColorSpaceCopyName(space) : nil;
  *spaceName = name ?: @"unnamed";
  float *pixels = calloc(*width * *height * 4, sizeof(float));
  CGColorSpaceRef linear = CGColorSpaceCreateWithName(kCGColorSpaceExtendedLinearSRGB);
  CGContextRef context = CGBitmapContextCreate(pixels, *width, *height, 32, *width * 16, linear,
    (CGBitmapInfo)kCGImageAlphaPremultipliedLast | kCGBitmapFloatComponents | kCGBitmapByteOrder32Little);
  CGContextDrawImage(context, CGRectMake(0, 0, *width, *height), image);
  CGContextRelease(context);
  CGColorSpaceRelease(linear);
  return pixels;
}

/// The frontmost layer within `layer` (itself included) that is shown at `p`, in `layer`'s coordinates, and paints a
/// background there. A layer that paints none, such as an empty container over the content, is looked through.
static CALayer *paintingAt(CALayer *layer, CGPoint p) {
  if (layer.hidden || layer.opacity <= 0 || (layer.masksToBounds && !CGRectContainsPoint(layer.bounds, p))) return nil;
  for (CALayer *sub in layer.sublayers.reverseObjectEnumerator) {
    CALayer *found = paintingAt(sub, [sub convertPoint:p fromLayer:layer]);
    if (found) return found;
  }
  return visibleColor(layer.backgroundColor) && CGRectContainsPoint(layer.bounds, p) ? layer : nil;
}

/// The colour a layer paints at `point` (window points), from `paintingAt`, as `[space, headroom tag]` (the inventory's
/// `colorSpaces` and `colorTags` keys), or null
static id paintedAt(UIWindow *window, CGPoint point) {
  CALayer *l = paintingAt(window.layer, point);
  if (!l) return NSNull.null;
  CGColorSpaceRef space = CGColorGetColorSpace(l.backgroundColor);
  NSString *name = space ? (__bridge_transfer NSString *)CGColorSpaceCopyName(space) : nil;
  return @[name ?: @"unnamed", headroomKey(colorHeadroom(l.backgroundColor))];
}

/// `{"op":"capture", "rects":[[x,y,w,h]…], "file": path}` (window points): each rectangle's mean red, green and blue
/// over its middle half, in extended linear sRGB, from the window's snapshot, and the colour a layer paints at its
/// middle (`paintedAt`): `{"k":"capture", space, patches, painted}`.
/// `{"op":"inks", "rects":[…], "inks":[[r,g,b]…]}`: for each rectangle and ink, how many pixels are within 0.02 of the
/// ink with each channel clamped to [0, 1] (`near`), and how many are of its hue: their strongest channel the ink's,
/// at least 0.1 and twice each other channel (`hue`), which tells coloured text from black where a capture cannot
/// read the ink itself: `{"k":"inks", space, near: [[…]…], hue: [[…]…]}`. Either answers `{k, error}` where no window
/// shows or it does not draw.
static void capture(NSDictionary *request) {
  UIWindow *window = appWindow();
  BOOL inks = [request[@"op"] isEqual:@"inks"];
  NSString *kind = inks ? @"inks" : @"capture";
  size_t width, height; double scale; NSString *space;
  float *pixels = window ? snapshot(window, request[@"file"], &width, &height, &scale, &space) : NULL;
  if (!pixels) {
    FeelEmit(FeelJSON(@{@"k": kind, @"t": @(CACurrentMediaTime()), @"error": window ? @"the window did not draw" : @"no window shows"}));
    return;
  }
  float *(^at)(long, long) = ^float *(long px, long py) { return pixels + (py * width + px) * 4; };
  NSMutableArray *patches = [NSMutableArray array], *painted = [NSMutableArray array], *near = [NSMutableArray array], *hue = [NSMutableArray array];
  for (NSArray *r in request[@"rects"]) {
    if (!inks) [painted addObject:paintedAt(window, CGPointMake([r[0] doubleValue] + [r[2] doubleValue] / 2, [r[1] doubleValue] + [r[3] doubleValue] / 2))];
    double x = [r[0] doubleValue] * scale, y = [r[1] doubleValue] * scale, w = [r[2] doubleValue] * scale, h = [r[3] doubleValue] * scale;
    // A patch's middle half, clear of its edges' antialiasing; a text's whole rectangle
    double in = inks ? 0 : 0.25;
    double sum[3] = {0}, n = 0;
    NSMutableArray *nearRow = [NSMutableArray array], *hueRow = [NSMutableArray array];
    NSArray *want = inks ? request[@"inks"] : @[];
    long counts[2][8] = {{0}};
    for (long py = MAX(0, (long)(y + h * in)); py < MIN((long)height, (long)(y + h * (1 - in))); py++) {
      for (long px = MAX(0, (long)(x + w * in)); px < MIN((long)width, (long)(x + w * (1 - in))); px++) {
        float *p = at(px, py);
        for (int c = 0; c < 3; c++) sum[c] += p[c];
        n++;
        for (NSUInteger k = 0; k < MIN(want.count, 8); k++) {
          NSArray *ink = want[k];
          double off = 0;
          int strongest = 0;
          for (int c = 0; c < 3; c++) {
            off = MAX(off, fabs(p[c] - MIN(1.0, MAX(0.0, [ink[c] doubleValue]))));
            if ([ink[c] doubleValue] > [ink[strongest] doubleValue]) strongest = c;
          }
          if (off <= 0.02) counts[0][k]++;
          BOOL dominant = p[strongest] >= 0.1;
          for (int c = 0; c < 3; c++) if (c != strongest && p[strongest] < 2 * MAX(p[c], 0)) dominant = NO;
          if (dominant) counts[1][k]++;
        }
      }
    }
    for (NSUInteger k = 0; k < MIN(want.count, 8); k++) { [nearRow addObject:@(counts[0][k])]; [hueRow addObject:@(counts[1][k])]; }
    [patches addObject:@[@(rounded(n ? sum[0] / n : 0, 0.0001)), @(rounded(n ? sum[1] / n : 0, 0.0001)), @(rounded(n ? sum[2] / n : 0, 0.0001))]];
    [near addObject:nearRow]; [hue addObject:hueRow];
  }
  free(pixels);
  FeelEmit(FeelJSON(inks ? @{@"k": @"inks", @"t": @(CACurrentMediaTime()), @"space": space, @"near": near, @"hue": hue}
                         : @{@"k": @"capture", @"t": @(CACurrentMediaTime()), @"space": space, @"patches": patches, @"painted": painted}));
}

// ---- the phone census's definition ------------------------------------------------------------------------------

/// The counts of the census a development probe took on a phone (LLP 1144 D7, "Checking the instrument"), by its own
/// definition, which differs from an inventory's: every layer it walks, a hidden one counted but not entered; on screen,
/// a layer not hidden whose bounds in the window meet the window and whose own opacity is above 0.001, with no clip and
/// no ancestor's opacity applied; of those, the ones with contents and their bounds in pixels at their own scale, the
/// ones of each class, and the ones with each thing that can need a pass of its own, as the probe counted them; and the
/// plain layers (`CALayer` itself) and those with filters by the class of the view that owns them (`owners`). Of the
/// layers on screen it also counts those an inventory does not show: of no size (`sizeless`), with nothing left by a
/// clipping ancestor (`masksToBounds`; `clipped`), or under a transparent ancestor (`faded`).
typedef struct { NSInteger layers, hidden, onScreen, withContents, sizeless, clipped, faded; double contentsPixels; } FeelCensus;
static void censusWalk(CALayer *l, CALayer *root, CGRect screen, CGRect clip, float opacity, FeelCensus *c, NSMutableDictionary *classes, NSMutableDictionary *features, NSMutableDictionary *owners) {
  c->layers++;
  if (l.hidden) { c->hidden++; return; }
  CGRect r = [l convertRect:l.bounds toLayer:root];
  float shown = opacity * l.opacity;
  if (CGRectIntersectsRect(r, screen) && l.opacity > 0.001) {
    c->onScreen++;
    bump(classes, NSStringFromClass(l.class));
    NSString *owner = l.delegate ? NSStringFromClass([(id)l.delegate class]) : @"-";
    if (l.class == CALayer.class) bump(owners[@"plain"], owner);
    if (l.filters.count) bump(owners[@"filtered"], owner);
    if ([NSStringFromClass(l.class) containsString:@"Backdrop"]) bump(features, @"backdrops");
    if (l.mask) bump(features, @"masks");
    if (l.shadowOpacity > 0) { bump(features, @"shadows"); if (!l.shadowPath) bump(features, @"shadowsWithoutPath"); }
    if (l.cornerRadius > 0 && l.masksToBounds && l.sublayers.count) bump(features, @"roundedClips");
    if (l.filters.count) bump(features, @"filters");
    if (l.backgroundFilters.count) bump(features, @"backgroundFilters");
    if (l.compositingFilter) bump(features, @"compositingFilters");
    if (l.opacity < 1 && l.allowsGroupOpacity && l.sublayers.count) bump(features, @"groupOpacity");
    if (l.shouldRasterize) bump(features, @"rasterized");
    if (![l.contentsFormat isEqualToString:kCAContentsFormatRGBA8Uint]) bump(features, @"deepFormats");
    if (@available(iOS 26.0, *)) {
      if (![l.preferredDynamicRange isEqualToString:CADynamicRangeStandard] && ![l.preferredDynamicRange isEqualToString:CADynamicRangeAutomatic]) bump(features, @"hdrRanges");
    }
    if (l.contents) { c->withContents++; c->contentsPixels += l.bounds.size.width * l.bounds.size.height * l.contentsScale * l.contentsScale; }
    if (r.size.width <= 0 || r.size.height <= 0) c->sizeless++;
    else if (CGRectIsEmpty(CGRectIntersection(r, clip))) c->clipped++;
    else if (shown <= 0) c->faded++;
  }
  CGRect inner = l.masksToBounds ? CGRectIntersection(clip, r) : clip;
  for (CALayer *k in l.sublayers) censusWalk(k, root, screen, inner, shown, c, classes, features, owners);
}

/// `{"op":"census"}`: the window by the census's definition: `{"k":"census", layers, hidden, onScreen, withContents,
/// contentsPixels, classes, features, owners, sizeless, clipped, faded}`, or `{k, error}` where no window shows
static void census(void) {
  UIWindow *window = appWindow();
  if (!window) { FeelEmit(FeelJSON(@{@"k": @"census", @"t": @(CACurrentMediaTime()), @"error": @"no window shows"})); return; }
  FeelCensus c = {0};
  NSMutableDictionary *classes = [NSMutableDictionary dictionary], *features = [NSMutableDictionary dictionary];
  NSMutableDictionary *owners = [@{@"plain": [NSMutableDictionary dictionary], @"filtered": [NSMutableDictionary dictionary]} mutableCopy];
  censusWalk(window.layer, window.layer, window.bounds, window.bounds, 1, &c, classes, features, owners);
  FeelEmit(FeelJSON(@{@"k": @"census", @"t": @(CACurrentMediaTime()), @"layers": @(c.layers), @"hidden": @(c.hidden),
                      @"onScreen": @(c.onScreen), @"withContents": @(c.withContents), @"contentsPixels": @(round(c.contentsPixels)),
                      @"classes": classes, @"features": features, @"owners": owners, @"sizeless": @(c.sizeless), @"clipped": @(c.clipped),
                      @"faded": @(c.faded)}));
}

// ---- over a marked gesture: the moving walk and churn ----------------------------------------------------------
static NSString *gMode;
static UIUpdateLink *gLink API_AVAILABLE(ios(18.0));
static NSInteger gUpdates, gPhaseCallbacks;
static double gLastModelTime;
static __weak UIScrollView *gFollowed;  // the scroller a mark follows: the largest that scrolls when it began

static os_unfair_lock gChurnLock = OS_UNFAIR_LOCK_INIT;
static _Atomic BOOL gChurning;
static NSInteger gSets, gUnknown;
static NSMutableDictionary<NSString *, NSNumber *> *gUnknownKinds;  // the unsized sources by class
static double gSurfaceBytes;
static NSMutableDictionary<NSValue *, NSNumber *> *gChurnSources;  // a source's address → its largest footprint (images) or 0
// The mark's pictures and surfaces, held until it ends so that a freed source's address, reused, is not taken for one
// already seen. A layer's own drawing store is not held: Core Animation redraws a store in place only while nothing
// else holds it.
static NSMutableArray *gHeld;

/// Count one update's phase callback; the first of an update numbers it and writes the followed scroller's motion,
/// `{"k":"m", t, u, y, tr, dr, de}` (its offset and whether it is tracking, dragging or decelerating), which qualifies
/// a fling. In a moving run, read the tree too.
static void phase(UIUpdateInfo *info, NSString *name) API_AVAILABLE(ios(18.0));
static void phase(UIUpdateInfo *info, NSString *name) {
  gPhaseCallbacks++;
  if (info.modelTime != gLastModelTime) {
    gUpdates++; gLastModelTime = info.modelTime;
    UIScrollView *s = gFollowed;
    if (s) FeelEmit([NSString stringWithFormat:@"{\"k\":\"m\",\"t\":%.6f,\"u\":%ld,\"y\":%.3f,\"tr\":%d,\"dr\":%d,\"de\":%d}",
                     CACurrentMediaTime(), (long)gUpdates, s.contentOffset.y, s.isTracking, s.isDragging, s.isDecelerating]);
  }
  if (![gMode isEqualToString:@"moving"]) return;
  UIWindow *window = appWindow();
  if (!window) return;
  double t0 = CACurrentMediaTime();
  NSMutableDictionary *inv = inventory(window, NO);
  inv[@"k"] = @"inventory"; inv[@"why"] = @"moving"; inv[@"phase"] = name; inv[@"update"] = @(gUpdates);
  inv[@"t"] = @(t0); inv[@"modelTime"] = @(info.modelTime); inv[@"ms"] = @(rounded((CACurrentMediaTime() - t0) * 1000, 0.001));
  FeelEmit(FeelJSON(inv));
}

/// A mark began or ended. `{"k":"mark", on}` says the recorder took it; the lines of what it marks follow.
static void mark(BOOL on) {
  if ([gMode isEqualToString:@"rest"]) return;
  FeelEmit(FeelJSON(@{@"k": @"mark", @"t": @(CACurrentMediaTime()), @"on": @(on)}));
  if (@available(iOS 18.0, *)) {
    if (on && !gLink) {
      UIWindow *window = appWindow();
      if (!window) return;
      gUpdates = 0; gPhaseCallbacks = 0; gLastModelTime = 0;
      gFollowed = scrollerAt(window, nil);
      // Passive: it asks for no update and no frame rate, so the app schedules what it would without it
      gLink = [UIUpdateLink updateLinkForView:window];
      [gLink addActionToPhase:UIUpdateActionPhase.afterCATransactionCommit handler:^(UIUpdateLink *l, UIUpdateInfo *i) { phase(i, @"commit"); }];
      [gLink addActionToPhase:UIUpdateActionPhase.afterLowLatencyCATransactionCommit handler:^(UIUpdateLink *l, UIUpdateInfo *i) { phase(i, @"lowLatencyCommit"); }];
      gLink.enabled = YES;
    } else if (!on && gLink) {
      gLink.enabled = NO;
      gLink = nil;
    }
  }
  if ([gMode isEqualToString:@"churn"]) {
    if (on) {
      os_unfair_lock_lock(&gChurnLock);
      gSets = 0; gUnknown = 0; gSurfaceBytes = 0;
      gChurnSources = [NSMutableDictionary dictionary]; gHeld = [NSMutableArray array]; gUnknownKinds = [NSMutableDictionary dictionary];
      os_unfair_lock_unlock(&gChurnLock);
      atomic_store(&gChurning, YES);
      return;
    }
    atomic_store(&gChurning, NO);
    os_unfair_lock_lock(&gChurnLock);
    double images = 0;
    for (NSNumber *b in gChurnSources.allValues) images += b.doubleValue;
    NSDictionary *line = @{@"k": @"churn", @"t": @(CACurrentMediaTime()), @"sets": @(gSets), @"sources": @(gChurnSources.count),
      @"bytes": @{@"surfaces": @(gSurfaceBytes), @"imageEstimate": @(images)}, @"unknown": @(gUnknown), @"unknownKinds": gUnknownKinds,
      @"updates": @(gUpdates), @"phaseCallbacks": @(gPhaseCallbacks)};
    gChurnSources = nil; gHeld = nil;
    os_unfair_lock_unlock(&gChurnLock);
    FeelEmit(FeelJSON(line));
  } else if (!on) {
    FeelEmit(FeelJSON(@{@"k": @"moved", @"t": @(CACurrentMediaTime()), @"updates": @(gUpdates), @"phaseCallbacks": @(gPhaseCallbacks)}));
  }
}

static IMP gSetContents;
/// -[CALayer setContents:] while a churn mark runs: each set, its source the first time the mark sees it, and the
/// source's decoded bytes. On any thread a layer is set on, so under a lock.
static void feelSetContents(CALayer *self, SEL _cmd, id contents) {
  if (atomic_load_explicit(&gChurning, memory_order_relaxed)) {
    os_unfair_lock_lock(&gChurnLock);
    if (gChurnSources) {
      gSets++;
      if (contents) {
        CFTypeRef ref = (__bridge CFTypeRef)contents;
        if (CFGetTypeID(ref) == CGImageGetTypeID()) {
          CGImageRef image = (CGImageRef)ref;
          CGDataProviderRef provider = CGImageGetDataProvider(image);
          id held = provider ? (__bridge id)provider : contents;
          NSValue *key = [NSValue valueWithPointer:(__bridge const void *)held];
          double footprint = (double)CGImageGetBytesPerRow(image) * CGImageGetHeight(image);
          NSNumber *seen = gChurnSources[key];
          if (!seen) [gHeld addObject:held];
          if (!seen || seen.doubleValue < footprint) gChurnSources[key] = @(footprint);
        } else if (CFGetTypeID(ref) == IOSurfaceGetTypeID()) {
          NSValue *key = [NSValue valueWithPointer:ref];
          if (!gChurnSources[key]) {
            gChurnSources[key] = @0;
            [gHeld addObject:contents];
            gSurfaceBytes += IOSurfaceGetAllocSize((IOSurfaceRef)ref);
          }
        } else {
          NSValue *key = [NSValue valueWithPointer:ref];
          if (!gChurnSources[key]) { gChurnSources[key] = @0; gUnknown++; bump(gUnknownKinds, kindOf(contents)); }
        }
      }
    }
    os_unfair_lock_unlock(&gChurnLock);
  }
  ((void (*)(id, SEL, id))gSetContents)(self, _cmd, contents);
}

// ---- entry points from feel.m ----------------------------------------------------------------------------------
BOOL FeelRenderStart(NSString *mode) {
  if (![@[@"rest", @"moving", @"churn"] containsObject:mode]) return NO;
  gMode = mode;
  gBackdropClass = NSClassFromString(@"CABackdropLayer");
  gPortalClass = NSClassFromString(@"CAPortalLayer");
  gExactInk = NSClassFromString(@"ExactKit.InkLayer");
  gExactCoverage = NSClassFromString(@"ExactKit.CoverageImageView");
  Class pending = NSClassFromString(@"FeelPendingWork");
  gPendingClass = [pending respondsToSelector:@selector(pending)] ? pending : nil;
  if ([mode isEqualToString:@"churn"]) {
    Method m = class_getInstanceMethod(CALayer.class, @selector(setContents:));
    gSetContents = method_setImplementation(m, (IMP)feelSetContents);
  }
  return YES;
}

void FeelRenderRequest(NSString *text) {
  NSDictionary *request = [NSJSONSerialization JSONObjectWithData:[text dataUsingEncoding:NSUTF8StringEncoding] options:0 error:nil];
  if (![request isKindOfClass:NSDictionary.class]) { FeelEmit(FeelJSON(@{@"k": @"refused", @"request": text ?: @""})); return; }
  if ([request[@"op"] isEqual:@"idle"]) idle(FeelWakes(), 0, CACurrentMediaTime() + 5, 1);
  else if ([request[@"op"] isEqual:@"capture"] || [request[@"op"] isEqual:@"inks"]) capture(request);
  else if ([request[@"op"] isEqual:@"census"]) census();
  else rest(request);
}

void FeelRenderMark(BOOL on) { mark(on); }
