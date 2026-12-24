package android.view;

public final class MotionEvent {
    public static final int ACTION_DOWN = 0;
    public static final int ACTION_UP = 1;
    public static final int ACTION_MOVE = 2;
    public static final int ACTION_CANCEL = 3;
    public static final int ACTION_POINTER_DOWN = 5;
    public static final int ACTION_POINTER_UP = 6;
    public static final int ACTION_HOVER_MOVE = 7;
    public static final int ACTION_SCROLL = 8;
    public static final int ACTION_HOVER_ENTER = 9;
    public static final int ACTION_HOVER_EXIT = 10;

    public static final int FLAG_CANCELED = 0x20;

    private long downTime;
    private long eventTime;
    private int action;
    private int flags;
    private int pointerId;
    private int secondId = -1;
    private float secondRawX;
    private float secondRawY;
    private MotionEvent original;
    public int liveCopies;
    private float x;
    private float y;
    private float rawX;
    private float rawY;
    private int source = InputDevice.SOURCE_TOUCHSCREEN;
    public boolean recycled = false;
    public float wheelForTest;

    private MotionEvent(long downTime, long eventTime, int action, float x, float y, float rawX, float rawY, int source) {
        this.downTime = downTime;
        this.eventTime = eventTime;
        this.action = action;
        this.x = x;
        this.y = y;
        this.rawX = rawX;
        this.rawY = rawY;
        this.source = source;
    }

    public static MotionEvent obtain(long downTime, long eventTime, int action, float x, float y, int metaState) {
        return new MotionEvent(downTime, eventTime, action, x, y, x, y, InputDevice.SOURCE_TOUCHSCREEN);
    }

    public static MotionEvent obtain(MotionEvent o) {
        MotionEvent copy = new MotionEvent(o.downTime, o.eventTime, o.action, o.x, o.y, o.rawX, o.rawY, o.source);
        if (o.recycled) throw new IllegalStateException("Copy after recycle");
        copy.pointerId = o.pointerId;
        copy.flags = o.flags;
        copy.setSecondForTest(o.secondId, o.secondRawX, o.secondRawY);
        copy.original = o.original == null ? o : o.original;
        copy.original.liveCopies++;
        return copy;
    }

    public void recycle() {
        if (recycled) throw new IllegalStateException("Double recycle");
        if (original != null) original.liveCopies--;
        recycled = true;
    }
    public void setAction(int action) { this.action = action; }
    public int getMetaState() { return 0; }
    public float getAxisValue(int axis) { return axis == 9 /* AXIS_VSCROLL */ ? wheelForTest : 0; }
    public int getAction() { return action; }
    public int getFlags() { return flags; }
    public void setFlagsForTest(int flags) { this.flags = flags; }
    public int getActionIndex() { return (action >> 8) & 0xff; }
    public int getPointerId(int index) { return index == 0 ? pointerId : secondId; }
    public int findPointerIndex(int id) {
        if (id == pointerId) return 0;
        return id >= 0 && id == secondId ? 1 : -1;
    }
    public void setSecondForTest(int id, float rx, float ry) {
        secondId = id;
        secondRawX = rx;
        secondRawY = ry;
    }
    public void setPointerIdForTest(int id) { pointerId = id; }
    public int getHistorySize() { return 0; }
    public int getPointerCount() { return secondId < 0 ? 1 : 2; }
    public int getActionMasked() { return action & 0xff; }
    public float getX(int index) { return x + (getRawX(index) - rawX); }
    public float getY(int index) { return y + (getRawY(index) - rawY); }
    public float getX() { return x; }
    public float getY() { return y; }
    public float getRawX() { return rawX; }
    public float getRawY() { return rawY; }
    public float getRawX(int index) { return index == 0 ? rawX : secondRawX; }
    public float getRawY(int index) { return index == 0 ? rawY : secondRawY; }
    public void setLocation(float x, float y) {
        this.x = x;
        this.y = y;
    }

    public void offsetLocation(float dx, float dy) {
        this.x += dx;
        this.y += dy;
    }

    public void transform(android.graphics.Matrix m) {
        if (m == null || m.isIdentity()) return;
        float[] pts = new float[] { this.x, this.y };
        m.mapPoints(pts);
        this.x = pts[0];
        this.y = pts[1];
    }

    public void setRawForTest(float rx, float ry) {
        this.rawX = rx;
        this.rawY = ry;
    }
    public long getDownTime() { return downTime; }
    public long getEventTime() { return eventTime; }
    public int getDeviceId() { return 1; }
    public int getToolType(int index) { return 1; }
    public int getSource() { return source; }
    public void setSource(int src) { this.source = src; }
    public boolean isFromSource(int sourceClass) { return (source & sourceClass) == sourceClass; }
}
