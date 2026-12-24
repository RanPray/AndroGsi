package com.androgsi;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.Build;
import android.os.IBinder;
import android.os.PowerManager;

/** Its notification keeps the app going behind others, and the processor awake with the screen off. */
public class KeepService extends Service {
    private static final String CHANNEL = "work";
    private PowerManager.WakeLock awake;

    /** `what`: the notification's title; "" ends it. */
    static void keep(Context c, String what) {
        // An end goes through onStartCommand too: a service that never showed its notification makes Android end the app.
        Intent i = new Intent(c, KeepService.class).putExtra("what", what);
        try { if (Build.VERSION.SDK_INT >= 26) c.startForegroundService(i); else c.startService(i); }
        catch (IllegalStateException e) { android.util.Log.w("AndroGsi", "keep", e); }
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int id) {
        String what = intent == null ? "" : intent.getStringExtra("what");
        NotificationManager nm = getSystemService(NotificationManager.class);
        nm.createNotificationChannel(new NotificationChannel(CHANNEL, "AndroGsi", NotificationManager.IMPORTANCE_LOW));
        Notification n = new Notification.Builder(this, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_sys_download)
                .setContentTitle(what)
                .setContentIntent(PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE))
                .setOngoing(true)
                .build();
        if (Build.VERSION.SDK_INT >= 34) startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE); else startForeground(1, n);
        if (what.isEmpty()) { stopForeground(true); stopSelf(id); return START_NOT_STICKY; }
        if (awake == null) awake = getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "androgsi:work");
        if (!awake.isHeld()) awake.acquire(12 * 3600_000L);
        return START_NOT_STICKY;
    }

    @Override public void onDestroy() { if (awake != null && awake.isHeld()) awake.release(); }
    @Override public IBinder onBind(Intent i) { return null; }
}
