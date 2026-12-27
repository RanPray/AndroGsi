package com.androgsi;

import android.Manifest;
import android.app.NativeActivity;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.view.InputDevice;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;

/** What the Rust app (libandrogsi.so) cannot do itself, as small methods it calls over JNI. */
public class MainActivity extends NativeActivity {
    private static final int PICK = 7;
    private volatile String picked;
    private String kind = "";
    private boolean full, floats;

    static { System.loadLibrary("androgsi"); }
    private static native void touch(int id, int phase, float x, float y);
    private static native void key(int code, int scan, boolean down);

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        // NativeActivity hands its input to native code. Taken back, it comes to the methods below.
        getWindow().takeInputQueue(null);
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent e) {
        int a = e.getActionMasked(), i = e.getActionIndex();
        if (a == MotionEvent.ACTION_DOWN || a == MotionEvent.ACTION_POINTER_DOWN) touch(e.getPointerId(i), 0, e.getX(i), e.getY(i));
        else if (a == MotionEvent.ACTION_MOVE) for (int p = 0; p < e.getPointerCount(); p++) touch(e.getPointerId(p), 1, e.getX(p), e.getY(p));
        else if (a == MotionEvent.ACTION_UP || a == MotionEvent.ACTION_POINTER_UP) touch(e.getPointerId(i), 2, e.getX(i), e.getY(i));
        else if (a == MotionEvent.ACTION_CANCEL) for (int p = 0; p < e.getPointerCount(); p++) touch(e.getPointerId(p), 2, -1, -1);
        return true;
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

    /** The ROM's screen on all of the phone, which then stays on. "float": also in a small window once the app is left. */
    public void immersive(String on) {
        runOnUiThread(() -> {
            full = !on.isEmpty();
            floats = on.equals("float");
            getWindow().setFlags(full ? WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON : 0, WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            bars();
        });
    }

    /** Home, while a ROM shows: a small window in the shape of the screen, which Android allows up to 2.39 to 1. */
    @Override
    protected void onUserLeaveHint() {
        super.onUserLeaveHint();
        if (!full || !floats || !getPackageManager().hasSystemFeature(android.content.pm.PackageManager.FEATURE_PICTURE_IN_PICTURE)) return;
        View v = getWindow().getDecorView();
        int w = Math.max(1, v.getWidth()), h = Math.min(v.getHeight(), w * 238 / 100);
        try { enterPictureInPictureMode(new android.app.PictureInPictureParams.Builder().setAspectRatio(new android.util.Rational(w, Math.max(h, w))).build()); }
        catch (RuntimeException e) { android.util.Log.w("AndroGsi", "floating window", e); } // the user can forbid it
    }

    @SuppressWarnings("deprecation")
    private void bars() {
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

    /** `what` comes back with the file: "rom", "apk" or "cover". */
    public void pick(String what) {
        runOnUiThread(() -> {
            kind = what;
            // Many file apps have no type for a ROM or an APK.
            Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(what.equals("cover") ? "image/*" : "*/*");
            try { startActivityForResult(i, PICK); } catch (Exception ignored) { }
        });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request == PICK && result == RESULT_OK && data != null && data.getData() != null) picked = kind + "\n" + name(data.getData()) + "\n" + data.getData();
    }

    private String name(Uri u) {
        try (android.database.Cursor c = getContentResolver().query(u, new String[] { android.provider.OpenableColumns.DISPLAY_NAME }, null, null, null)) {
            if (c != null && c.moveToFirst() && c.getString(0) != null) return c.getString(0).replace('\n', ' ');
        } catch (RuntimeException ignored) { }
        return "ROM";
    }

    /** `ask`: the question, and in a second line the name as it is. The new one comes back like a picked file, of the kind "name". */
    public void askName(String ask) {
        String[] q = ask.split("\n", 2);
        runOnUiThread(() -> {
            boolean dark = !night().isEmpty();
            android.content.Context c = new android.view.ContextThemeWrapper(this, dark ? android.R.style.Theme_DeviceDefault_Dialog_Alert : android.R.style.Theme_DeviceDefault_Light_Dialog_Alert);
            android.widget.EditText e = new android.widget.EditText(c);
            e.setText(q[1]);
            e.setSelectAllOnFocus(true);
            e.setSingleLine();
            e.setFilters(new android.text.InputFilter[] { new android.text.InputFilter.LengthFilter(40) });
            android.widget.FrameLayout f = new android.widget.FrameLayout(c);
            int pad = (int) (22 * getResources().getDisplayMetrics().density);
            f.setPadding(pad, pad / 2, pad, 0);
            f.addView(e);
            android.app.AlertDialog d = new android.app.AlertDialog.Builder(c).setTitle(q[0]).setView(f).setNegativeButton(android.R.string.cancel, null)
                .setPositiveButton(android.R.string.ok, (x, y) -> picked = "name\n" + e.getText().toString().replace('\n', ' ') + "\n-").create();
            d.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
            d.show();
            e.requestFocus();
        });
    }

    /** The picture at `uri`, cut to fill `w` x `h`, as a PNG at `path`. */
    public boolean cover(String uri, String path, int w, int h) {
        try {
            android.graphics.Bitmap in = android.graphics.ImageDecoder.decodeBitmap(android.graphics.ImageDecoder.createSource(getContentResolver(), Uri.parse(uri)), (d, i, s) -> {
                d.setAllocator(android.graphics.ImageDecoder.ALLOCATOR_SOFTWARE);
                // A photo of the whole sensor takes hundreds of MB as pixels.
                d.setTargetSampleSize(Math.max(1, Math.min(i.getSize().getWidth() / w, i.getSize().getHeight() / h)));
            });
            android.graphics.Bitmap out = android.graphics.Bitmap.createBitmap(w, h, android.graphics.Bitmap.Config.ARGB_8888);
            float k = Math.max((float) w / in.getWidth(), (float) h / in.getHeight());
            android.graphics.Matrix m = new android.graphics.Matrix();
            m.setScale(k, k);
            m.postTranslate((w - in.getWidth() * k) / 2, (h - in.getHeight() * k) / 2);
            android.graphics.Canvas c = new android.graphics.Canvas(out);
            c.drawColor(0xFF000000);
            c.drawBitmap(in, m, new android.graphics.Paint(android.graphics.Paint.FILTER_BITMAP_FLAG));
            java.io.File now = new java.io.File(path + ".new");
            try (java.io.OutputStream o = new java.io.FileOutputStream(now)) { if (!out.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, o)) return false; }
            return now.renameTo(new java.io.File(path));
        } catch (Exception | OutOfMemoryError e) { return false; }
    }

    /** "1" in the phone's dark mode. The bars are made to fit. */
    @SuppressWarnings("deprecation")
    public String night() {
        boolean dark = (getResources().getConfiguration().uiMode & android.content.res.Configuration.UI_MODE_NIGHT_MASK) == android.content.res.Configuration.UI_MODE_NIGHT_YES;
        runOnUiThread(() -> {
            int back = dark ? 0xFF000000 : 0xFFF1F2F4;
            getWindow().setStatusBarColor(back);
            getWindow().setNavigationBarColor(back);
            if (Build.VERSION.SDK_INT >= 30 && getWindow().getInsetsController() != null) {
                int light = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                getWindow().getInsetsController().setSystemBarsAppearance(dark ? 0 : light, light);
            }
        });
        return dark ? "1" : "";
    }

    public String picked() { String p = picked; picked = null; return p; }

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

    public void shareLogs(String device) { LogShare.shareAsync(this, device); }

    public String phone() { return "Android " + Build.VERSION.RELEASE + ", " + Build.MANUFACTURER + " " + Build.MODEL; }

    /** The battery's temperature in tenths of a degree, and Android's word for the heat, 0 to 6. */
    public String heat() {
        android.content.Intent i = registerReceiver(null, new android.content.IntentFilter(android.content.Intent.ACTION_BATTERY_CHANGED));
        int heat = Build.VERSION.SDK_INT >= 29 ? getSystemService(android.os.PowerManager.class).getCurrentThermalStatus() : 0;
        return (i == null ? 0 : i.getIntExtra("temperature", 0)) + " " + heat;
    }

    /** Percent, status, what charges it and tenths of a degree, as Android numbers them, for the ROM's battery. */
    public String battery() {
        android.content.Intent i = registerReceiver(null, new android.content.IntentFilter(android.content.Intent.ACTION_BATTERY_CHANGED));
        if (i == null) return "";
        return i.getIntExtra("level", 0) * 100 / Math.max(1, i.getIntExtra("scale", 100)) + " " + i.getIntExtra("status", 1) + " " + i.getIntExtra("plugged", 0) + " " + i.getIntExtra("temperature", 0);
    }

    public String timezone() { return java.util.TimeZone.getDefault().getID(); }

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
