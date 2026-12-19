package rust.rlobkit;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.pm.ServiceInfo;
import android.location.Location;
import android.location.LocationListener;
import android.location.LocationManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.os.IBinder;

public final class LiveLocationForegroundService extends Service {
    private static final String CHANNEL_ID = "live_location";
    private static final String ACTION_STOP = "rust.rlobkit.LiveLocationForegroundService.STOP";
    private static final int NOTIFICATION_ID = 7101;
    private static final long UPDATE_INTERVAL_MS = 10000L;
    private static final float MIN_DISTANCE_M = 10f;

    private LocationManager locationManager;
    private HandlerThread handlerThread;
    private double lastLat = 0.0;
    private double lastLon = 0.0;
    private boolean hasLastLocation = false;

    private final LocationListener locationListener = new LocationListener() {
        @Override
        public void onLocationChanged(Location location) {
            double lat = location.getLatitude();
            double lon = location.getLongitude();
            if (hasLastLocation) {
                float[] results = new float[1];
                Location.distanceBetween(lastLat, lastLon, lat, lon, results);
                if (results[0] < MIN_DISTANCE_M) {
                    return;
                }
            }
            lastLat = lat;
            lastLon = lon;
            hasLastLocation = true;
            LocationHelper.dispatchLocation(lat, lon, location);
        }

        @Override
        public void onStatusChanged(String provider, int status, Bundle extras) {
        }

        @Override
        public void onProviderEnabled(String provider) {
        }

        @Override
        public void onProviderDisabled(String provider) {
        }
    };

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    @Override
    public void onCreate() {
        super.onCreate();
        locationManager = (LocationManager) getSystemService(Context.LOCATION_SERVICE);
        createChannel();
    }

    private void createChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            NotificationManager manager = getSystemService(NotificationManager.class);
            if (manager != null) {
                manager.createNotificationChannel(new NotificationChannel(
                    CHANNEL_ID, "Live location", NotificationManager.IMPORTANCE_LOW));
            }
        }
    }

    private boolean hasLocationPermission() {
        return checkSelfPermission(android.Manifest.permission.ACCESS_FINE_LOCATION)
                == PackageManager.PERMISSION_GRANTED
            || checkSelfPermission(android.Manifest.permission.ACCESS_COARSE_LOCATION)
                == PackageManager.PERMISSION_GRANTED;
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && ACTION_STOP.equals(intent.getAction())) {
            stopSelf();
            return START_NOT_STICKY;
        }
        int roomCount = intent != null ? intent.getIntExtra("room_count", 1) : 1;
        try {
            Notification notification = buildNotification(roomCount);
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(
                    NOTIFICATION_ID,
                    notification,
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION);
            } else {
                startForeground(NOTIFICATION_ID, notification);
            }
        } catch (SecurityException e) {
            stopSelf();
            return START_NOT_STICKY;
        }
        startLocationUpdates();
        return START_STICKY;
    }

    private void startLocationUpdates() {
        if (!hasLocationPermission() || locationManager == null) {
            return;
        }
        dispatchLastKnownLocationOnce();
        if (handlerThread == null) {
            handlerThread = new HandlerThread("LiveLocationUpdates");
            handlerThread.start();
        }
        // Register every provider that accepts: GPS alone leaves no updates
        // indoors, and there is no "fused" provider on a plain LocationManager.
        String[] providers = {LocationManager.GPS_PROVIDER, LocationManager.NETWORK_PROVIDER};
        for (String provider : providers) {
            try {
                locationManager.requestLocationUpdates(
                    provider,
                    UPDATE_INTERVAL_MS,
                    MIN_DISTANCE_M,
                    locationListener,
                    handlerThread.getLooper());
            } catch (Exception ignored) {
            }
        }
    }

    private void dispatchLastKnownLocationOnce() {
        Location best = null;
        String[] providers = {
            LocationManager.GPS_PROVIDER,
            LocationManager.NETWORK_PROVIDER,
            LocationManager.PASSIVE_PROVIDER
        };
        for (String provider : providers) {
            Location candidate;
            try {
                candidate = locationManager.getLastKnownLocation(provider);
            } catch (Exception e) {
                candidate = null;
            }
            if (candidate != null && (best == null || candidate.getTime() > best.getTime())) {
                best = candidate;
            }
        }
        if (best != null) {
            lastLat = best.getLatitude();
            lastLon = best.getLongitude();
            hasLastLocation = true;
            LocationHelper.dispatchLocation(best.getLatitude(), best.getLongitude(), best);
        }
    }

    private Notification buildNotification(int roomCount) {
        Intent openIntent = new Intent();
        openIntent.setComponent(new ComponentName(
            getPackageName(), "rust.rlobkit.RlobKitMainActivity"));
        openIntent.setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP);
        PendingIntent openPendingIntent = PendingIntent.getActivity(
            this,
            0,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
        String text = roomCount == 1 ? "1 room" : roomCount + " rooms";
        Notification.Builder builder = Build.VERSION.SDK_INT >= Build.VERSION_CODES.O
            ? new Notification.Builder(this, CHANNEL_ID)
            : new Notification.Builder(this);
        return builder
            .setSmallIcon(android.R.drawable.ic_menu_mylocation)
            .setContentTitle("Sharing live location")
            .setContentText(text)
            .setOngoing(true)
            .setContentIntent(openPendingIntent)
            .build();
    }

    @Override
    public void onDestroy() {
        if (locationManager != null) {
            try {
                locationManager.removeUpdates(locationListener);
            } catch (Exception ignored) {
            }
        }
        if (handlerThread != null) {
            handlerThread.quitSafely();
            handlerThread = null;
        }
        stopForeground(STOP_FOREGROUND_REMOVE);
        super.onDestroy();
    }
}
