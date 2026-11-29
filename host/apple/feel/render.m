// Render inventories for the scroll-feel recorder (feel.m; LLP 1144 D6): what an app hands Core Animation, read from
// its model layer tree. The render tree built from it is private, so an inventory says what the render server was
// given, not what it did. It runs only under `FEEL_RENDER`, which also keeps feel.m's display link, stack sampler
// and blank check off, so the recorder drives no update of its own:
//   FEEL_RENDER=rest    a request in `$FEEL_OUT.render` (JSON) moves a scroller and reads the tree once it settles
//   FEEL_RENDER=moving  while `$FEEL_OUT.mark` exists, a passive UIUpdateLink reads it after each update's commit
//   FEEL_RENDER=churn   while `$FEEL_OUT.mark` exists, a hook on -[CALayer setContents:] counts what is set
// Lines it writes (README.md, "Render inventories", says what each count means):
//   {"k":"inventory", why, …counts}   an inventory: `rest` (with its offset and whether it settled) or `moving`
//   {"k":"moved", t, updates, phaseCallbacks}   a moving mark's end
//   {"k":"churn", t, sets, sources, bytes, unknown, unknownKinds, updates, phaseCallbacks}   a churn mark's end
#import <UIKit/UIKit.h>
#import <QuartzCore/QuartzCore.h>
#import <IOSurface/IOSurfaceRef.h>
#import <objc/runtime.h>
#include <dlfcn.h>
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
           @"space", @"headroom", @"footprint", @"source", @"sourceScale"];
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
  NSInteger visited, mounted, layers, animating;
  double bounds;
  NSInteger kinds[kKindCount];
  NSInteger features[kFeatureCount];
  double featurePixels[kFeatureCount];
  NSInteger backdrops, portals;
  double backdropPixels, portalPixels;
  NSMutableArray *images, *surfaces;
  NSMutableDictionary<NSValue *, NSNumber *> *sources;  // a source's address → its ordinal
  NSMutableDictionary<NSNumber *, NSNumber *> *imageBytes;  // an image source's ordinal → its largest decoded footprint
  NSMutableDictionary *drawn, *unknownKinds, *preferred, *toneMap, *contentsHeadroom, *contentsTags, *colorTags;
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
    [w->images addObject:@[@(rounded(rect.origin.x, 0.1)), @(rounded(rect.origin.y, 0.1)), @(rounded(rect.size.width, 0.1)),
      @(rounded(rect.size.height, 0.1)), @(width), @(height), @(CGImageGetBitsPerComponent(image)), @(CGImageGetBitsPerPixel(image)),
      @(perRow), spaceName, @(rounded(headroom, 0.01)), @(footprint), @(source), @(rounded(sourceScale, 0.01))]];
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

/// The headroom tags of the colours `layer` paints, kept apart from its contents'
static void recordColors(FeelWalk *w, CALayer *layer) {
  NSMutableArray *colors = [NSMutableArray array];
  if (layer.backgroundColor) [colors addObject:(__bridge id)layer.backgroundColor];
  if (layer.borderWidth > 0 && layer.borderColor) [colors addObject:(__bridge id)layer.borderColor];
  if (layer.shadowOpacity > 0 && layer.shadowColor) [colors addObject:(__bridge id)layer.shadowColor];
  if ([layer isKindOfClass:CAGradientLayer.class]) [colors addObjectsFromArray:((CAGradientLayer *)layer).colors ?: @[]];
  for (id c in colors) bump(w->colorTags, headroomKey(colorHeadroom((__bridge CGColorRef)c)));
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
  CALayer *read = layer.animationKeys.count && layer.presentationLayer ? layer.presentationLayer : layer;
  if (read != layer) w->animating++;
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

/// The inventory of `window`: its structural fields only, so two of the same tree are equal
static NSMutableDictionary *inventory(UIWindow *window) {
  FeelWalk *w = [FeelWalk new];
  w->root = window.layer;
  w->scale = window.traitCollection.displayScale;
  w->viewport = window.bounds;
  w->images = [NSMutableArray array]; w->surfaces = [NSMutableArray array];
  w->sources = [NSMutableDictionary dictionary]; w->imageBytes = [NSMutableDictionary dictionary];
  w->drawn = [NSMutableDictionary dictionary]; w->unknownKinds = [NSMutableDictionary dictionary]; w->preferred = [NSMutableDictionary dictionary];
  w->toneMap = [NSMutableDictionary dictionary]; w->contentsHeadroom = [NSMutableDictionary dictionary];
  w->contentsTags = [NSMutableDictionary dictionary]; w->colorTags = [NSMutableDictionary dictionary];
  walk(w, window.layer, window.bounds, 1, NO, NO);
  NSMutableDictionary *kinds = [NSMutableDictionary dictionary], *features = [NSMutableDictionary dictionary];
  for (int k = 0; k < kKindCount; k++) kinds[kKinds[k]] = @(w->kinds[k]);
  for (int f = 0; f < kFeatureCount; f++) features[kFeatures[f]] = tally(w->features[f], w->featurePixels[f]);
  double imageBytes = 0;
  for (NSNumber *b in w->imageBytes.allValues) imageBytes += b.doubleValue;
  double viewportPixels = w->viewport.size.width * w->viewport.size.height * w->scale * w->scale;
  return [@{
    @"visited": @(w->visited), @"mounted": @(w->mounted), @"layers": @(w->layers), @"animating": @(w->animating),
    @"bounds": @(round(w->bounds)), @"boundsPerViewport": @(viewportPixels > 0 ? rounded(w->bounds / viewportPixels, 0.001) : 0),
    @"kinds": kinds, @"features": features,
    @"private": @{@"backdrop": gBackdropClass ? tally(w->backdrops, w->backdropPixels) : @"unavailable",
                  @"portal": gPortalClass ? tally(w->portals, w->portalPixels) : @"unavailable"},
    @"storage": @{@"images": w->images, @"imageColumns": imageColumns(), @"surfaces": w->surfaces,
                  @"surfaceColumns": @[@"pixelsWide", @"pixelsHigh", @"format", @"allocSize", @"source"],
                  @"drawn": w->drawn, @"bytes": @{@"surfaces": @(w->surfaceBytes), @"imageEstimate": @(imageBytes)},
                  @"unknown": @(w->unknown), @"unknownKinds": w->unknownKinds, @"sources": @(w->sources.count)},
    @"range": @{@"preferredDynamicRange": w->preferred, @"toneMapMode": w->toneMap, @"contentsHeadroom": w->contentsHeadroom,
                @"contentsTags": w->contentsTags, @"colorTags": w->colorTags},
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
static int (*gPending)(void);  // `FeelPendingWork`, which an app exports to report its text rasters, loads and decodes

/// Read the tree every 100 ms until two reads in a row are equal with the main run loop woken only by the second
/// read and no work pending that the app reports, or `deadline` passes
static void settle(NSDictionary *request, NSDictionary *previous, uint64_t wakes, double deadline, NSInteger tries) {
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC), dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
    dispatch_async(dispatch_get_main_queue(), ^{
      BOOL idle = FeelWakes() - wakes == 1;
      int pending = gPending ? gPending() : -1;
      UIWindow *window = appWindow();
      double t0 = CACurrentMediaTime();
      NSMutableDictionary *inv = window ? inventory(window) : [NSMutableDictionary dictionary];
      double ms = (CACurrentMediaTime() - t0) * 1000;
      uint64_t now = FeelWakes();
      BOOL same = previous && [previous isEqualToDictionary:inv];
      if ((same && idle && pending <= 0) || CACurrentMediaTime() > deadline) {
        UIScrollView *s = window ? scrollerAt(window, request[@"at"]) : nil;
        inv[@"k"] = @"inventory"; inv[@"why"] = @"rest"; inv[@"t"] = @(t0); inv[@"ms"] = @(rounded(ms, 0.001));
        inv[@"settled"] = @(same && idle && pending <= 0); inv[@"tries"] = @(tries);
        inv[@"pending"] = gPending ? @(pending) : @"unreported";
        inv[@"label"] = request[@"label"] ?: @"";
        if (s) inv[@"scroller"] = @{@"offset": @[@(s.contentOffset.x), @(s.contentOffset.y)],
          @"contentSize": @[@(s.contentSize.width), @(s.contentSize.height)], @"size": @[@(s.bounds.size.width), @(s.bounds.size.height)],
          @"inset": @[@(s.adjustedContentInset.top), @(s.adjustedContentInset.left), @(s.adjustedContentInset.bottom), @(s.adjustedContentInset.right)]};
        FeelEmit(FeelJSON(inv));
        return;
      }
      settle(request, inv, now, deadline, tries + 1);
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
  settle(request, nil, FeelWakes(), CACurrentMediaTime() + 5, 1);
}

// ---- over a marked gesture: the moving walk and churn ----------------------------------------------------------
static NSString *gMode;
static UIUpdateLink *gLink API_AVAILABLE(ios(18.0));
static NSInteger gUpdates, gPhaseCallbacks;
static double gLastModelTime;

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

/// Count one update's phase callback, the first of an update numbering it, and in a moving run read the tree
static void phase(UIUpdateInfo *info, NSString *name) API_AVAILABLE(ios(18.0));
static void phase(UIUpdateInfo *info, NSString *name) {
  gPhaseCallbacks++;
  if (info.modelTime != gLastModelTime) { gUpdates++; gLastModelTime = info.modelTime; }
  if (![gMode isEqualToString:@"moving"]) return;
  UIWindow *window = appWindow();
  if (!window) return;
  double t0 = CACurrentMediaTime();
  NSMutableDictionary *inv = inventory(window);
  inv[@"k"] = @"inventory"; inv[@"why"] = @"moving"; inv[@"phase"] = name; inv[@"update"] = @(gUpdates);
  inv[@"t"] = @(t0); inv[@"modelTime"] = @(info.modelTime); inv[@"ms"] = @(rounded((CACurrentMediaTime() - t0) * 1000, 0.001));
  FeelEmit(FeelJSON(inv));
}

static void mark(BOOL on) {
  if ([gMode isEqualToString:@"rest"]) return;
  if (@available(iOS 18.0, *)) {
    if (on && !gLink) {
      UIWindow *window = appWindow();
      if (!window) return;
      gUpdates = 0; gPhaseCallbacks = 0; gLastModelTime = 0;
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
  gPending = (int (*)(void))dlsym(RTLD_DEFAULT, "FeelPendingWork");
  if ([mode isEqualToString:@"churn"]) {
    Method m = class_getInstanceMethod(CALayer.class, @selector(setContents:));
    gSetContents = method_setImplementation(m, (IMP)feelSetContents);
  }
  return YES;
}

void FeelRenderRequest(NSString *text) {
  NSDictionary *request = [NSJSONSerialization JSONObjectWithData:[text dataUsingEncoding:NSUTF8StringEncoding] options:0 error:nil];
  if (![request isKindOfClass:NSDictionary.class]) { FeelEmit(FeelJSON(@{@"k": @"refused", @"request": text ?: @""})); return; }
  rest(request);
}

void FeelRenderMark(BOOL on) { mark(on); }
