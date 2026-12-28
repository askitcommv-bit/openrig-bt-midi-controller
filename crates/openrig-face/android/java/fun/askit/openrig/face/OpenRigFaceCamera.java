package fun.askit.openrig.face;

import android.Manifest;
import android.annotation.SuppressLint;
import android.content.Context;
import android.content.pm.PackageManager;
import android.graphics.ImageFormat;
import android.hardware.Sensor;
import android.hardware.SensorEvent;
import android.hardware.SensorEventListener;
import android.hardware.SensorManager;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.hardware.camera2.CaptureResult;
import android.hardware.camera2.TotalCaptureResult;
import android.hardware.display.DisplayManager;
import android.media.Image;
import android.media.ImageReader;
import android.os.Handler;
import android.os.Build;
import android.os.HandlerThread;
import android.os.PerformanceHintManager;
import android.os.Process;
import android.os.SystemClock;
import android.util.Log;
import android.util.Range;
import android.util.Size;
import android.view.Display;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.util.Collections;
import java.util.HashSet;
import java.util.Set;

/**
 * The front camera for openrig-face's {@code camera}: small YUV pictures, the newest one only,
 * handed to native code on a camera thread of their own. No preview, nothing saved. Everything
 * after {@link #start} happens on that thread, so the UI never waits for the camera.
 */
public final class OpenRigFaceCamera {
    private static final String TAG = "openrig-face";
    /** Plenty for a face at arm's length, and every camera has it. */
    private static final int WIDTH = 640;
    private static final int HEIGHT = 480;

    /** Loads the models; an empty string, or why they can't run. */
    static native String nativeOpen(long run, byte[] detector, byte[] points);

    /**
     * One picture. {@code ageNanos}: since the sensor began to take it; {@code middle}: about halfway
     * through taking it, on the clock of {@link SystemClock#elapsedRealtimeNanos}.
     */
    static native void nativeFrame(long run, ByteBuffer y, int yStride, ByteBuffer u, ByteBuffer v, int uvStride, int uvStep,
            int width, int height, int quarterTurns, long ageNanos, int displayTurn, long middle);

    /** Which way is up, in the device's axes; {@code at} on the same clock as {@code middle}. */
    static native void nativeGravity(long run, long at, float x, float y, float z);

    static native void nativeFailed(long run, String why);

    static native void nativeClosed(long run);

    private static OpenRigFaceCamera current;

    private final Context app;
    private final long run;
    private final int maxFps;
    private final HandlerThread thread = new HandlerThread("openrig-face", Process.THREAD_PRIORITY_URGENT_DISPLAY);
    private Handler handler;
    private CameraDevice device;
    private CameraCaptureSession session;
    private ImageReader reader;
    private boolean closed;
    private int sensorTurn;
    private boolean bootClock;
    private int displayTurn;
    private long displayRead;
    private long halfPicture;
    private Boost boost;
    private long told;
    private final SensorEventListener gravity = new SensorEventListener() {
        @Override
        public void onSensorChanged(SensorEvent e) {
            if (!closed) nativeGravity(run, e.timestamp, e.values[0], e.values[1], e.values[2]);
        }

        @Override
        public void onAccuracyChanged(Sensor s, int accuracy) {}
    };

    private OpenRigFaceCamera(Context app, long run, int maxFps) {
        this.app = app;
        this.run = run;
        this.maxFps = maxFps;
    }

    /** Opens the front camera, at the steadiest rate up to {@code maxFps}. Returns at once. */
    public static synchronized void start(Context ctx, long run, int maxFps) {
        stop();
        OpenRigFaceCamera c = new OpenRigFaceCamera(ctx.getApplicationContext(), run, maxFps);
        current = c;
        c.thread.start();
        c.handler = new Handler(c.thread.getLooper());
        c.handler.post(c::open);
    }

    /** Lets the camera go. Returns at once. */
    public static synchronized void stop() {
        final OpenRigFaceCamera c = current;
        current = null;
        if (c != null) c.handler.post(c::close);
    }

    private void open() {
        try {
            if (app.checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
                fail("The camera isn't allowed yet");
                return;
            }
            Set<Integer> before = threads();
            String problem = nativeOpen(run, asset("face_detector.tflite"), asset("face_landmarks_detector.tflite"));
            if (!problem.isEmpty()) {
                fail(problem);
                return;
            }
            Set<Integer> ours = threads();
            ours.removeAll(before);
            ours.add(Process.myTid());
            if (Build.VERSION.SDK_INT >= 31) boost = Boost.start(app, ours);
            watchGravity();
            openCamera();
        } catch (Throwable e) {
            fail("The camera didn't open: " + e);
        }
    }

    /** The process's threads: the models' own are the ones that appear when they load. */
    private static Set<Integer> threads() {
        Set<Integer> all = new HashSet<>();
        String[] names = new File("/proc/self/task").list();
        if (names != null) for (String n : names) all.add(Integer.parseInt(n));
        return all;
    }

    /**
     * Tells Android how long a picture takes and how long it should: without that it lowers the
     * processor's speed between pictures, and every picture takes about twice as long.
     */
    @android.annotation.TargetApi(31)
    private static final class Boost {
        private static final long WANTED_NANOS = 5_000_000;
        private final PerformanceHintManager.Session session;

        private Boost(PerformanceHintManager.Session s) {
            session = s;
        }

        static Boost start(Context app, Set<Integer> threads) {
            PerformanceHintManager m = app.getSystemService(PerformanceHintManager.class);
            int[] ids = new int[threads.size()];
            int n = 0;
            for (int id : threads) ids[n++] = id;
            PerformanceHintManager.Session s = m == null ? null : m.createHintSession(ids, WANTED_NANOS);
            Log.i(TAG, "processor speed hints " + (s == null ? "not available" : "on for " + n + " threads"));
            return s == null ? null : new Boost(s);
        }

        void took(long nanos) {
            if (nanos > 0) session.reportActualWorkDuration(nanos);
        }

        void stop() {
            session.close();
        }
    }

    /** The phone's own lean, on this thread too. Without the sensor the head is measured as it is. */
    private void watchGravity() {
        SensorManager sensors = (SensorManager) app.getSystemService(Context.SENSOR_SERVICE);
        Sensor s = sensors.getDefaultSensor(Sensor.TYPE_GRAVITY);
        if (s == null) s = sensors.getDefaultSensor(Sensor.TYPE_ACCELEROMETER);
        if (s != null) sensors.registerListener(gravity, s, 10_000, handler);
    }

    @SuppressLint("MissingPermission")
    private void openCamera() throws CameraAccessException {
        CameraManager manager = (CameraManager) app.getSystemService(Context.CAMERA_SERVICE);
        String front = null;
        for (String id : manager.getCameraIdList()) {
            Integer facing = manager.getCameraCharacteristics(id).get(CameraCharacteristics.LENS_FACING);
            if (facing != null && facing == CameraCharacteristics.LENS_FACING_FRONT) {
                front = id;
                break;
            }
        }
        if (front == null) {
            fail("This device has no front camera");
            return;
        }
        final CameraCharacteristics about = manager.getCameraCharacteristics(front);
        Integer turn = about.get(CameraCharacteristics.SENSOR_ORIENTATION);
        sensorTurn = turn == null ? 3 : turn / 90;
        Integer clock = about.get(CameraCharacteristics.SENSOR_INFO_TIMESTAMP_SOURCE);
        bootClock = clock != null && clock == CameraCharacteristics.SENSOR_INFO_TIMESTAMP_SOURCE_REALTIME;
        Size size = size(about);
        reader = ImageReader.newInstance(size.getWidth(), size.getHeight(), ImageFormat.YUV_420_888, 3);
        reader.setOnImageAvailableListener(this::picture, handler);
        manager.openCamera(front, new CameraDevice.StateCallback() {
            @Override
            public void onOpened(CameraDevice d) {
                if (closed) {
                    d.close();
                    return;
                }
                device = d;
                try {
                    stream(about);
                } catch (Throwable e) {
                    fail("The camera didn't start: " + e);
                }
            }

            @Override
            public void onDisconnected(CameraDevice d) {
                d.close();
                fail("Another app took the camera");
            }

            @Override
            public void onError(CameraDevice d, int error) {
                d.close();
                fail("The camera stopped (error " + error + ")");
            }
        }, handler);
    }

    /** 640 x 480, or the camera's nearest to it. */
    private static Size size(CameraCharacteristics about) {
        StreamConfigurationMap map = about.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
        Size[] all = map == null ? null : map.getOutputSizes(ImageFormat.YUV_420_888);
        Size best = new Size(WIDTH, HEIGHT);
        long off = Long.MAX_VALUE;
        if (all != null) {
            for (Size s : all) {
                long d = Math.abs((long) s.getWidth() * s.getHeight() - (long) WIDTH * HEIGHT) + Math.abs(s.getWidth() * HEIGHT - s.getHeight() * WIDTH);
                if (d < off) {
                    off = d;
                    best = s;
                }
            }
        }
        return best;
    }

    /** The fastest range up to {@code maxFps}, and of those the one that slows down least in the dark. */
    private Range<Integer> rate(CameraCharacteristics about) {
        Range<Integer>[] all = about.get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES);
        Range<Integer> best = null;
        if (all != null) {
            for (Range<Integer> r : all) {
                if (r.getUpper() > maxFps) continue;
                if (best == null || r.getUpper() > best.getUpper() || (r.getUpper().equals(best.getUpper()) && r.getLower() > best.getLower())) best = r;
            }
        }
        return best;
    }

    private void stream(CameraCharacteristics about) throws CameraAccessException {
        final CaptureRequest.Builder b = device.createCaptureRequest(CameraDevice.TEMPLATE_RECORD);
        b.addTarget(reader.getSurface());
        Range<Integer> rate = rate(about);
        if (rate != null) b.set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, rate);
        halfPicture = 500_000_000L / (rate == null ? 30 : rate.getUpper());
        // Each of these can hold pictures back.
        b.set(CaptureRequest.CONTROL_VIDEO_STABILIZATION_MODE, CaptureRequest.CONTROL_VIDEO_STABILIZATION_MODE_OFF);
        b.set(CaptureRequest.NOISE_REDUCTION_MODE, mode(about, CameraCharacteristics.NOISE_REDUCTION_AVAILABLE_NOISE_REDUCTION_MODES,
                CaptureRequest.NOISE_REDUCTION_MODE_OFF, CaptureRequest.NOISE_REDUCTION_MODE_FAST));
        b.set(CaptureRequest.EDGE_MODE, mode(about, CameraCharacteristics.EDGE_AVAILABLE_EDGE_MODES,
                CaptureRequest.EDGE_MODE_OFF, CaptureRequest.EDGE_MODE_FAST));
        Log.i(TAG, "camera " + device.getId() + " " + reader.getWidth() + "x" + reader.getHeight() + " fps " + rate + " sensor turn " + sensorTurn
                + (bootClock ? "" : " (sensor clock is approximate)"));
        device.createCaptureSession(Collections.singletonList(reader.getSurface()), new CameraCaptureSession.StateCallback() {
            @Override
            public void onConfigured(CameraCaptureSession s) {
                if (closed) return;
                session = s;
                try {
                    s.setRepeatingRequest(b.build(), light, handler);
                } catch (Throwable e) {
                    fail("The camera didn't start: " + e);
                }
            }

            @Override
            public void onConfigureFailed(CameraCaptureSession s) {
                fail("The camera doesn't offer pictures this app can read");
            }
        }, handler);
    }

    /** {@code wanted} where the camera has it. */
    private static int mode(CameraCharacteristics about, CameraCharacteristics.Key<int[]> key, int wanted, int otherwise) {
        int[] all = about.get(key);
        if (all != null) for (int m : all) if (m == wanted) return wanted;
        return otherwise;
    }

    /** Logs what the camera's own time is made of, now and then. */
    private final CameraCaptureSession.CaptureCallback light = new CameraCaptureSession.CaptureCallback() {
        @Override
        public void onCaptureCompleted(CameraCaptureSession s, CaptureRequest q, TotalCaptureResult r) {
            long now = SystemClock.uptimeMillis();
            if (now - told < 3000) return;
            told = now;
            Long open = r.get(CaptureResult.SENSOR_EXPOSURE_TIME);
            Long read = r.get(CaptureResult.SENSOR_ROLLING_SHUTTER_SKEW);
            Log.i(TAG, "light " + (open == null ? "?" : open / 1000) + " us, read-out " + (read == null ? "?" : read / 1000) + " us, iso "
                    + r.get(CaptureResult.SENSOR_SENSITIVITY));
        }
    };

    private void picture(ImageReader r) {
        if (closed) return;
        try (Image i = r.acquireLatestImage()) {
            if (i == null) return;
            long now = bootClock ? SystemClock.elapsedRealtimeNanos() : System.nanoTime();
            long age = now - i.getTimestamp();
            int shown = displayTurn();
            Image.Plane[] p = i.getPlanes();
            nativeFrame(run, p[0].getBuffer(), p[0].getRowStride(), p[1].getBuffer(), p[2].getBuffer(), p[1].getRowStride(), p[1].getPixelStride(),
                    i.getWidth(), i.getHeight(), (sensorTurn + shown) % 4, age, shown,
                    SystemClock.elapsedRealtimeNanos() - age + halfPicture);
            if (boost != null) boost.took((bootClock ? SystemClock.elapsedRealtimeNanos() : System.nanoTime()) - now);
        } catch (IllegalStateException e) {
            Log.w(TAG, "picture: " + e);
        }
    }

    /** How the screen is turned (quarter turns), read twice a second. */
    private int displayTurn() {
        long now = SystemClock.uptimeMillis();
        if (now - displayRead > 500 || displayRead == 0) {
            displayRead = now;
            Display d = ((DisplayManager) app.getSystemService(Context.DISPLAY_SERVICE)).getDisplay(Display.DEFAULT_DISPLAY);
            displayTurn = d == null ? 0 : d.getRotation();
        }
        return displayTurn;
    }

    private byte[] asset(String name) throws java.io.IOException {
        try (InputStream in = app.getAssets().open(name)) {
            ByteArrayOutputStream out = new ByteArrayOutputStream(1 << 20);
            byte[] part = new byte[1 << 16];
            for (int n; (n = in.read(part)) > 0; ) out.write(part, 0, n);
            return out.toByteArray();
        }
    }

    private void fail(String why) {
        if (closed) return;
        Log.w(TAG, why);
        nativeFailed(run, why);
        close();
    }

    private void close() {
        if (closed) return;
        closed = true;
        ((SensorManager) app.getSystemService(Context.SENSOR_SERVICE)).unregisterListener(gravity);
        if (boost != null) boost.stop();
        if (device != null) device.close();
        if (reader != null) reader.close();
        nativeClosed(run);
        thread.quitSafely();
    }
}
