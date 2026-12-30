package dev.exact.shell;

import android.app.Activity;
import android.graphics.Insets;
import android.graphics.PixelFormat;
import android.graphics.SurfaceTexture;
import android.view.Surface;
import android.view.TextureView;

/**
 * The view of a canvas that an app's own Rust type draws (LLP 1009). It passes the canvas's
 * arguments on, and gives the messages that the type sends.
 */
public final class ExactAppSurface extends ExactWorldSurface implements TextureView.SurfaceTextureListener {
    private SurfaceTexture source;
    private Surface window;
    private float renderScale = 1;
    private int viewWidth;
    private int viewHeight;
    /** The buffer size that the renderer last took, or 0. */
    private int bufferWidth;
    private int bufferHeight;

    /** Draws this many pixels for each pixel of the view, on each axis. */
    public void setRenderScale(float scale) {
        if (scale == renderScale) return;
        renderScale = scale;
        if (window != null) resize();
    }

    @Override float density() {
        return super.density() * renderScale;
    }

    private void resize() {
        int w = Math.max(1, Math.round(viewWidth * renderScale));
        int h = Math.max(1, Math.round(viewHeight * renderScale));
        // The renderer compares its size with the buffer's, so the buffer changes first.
        source.setDefaultBufferSize(w, h);
        if (windowChanged(source, PixelFormat.RGBA_8888, w, h)) {
            bufferWidth = w;
            bufferHeight = h;
        } else if (bufferWidth != 0) {
            source.setDefaultBufferSize(bufferWidth, bufferHeight);
        }
    }

    @Override public void onSurfaceTextureAvailable(SurfaceTexture texture, int width, int height) {
        if (window != null) onSurfaceTextureDestroyed(source);
        window = new Surface(texture);
        source = texture;
        bufferWidth = 0;
        windowCreated(texture, window);
        onSurfaceTextureSizeChanged(texture, width, height);
    }

    @Override public void onSurfaceTextureSizeChanged(SurfaceTexture texture, int width, int height) {
        viewWidth = width;
        viewHeight = height;
        resize();
    }

    @Override public boolean onSurfaceTextureDestroyed(SurfaceTexture texture) {
        if (window == null || texture != source) return true;
        windowDestroyed(texture);
        source = null;
        window.release();
        window = null;
        return true;
    }

    @Override public void onSurfaceTextureUpdated(SurfaceTexture texture) {}

    private static native void nativeSetArgs(long handle, byte[] args);
    private static native String nativeTakeMessage(long handle);

    private static native void nativeSetReading(long handle, boolean reading);
    private static native String nativeTakeDescription(long handle);

    public void setReading(boolean reading) {
        synchronized (handleLock) {
            if (handle != 0) nativeSetReading(handle, reading);
        }
    }

    public String takeDescription() {
        synchronized (handleLock) {
            return handle == 0 ? null : nativeTakeDescription(handle);
        }
    }

    private static native void nativePointer(long handle, int action, int slot, float x, float y, int tool, int buttons, int meta);
    private static native void nativePinch(long handle, int action, float x, float y, float scale);
    private static native void nativeWheel(long handle, float x, float y, float dx, float dy, int meta);
    private static native boolean nativeTyped(long handle, String code, String key, int meta, boolean down);

    public void pointer(int action, int slot, float x, float y, int tool, int buttons, int meta) {
        synchronized (handleLock) {
            if (handle != 0) nativePointer(handle, action, slot, x, y, tool, buttons, meta);
        }
    }

    public void pinch(int action, float x, float y, float scale) {
        synchronized (handleLock) {
            if (handle != 0) nativePinch(handle, action, x, y, scale);
        }
    }

    /** {@code meta} is the event's meta state. */
    public void wheel(float x, float y, float dx, float dy, int meta) {
        synchronized (handleLock) {
            if (handle != 0) nativeWheel(handle, x, y, dx, dy, meta);
        }
    }

    /** Whether the surface hears the key, which has the names of a {@code KeyboardEvent}. */
    public boolean key(String code, String key, int meta, boolean down) {
        synchronized (handleLock) {
            return handle != 0 && nativeTyped(handle, code, key, meta, down);
        }
    }

    public interface Glyphs {
        byte[] draw(String family, int weight, boolean italic, float size, String cluster);
    }

    private final Glyphs glyphs;
    private final Runnable heard;

    private byte[] onNativeGlyph(String family, int weight, boolean italic, float size, String cluster) {
        return glyphs.draw(family, weight, italic, size, cluster);
    }

    /** {@code heard} runs on the surface's frame thread, and says that a message waits. */
    public ExactAppSurface(Activity activity, String name, Listener listener, Runnable heard, Glyphs glyphs) {
        super(activity, listener);
        this.heard = heard;
        this.glyphs = glyphs;
        open(name);
        // The renderer waits for insets. The page has already applied them to the canvas.
        canvasInsets(Insets.NONE);
    }

    public void setArgs(byte[] args) {
        synchronized (handleLock) {
            if (handle != 0) nativeSetArgs(handle, args);
        }
    }

    /** The oldest message that waits, or null. */
    public String takeMessage() {
        synchronized (handleLock) {
            return handle == 0 ? null : nativeTakeMessage(handle);
        }
    }

    private void onNativeMessage() {
        heard.run();
    }
}
