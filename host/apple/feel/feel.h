// What the scroll-feel recorder's two sources share: feel.m records and owns the trace, render.m takes render
// inventories (LLP 1144 D6).
#import <UIKit/UIKit.h>

/// A line of the trace, written in order
void FeelEmit(NSString *line);
NSString *FeelJSON(id obj);
/// The main run loop's wakes so far
uint64_t FeelWakes(void);
/// The app's shown windows, in its foreground scenes
NSArray<UIWindow *> *FeelWindows(void);

/// FEEL_RENDER's mode (`rest`, `moving` or `churn`) begun at launch; NO for any other
BOOL FeelRenderStart(NSString *mode);
/// A request the driver wrote to `$FEEL_OUT.render`, on the main queue
void FeelRenderRequest(NSString *text);
/// The driver's mark (`$FEEL_OUT.mark`) began or ended, on the main queue
void FeelRenderMark(BOOL on);
