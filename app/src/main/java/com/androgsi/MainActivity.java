package com.androgsi;

import android.Manifest;
import android.app.NativeActivity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.content.pm.ActivityInfo;
import android.os.Build;
import android.os.Bundle;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.InputMethodManager;

/** What the Rust app (libandrogsi.so) cannot do itself, as small methods it calls over JNI. */
public class MainActivity extends NativeActivity {
    private static final int PICK = 7;
    private volatile String picked;
    private boolean full;

    static { System.loadLibrary("androgsi"); }
    private static native void touch(int id, int phase, float x, float y);
    private static native void key(int code, int scan, boolean down);
    private static native void mouse(float dx, float dy, float wheel);
    /** `code`: Linux's, as BTN_LEFT. */
    private static native void button(int code, boolean down);

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        // NativeActivity hands its input to native code, which knows no mouse. Taken back, it comes to the methods below.
        getWindow().takeInputQueue(null);
        View v = pointer();
        v.setOnCapturedPointerListener((view, e) -> { mouseEvent(e, e.getX(), e.getY()); return true; });
    }

    private View pointer() { return ((android.view.ViewGroup) findViewById(android.R.id.content)).getChildAt(0); }

    @Override
    public boolean dispatchTouchEvent(MotionEvent e) {
        // The first press of a mouse gives its pointer to the system, which moves it by steps and has no edges.
        if (e.isFromSource(InputDevice.SOURCE_MOUSE)) { hover(e); return true; }
        int a = e.getActionMasked(), i = e.getActionIndex();
        if (a == MotionEvent.ACTION_DOWN || a == MotionEvent.ACTION_POINTER_DOWN) touch(e.getPointerId(i), 0, e.getX(i), e.getY(i));
        else if (a == MotionEvent.ACTION_MOVE) for (int p = 0; p < e.getPointerCount(); p++) touch(e.getPointerId(p), 1, e.getX(p), e.getY(p));
        else if (a == MotionEvent.ACTION_UP || a == MotionEvent.ACTION_POINTER_UP) touch(e.getPointerId(i), 2, e.getX(i), e.getY(i));
        else if (a == MotionEvent.ACTION_CANCEL) for (int p = 0; p < e.getPointerCount(); p++) touch(e.getPointerId(p), 2, -1, -1);
        return true;
    }

    @Override
    public boolean dispatchGenericMotionEvent(MotionEvent e) {
        if (!e.isFromSource(InputDevice.SOURCE_MOUSE)) return super.dispatchGenericMotionEvent(e);
        hover(e);
        return true;
    }

    private volatile boolean desktop;
    private float lastX, lastY;

    /** A mouse whose pointer is Android's: in the app it is a finger; on the system's screen its pointer is caught. */
    private void hover(MotionEvent e) {
        if (desktop) {
            if (!pointer().hasPointerCapture()) { pointer().setFocusable(true); pointer().requestFocus(); pointer().requestPointerCapture(); }
            mouseEvent(e, e.getX() - lastX, e.getY() - lastY);
            lastX = e.getX(); lastY = e.getY();
            return;
        }
        int a = e.getActionMasked();
        if (a == MotionEvent.ACTION_DOWN) touch(0, 0, e.getX(), e.getY());
        else if (a == MotionEvent.ACTION_MOVE) touch(0, 1, e.getX(), e.getY());
        else if (a == MotionEvent.ACTION_UP || a == MotionEvent.ACTION_CANCEL) touch(0, 2, e.getX(), e.getY());
    }

    private float restX, restY;
    private void mouseEvent(MotionEvent e, float dx, float dy) {
        int a = e.getActionMasked();
        if (a == MotionEvent.ACTION_MOVE || a == MotionEvent.ACTION_HOVER_MOVE) {
            // Steps between two reports, and parts of a pixel, are not lost.
            for (int h = 0; h < e.getHistorySize() && pointer().hasPointerCapture(); h++) { dx += e.getHistoricalX(h); dy += e.getHistoricalY(h); }
            restX += dx; restY += dy;
            int ix = (int) restX, iy = (int) restY;
            restX -= ix; restY -= iy;
            if (ix != 0 || iy != 0) mouse(ix, iy, 0);
        } else if (a == MotionEvent.ACTION_SCROLL) mouse(0, 0, Math.signum(e.getAxisValue(MotionEvent.AXIS_VSCROLL)));
        else if (a == MotionEvent.ACTION_BUTTON_PRESS || a == MotionEvent.ACTION_BUTTON_RELEASE) {
            int b = e.getActionButton();
            int code = b == MotionEvent.BUTTON_PRIMARY ? 0x110 : b == MotionEvent.BUTTON_SECONDARY ? 0x111 : b == MotionEvent.BUTTON_TERTIARY ? 0x112 : 0;
            if (code != 0) button(code, a == MotionEvent.ACTION_BUTTON_PRESS);
        }
    }

    @Override
    public boolean dispatchKeyEvent(KeyEvent e) {
        int k = e.getKeyCode();
        if (k == KeyEvent.KEYCODE_VOLUME_UP || k == KeyEvent.KEYCODE_VOLUME_DOWN || k == KeyEvent.KEYCODE_VOLUME_MUTE) return super.dispatchKeyEvent(e);
        // The other button of a mouse arrives as Back.
        if (k == KeyEvent.KEYCODE_BACK && e.isFromSource(InputDevice.SOURCE_MOUSE)) return true;
        if (e.getAction() == KeyEvent.ACTION_MULTIPLE || e.getRepeatCount() > 0) return true;
        key(k, k == KeyEvent.KEYCODE_BACK ? 0 : e.getScanCode(), e.getAction() == KeyEvent.ACTION_DOWN);
        return true;
    }

    /** Whether the system's screen shows: only then does it get the mouse. */
    public void desktop(String on) {
        desktop = !on.isEmpty();
        runOnUiThread(() -> {
            if (!desktop) pointer().releasePointerCapture();
            getWindow().setFlags(desktop ? WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON : 0, WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        });
    }

    public void fullscreen(String on) { runOnUiThread(() -> { full = !on.isEmpty(); bars(); }); }

    @SuppressWarnings("deprecation")
    private void bars() {
        setRequestedOrientation(full ? ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE : ActivityInfo.SCREEN_ORIENTATION_PORTRAIT);
        WindowManager.LayoutParams p = getWindow().getAttributes();
        p.layoutInDisplayCutoutMode = full ? WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES : WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_DEFAULT;
        getWindow().setAttributes(p);
        if (Build.VERSION.SDK_INT >= 30) {
            WindowInsetsController c = getWindow().getInsetsController();
            if (c == null) return;
            c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            if (full) c.hide(WindowInsets.Type.systemBars()); else c.show(WindowInsets.Type.systemBars());
        } else getWindow().getDecorView().setSystemUiVisibility(full ? View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY : 0);
    }

    @Override
    public void onWindowFocusChanged(boolean focus) { super.onWindowFocusChanged(focus); if (focus && full) bars(); }

    public void softKeyboard(String unused) {
        runOnUiThread(() -> {
            View v = pointer();
            v.setFocusableInTouchMode(true);
            v.requestFocus();
            getSystemService(InputMethodManager.class).toggleSoftInputFromWindow(v.getWindowToken(), InputMethodManager.SHOW_FORCED, 0);
        });
    }

    public void pickIso(String unused) {
        runOnUiThread(() -> {
            // Many file apps have no type for ISOs.
            Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*");
            try { startActivityForResult(i, PICK); } catch (Exception ignored) { }
        });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == PICK && result == RESULT_OK && data != null && data.getData() != null) picked = data.getData().toString();
    }

    public String pickedIso() { String p = picked; picked = null; return p; }

    /** A file descriptor for a picked document, owned by the caller, or -1. */
    public int openFd(String uri) {
        try { return getContentResolver().openFileDescriptor(Uri.parse(uri), "r").detachFd(); }
        catch (Exception e) { return -1; }
    }

    public void keep(String what) {
        if (!what.isEmpty() && Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED)
            runOnUiThread(() -> requestPermissions(new String[] { Manifest.permission.POST_NOTIFICATIONS }, 8));
        KeepService.keep(getApplicationContext(), what);
    }

    public void toBack(String unused) { runOnUiThread(() -> moveTaskToBack(true)); }

    /** A fresh process: winit's event loop runs only once in one. */
    public void restart(String unused) {
        Intent i = getPackageManager().getLaunchIntentForPackage(getPackageName());
        if (i != null) startActivity(i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK));
        Runtime.getRuntime().exit(0);
    }

    public void shareText(String text) {
        runOnUiThread(() -> {
            Intent i = new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text);
            try { startActivity(Intent.createChooser(i, "AndroGsi")); } catch (Exception ignored) { }
        });
    }

    public String phone() { return "Android " + Build.VERSION.RELEASE + ", " + Build.MANUFACTURER + " " + Build.MODEL; }

    public String processMonitor() {
        try { return android.provider.Settings.Global.getString(getContentResolver(), "settings_enable_monitor_phantom_procs"); }
        catch (RuntimeException e) { return null; }
    }

    /** Android's own page, or the first one of its settings where Developer options are still hidden. */
    public String batteryLimited() { return getSystemService(android.os.PowerManager.class).isIgnoringBatteryOptimizations(getPackageName()) ? "" : "1"; }

    @android.annotation.SuppressLint("BatteryLife") // a system of its own runs in here, and a pause of minutes breaks it
    public void askBackground(String unused) {
        runOnUiThread(() -> {
            try { startActivity(new Intent(android.provider.Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, android.net.Uri.parse("package:" + getPackageName()))); }
            catch (Exception e) { startActivity(new Intent(android.provider.Settings.ACTION_SETTINGS)); }
        });
    }

    public void developerOptions(String unused) {
        runOnUiThread(() -> {
            try { startActivity(new Intent(android.provider.Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS)); }
            catch (Exception e) { startActivity(new Intent(android.provider.Settings.ACTION_SETTINGS)); }
        });
    }

    public String dns() {
        android.net.ConnectivityManager c = getSystemService(android.net.ConnectivityManager.class);
        android.net.LinkProperties l = c.getLinkProperties(c.getActiveNetwork());
        StringBuilder s = new StringBuilder();
        if (l != null) for (java.net.InetAddress a : l.getDnsServers()) s.append(a.getHostAddress()).append(' ');
        return s.toString();
    }

    public String nativeDir() { return getApplicationInfo().nativeLibraryDir; }

    public String language() { return android.content.res.Resources.getSystem().getConfiguration().getLocales().get(0).toLanguageTag(); }

    /** "top bottom" of the system bars in pixels, or null while there is no view. */
    @SuppressWarnings("deprecation")
    public String insets() {
        WindowInsets i = getWindow().getDecorView().getRootWindowInsets();
        return i == null ? null : i.getSystemWindowInsetTop() + " " + i.getSystemWindowInsetBottom();
    }
}
