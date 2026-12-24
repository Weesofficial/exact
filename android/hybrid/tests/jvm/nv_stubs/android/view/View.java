package android.view;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Matrix;
import android.graphics.Rect;
import android.os.Bundle;
import android.view.accessibility.AccessibilityEvent;
import android.view.accessibility.AccessibilityNodeInfo;
import android.view.accessibility.AccessibilityNodeProvider;
import java.util.ArrayList;

public class View {
    public static final int VISIBLE = 0;
    public static final int INVISIBLE = 4;
    public static final int GONE = 8;
    public static final int NO_ID = -1;
    public static final int IMPORTANT_FOR_ACCESSIBILITY_AUTO = 0;
    public static final int IMPORTANT_FOR_ACCESSIBILITY_YES = 1;
    public static final int IMPORTANT_FOR_ACCESSIBILITY_NO = 2;
    public static final int IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS = 4;
    public static final int ACCESSIBILITY_LIVE_REGION_NONE = 0;
    public static final int ACCESSIBILITY_LIVE_REGION_POLITE = 1;
    public static final int ACCESSIBILITY_LIVE_REGION_ASSERTIVE = 2;

    public interface OnClickListener {
        void onClick(View v);
    }

    public interface OnGenericMotionListener {
        boolean onGenericMotion(View v, MotionEvent event);
    }

    public static class AccessibilityDelegate {
        public void sendAccessibilityEvent(View host, int eventType) {}
        public void sendAccessibilityEventUnchecked(View host, AccessibilityEvent event) {}
        public boolean dispatchPopulateAccessibilityEvent(View host, AccessibilityEvent event) { return false; }
        public void onPopulateAccessibilityEvent(View host, AccessibilityEvent event) {}
        public void onInitializeAccessibilityEvent(View host, AccessibilityEvent event) {}
        public void onInitializeAccessibilityNodeInfo(View host, AccessibilityNodeInfo info) {
            host.onInitializeAccessibilityNodeInfo(info);
        }
        public boolean onRequestSendAccessibilityEvent(ViewGroup host, View child, AccessibilityEvent event) { return true; }
        public AccessibilityNodeProvider getAccessibilityNodeProvider(View host) { return null; }
        public boolean performAccessibilityAction(View host, int action, Bundle args) {
            return host.performAccessibilityActionInternal(action, args);
        }
        public void addExtraDataToAccessibilityNodeInfo(View host, AccessibilityNodeInfo info, String extraDataKey, Bundle arguments) {}
    }

    private final Context context;
    private Object tag;
    private ViewParent parent;
    private ViewGroup.LayoutParams layoutParams;
    private int width;
    private int height;
    private int left;
    private int top;
    private final Matrix matrix = new Matrix();
    private int visibility = VISIBLE;
    private boolean enabled = true;
    private boolean clickable = false;
    private float alpha = 1f;
    private float scaleX = 1f;
    private float scaleY = 1f;
    private float rotation = 0f;
    private float z = 0f;
    private Rect clipBounds;
    private boolean clipToOutline;
    private ViewOutlineProvider outlineProvider = ViewOutlineProvider.BACKGROUND;
    private CharSequence contentDescription;
    private AccessibilityDelegate accessibilityDelegate;
    private int importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_AUTO;
    private OnGenericMotionListener genericMotionListener;
    private final ViewTreeObserver viewTreeObserver = new ViewTreeObserver();
    private final int[] screenLoc = new int[2];
    private boolean attachedToWindow = true;
    private int windowVisibility = VISIBLE;
    public int invalidateCount = 0;
    public int clearFocusCount = 0;

    public View(Context context) { this.context = context; }

    public Object getTag() { return tag; }
    public void setTag(Object value) { tag = value; }
    public Context getContext() { return context; }
    public android.content.res.Resources getResources() { return context != null ? context.getResources() : null; }
    public ViewParent getParent() { return parent; }
    public WindowInsetsController getWindowInsetsController() { return null; }
    public android.graphics.drawable.Drawable getBackground() { return null; }
    void setParentInternal(ViewParent p) { this.parent = p; }
    public ViewGroup.LayoutParams getLayoutParams() { return layoutParams; }
    public void setLayoutParams(ViewGroup.LayoutParams lp) {
        this.layoutParams = lp;
        if (lp != null && lp.width > 0 && lp.height > 0) {
            setSizeForTest(lp.width, lp.height);
        }
    }
    public int getLayoutDirection() { return 0; }
    public int getWidth() { return width; }
    public int getHeight() { return height; }
    public void setPositionForTest(int x, int y) {
        left = x;
        top = y;
    }
    public float getX() { return left; }
    public float getY() { return top; }
    public long getDrawingTime() { return 0; }
    public int getLeft() { return left; }
    public int getTop() { return top; }
    public Matrix getMatrix() { return matrix; }
    public boolean onFilterTouchEventForSecurity(MotionEvent ev) { return true; }
    public void setSizeForTest(int w, int h) {
        int ow = this.width;
        int oh = this.height;
        this.width = w;
        this.height = h;
        if (ow != w || oh != h) onSizeChanged(w, h, ow, oh);
    }
    protected void onSizeChanged(int w, int h, int oldw, int oldh) {}
    public int getVisibility() { return visibility; }
    public void setVisibility(int v) { visibility = v; }
    public boolean isEnabled() { return enabled; }
    public void setEnabled(boolean e) { enabled = e; }
    public boolean isClickable() { return clickable; }
    public void setClickable(boolean c) { clickable = c; }
    public boolean isFocusable() { return false; }
    public void setFocusable(boolean f) {}
    public float getAlpha() { return alpha; }
    public void setAlpha(float a) { alpha = a; }
    public float getScaleX() { return scaleX; }
    public void setScaleX(float s) { scaleX = s; }
    public float getScaleY() { return scaleY; }
    public void setScaleY(float s) { scaleY = s; }
    public float getRotation() { return rotation; }
    public void setRotation(float r) { rotation = r; }
    public float getZ() { return z; }
    public void setZ(float z) { this.z = z; }
    public Rect getClipBounds() { return clipBounds; }
    public void setClipBounds(Rect r) { clipBounds = r; }
    public boolean getClipToOutline() { return clipToOutline; }
    public void setClipToOutline(boolean c) { clipToOutline = c; }
    public ViewOutlineProvider getOutlineProvider() { return outlineProvider; }
    public void setOutlineProvider(ViewOutlineProvider p) { outlineProvider = p; }
    public CharSequence getContentDescription() { return contentDescription; }
    public void setContentDescription(CharSequence s) { contentDescription = s; }
    public AccessibilityDelegate getAccessibilityDelegate() { return accessibilityDelegate; }
    public void setAccessibilityDelegate(AccessibilityDelegate d) { accessibilityDelegate = d; }
    public int getImportantForAccessibility() { return importantForAccessibility; }
    public void setImportantForAccessibility(int mode) { importantForAccessibility = mode; }
    public void setOnGenericMotionListener(OnGenericMotionListener l) { genericMotionListener = l; }
    public OnGenericMotionListener getOnGenericMotionListenerForTest() { return genericMotionListener; }
    public ViewTreeObserver getViewTreeObserver() { return viewTreeObserver; }
    public void getLocationOnScreen(int[] out) {
        out[0] = screenLoc[0];
        out[1] = screenLoc[1];
    }

    public void setScreenLocForTest(int x, int y) {
        screenLoc[0] = x;
        screenLoc[1] = y;
    }
    public Runnable frameForTest;
    public void setWillNotDraw(boolean value) {}
    public void setPivotX(float value) {}
    public void setPivotY(float value) {}
    public void layout(int l, int t, int r, int b) {
        setPositionForTest(l, t);
        setSizeForTest(r - l, b - t);
    }
    public void setFocusableInTouchMode(boolean value) {}
    public void postInvalidateOnAnimation() { invalidate(); }
    public boolean hardwareForTest = true;
    public boolean isHardwareAccelerated() { return hardwareForTest; }
    public void postOnAnimation(Runnable task) { frameForTest = task; }
    public void invalidate() { invalidateCount++; }
    public void requestLayout() {}
    public void clearFocus() { clearFocusCount++; }
    public boolean post(Runnable r) {
        if (r != null) r.run();
        return true;
    }
    public boolean postDelayed(Runnable r, long delay) { return true; }
    public boolean removeCallbacks(Runnable r) {
        if (frameForTest == r) frameForTest = null;
        return true;
    }
    public boolean isAttachedToWindow() { return attachedToWindow; }
    public void setAttachedToWindowForTest(boolean a) { attachedToWindow = a; }
    public boolean isShown() { return visibility == VISIBLE; }
    public int getWindowVisibility() { return windowVisibility; }
    public void sendAccessibilityEvent(int eventType) {}
    public void announceForAccessibility(CharSequence text) {}
    public void draw(Canvas canvas) { onDraw(canvas); }
    protected void onDraw(Canvas canvas) {}
    public void detachForTest() { onDetachedFromWindow(); }
    protected void onDetachedFromWindow() {}
    public interface OnTouchListener {
        boolean onTouch(View view, MotionEvent event);
    }
    private OnTouchListener touchListener;
    public void setOnTouchListener(OnTouchListener listener) { touchListener = listener; }
    public boolean dispatchTouchEvent(MotionEvent ev) {
        return (touchListener != null && touchListener.onTouch(this, ev)) || onTouchEvent(ev);
    }
    public boolean onTouchEvent(MotionEvent ev) { return false; }
    public boolean dispatchHoverEvent(MotionEvent ev) { return false; }
    public boolean dispatchGenericMotionEvent(MotionEvent ev) {
        int a = ev.getActionMasked();
        if (a == MotionEvent.ACTION_HOVER_ENTER || a == MotionEvent.ACTION_HOVER_MOVE || a == MotionEvent.ACTION_HOVER_EXIT) {
            if (dispatchHoverEvent(ev)) return true;
        }
        if (genericMotionListener != null && enabled && genericMotionListener.onGenericMotion(this, ev)) return true;
        return false;
    }
    public boolean dispatchKeyEvent(KeyEvent ev) { return false; }
    public AccessibilityNodeProvider getAccessibilityNodeProvider() {
        return accessibilityDelegate != null ? accessibilityDelegate.getAccessibilityNodeProvider(this) : null;
    }
    public AccessibilityNodeInfo createAccessibilityNodeInfo() {
        AccessibilityNodeInfo info = AccessibilityNodeInfo.obtain(this);
        if (accessibilityDelegate != null) {
            accessibilityDelegate.onInitializeAccessibilityNodeInfo(this, info);
        } else {
            onInitializeAccessibilityNodeInfo(info);
        }
        return info;
    }
    public void onInitializeAccessibilityNodeInfo(AccessibilityNodeInfo info) {
        info.setEnabled(enabled);
        info.setClickable(clickable);
        if (clickable) info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_CLICK);
        if (contentDescription != null) info.setContentDescription(contentDescription);
    }
    public boolean performAccessibilityAction(int action, Bundle args) {
        if (accessibilityDelegate != null) {
            return accessibilityDelegate.performAccessibilityAction(this, action, args);
        }
        return performAccessibilityActionInternal(action, args);
    }
    protected boolean performAccessibilityActionInternal(int action, Bundle args) {
        if (action == AccessibilityNodeInfo.ACTION_CLICK && clickable && enabled) {
            return true;
        }
        return false;
    }
    public void addChildrenForAccessibility(ArrayList<View> outChildren) {}
}
