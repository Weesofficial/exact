package android.view;

import android.content.Context;

public class ViewConfiguration {
    private final int touchSlop;
    private ViewConfiguration(int touchSlop) { this.touchSlop = touchSlop; }
    public static ViewConfiguration get(Context context) { return new ViewConfiguration(16); }
    public static int getLongPressTimeout() { return 500; }
    public static int getDoubleTapTimeout() { return 300; }
    public int getScaledDoubleTapSlop() { return 100; }
    public static int getTapTimeout() { return 100; }
    public int getScaledMinimumFlingVelocity() { return 50; }
    public int getScaledMaximumFlingVelocity() { return 8000; }
    public int getScaledTouchSlop() { return touchSlop; }
    public float getScaledHorizontalScrollFactor() { return 1; }
    public float getScaledVerticalScrollFactor() { return 1; }
}
