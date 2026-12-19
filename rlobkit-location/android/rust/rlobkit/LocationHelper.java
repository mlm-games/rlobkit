package rust.rlobkit;

import android.content.Context;
import android.content.Intent;
import android.location.Location;
import android.location.LocationListener;
import android.location.LocationManager;
import android.os.Bundle;
import android.os.Looper;

public final class LocationHelper {
    private static volatile LocationListener listener;
    private static volatile LocationListener oneShotListener;

    private static native void nativeOnLocation(
        double latitude,
        double longitude,
        float accuracy,
        boolean hasAccuracy,
        double altitude,
        boolean hasAltitude,
        float speed,
        boolean hasSpeed,
        float bearing,
        boolean hasBearing
    );

    private static native void nativeOnError(String message);

    private static native void nativeOnLocationOneShot(
        double latitude,
        double longitude,
        float accuracy,
        boolean hasAccuracy,
        double altitude,
        boolean hasAltitude,
        float speed,
        boolean hasSpeed,
        float bearing,
        boolean hasBearing
    );

    public static void dispatchLocation(double latitude, double longitude, Location location) {
        double[] values = pack(location);
        nativeOnLocation(
            latitude,
            longitude,
            (float) values[2],
            !Double.isNaN(values[2]),
            values[3],
            !Double.isNaN(values[3]),
            (float) values[4],
            !Double.isNaN(values[4]),
            (float) values[5],
            !Double.isNaN(values[5])
        );
    }

    public static void startService(Context context, int roomCount) {
        Intent intent = new Intent(context, LiveLocationForegroundService.class);
        intent.putExtra("room_count", roomCount);
        try {
            context.startForegroundService(intent);
        } catch (Exception e) {
            startUpdates(context);
        }
    }

    public static void stopService(Context context) {
        Intent intent = new Intent(context, LiveLocationForegroundService.class);
        intent.setAction("rust.rlobkit.LiveLocationForegroundService.STOP");
        context.stopService(intent);
    }

    public static void startOneShot(Context context) {
        stopOneShot(context);
        LocationManager manager = (LocationManager) context.getSystemService(Context.LOCATION_SERVICE);
        if (manager == null) {
            return;
        }
        oneShotListener = new LocationListener() {
            @Override
            public void onLocationChanged(Location location) {
                double[] values = pack(location);
                nativeOnLocationOneShot(
                    values[0],
                    values[1],
                    (float) values[2],
                    !Double.isNaN(values[2]),
                    values[3],
                    !Double.isNaN(values[3]),
                    (float) values[4],
                    !Double.isNaN(values[4]),
                    (float) values[5],
                    !Double.isNaN(values[5])
                );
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
        try {
            manager.requestLocationUpdates(
                LocationManager.GPS_PROVIDER, 0L, 0f, oneShotListener, Looper.getMainLooper());
        } catch (Exception ignored) {
        }
        try {
            manager.requestLocationUpdates(
                LocationManager.NETWORK_PROVIDER, 0L, 0f, oneShotListener, Looper.getMainLooper());
        } catch (Exception ignored) {
        }
    }

    public static void stopOneShot(Context context) {
        if (oneShotListener == null) {
            return;
        }
        LocationManager manager = (LocationManager) context.getSystemService(Context.LOCATION_SERVICE);
        if (manager != null) {
            try {
                manager.removeUpdates(oneShotListener);
            } catch (Exception ignored) {
            }
        }
        oneShotListener = null;
    }

    public static double[] lastKnown(Context context) {
        LocationManager manager = (LocationManager) context.getSystemService(Context.LOCATION_SERVICE);
        if (manager == null) {
            return null;
        }
        Location best = null;
        String[] providers = {
            LocationManager.GPS_PROVIDER,
            LocationManager.NETWORK_PROVIDER,
            LocationManager.PASSIVE_PROVIDER
        };
        for (String provider : providers) {
            Location candidate;
            try {
                candidate = manager.getLastKnownLocation(provider);
            } catch (Exception e) {
                candidate = null;
            }
            if (candidate != null && (best == null || candidate.getTime() > best.getTime())) {
                best = candidate;
            }
        }
        if (best == null) {
            return null;
        }
        return pack(best);
    }

    public static void startUpdates(Context context) {
        stopUpdates(context);
        LocationManager manager = (LocationManager) context.getSystemService(Context.LOCATION_SERVICE);
        if (manager == null) {
            nativeOnError("Location manager unavailable");
            return;
        }
        listener = new LocationListener() {
            @Override
            public void onLocationChanged(Location location) {
                double[] values = pack(location);
                nativeOnLocation(
                    values[0],
                    values[1],
                    (float) values[2],
                    !Double.isNaN(values[2]),
                    values[3],
                    !Double.isNaN(values[3]),
                    (float) values[4],
                    !Double.isNaN(values[4]),
                    (float) values[5],
                    !Double.isNaN(values[5])
                );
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
        try {
            manager.requestLocationUpdates(
                LocationManager.GPS_PROVIDER, 30000L, 0f, listener, Looper.getMainLooper());
        } catch (Exception e) {
            nativeOnError("GPS updates unavailable: " + e.getMessage());
        }
        try {
            manager.requestLocationUpdates(
                LocationManager.NETWORK_PROVIDER, 30000L, 0f, listener, Looper.getMainLooper());
        } catch (Exception e) {
            nativeOnError("Network updates unavailable: " + e.getMessage());
        }
    }

    public static void stopUpdates(Context context) {
        if (listener == null) {
            return;
        }
        LocationManager manager = (LocationManager) context.getSystemService(Context.LOCATION_SERVICE);
        if (manager != null) {
            try {
                manager.removeUpdates(listener);
            } catch (Exception ignored) {
            }
        }
        listener = null;
    }

    private static double[] pack(Location location) {
        return new double[] {
            location.getLatitude(),
            location.getLongitude(),
            location.hasAccuracy() ? location.getAccuracy() : Double.NaN,
            location.hasAltitude() ? location.getAltitude() : Double.NaN,
            location.hasSpeed() ? location.getSpeed() : Double.NaN,
            location.hasBearing() ? location.getBearing() : Double.NaN
        };
    }
}
