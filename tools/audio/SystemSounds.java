import android.media.AudioAttributes;
import android.media.MediaPlayer;
import android.media.MediaDataSource;
import java.nio.file.Files;
import java.nio.file.Paths;
import android.media.SoundPool;
import android.os.Looper;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;

/** Check both Ogg playback paths with the stock d221 sounds. */
public final class SystemSounds {
    public static void main(String[] args) {
        try {
            Looper.prepareMainLooper();
            Thread worker = new Thread(() -> {
                try {
                    test();
                    System.exit(0);
                } catch (Throwable failure) {
                    failure.printStackTrace();
                    System.exit(1);
                }
            });
            worker.start();
            Looper.loop();
        } catch (Throwable failure) {
            failure.printStackTrace();
            System.exit(1);
        }
    }

    static void test() throws Exception {
        // Ask the already-running system server to populate its own effect cache.
        Class<?> service = Class.forName("android.media.IAudioService");
        Object binder = Class.forName("android.os.ServiceManager")
                .getMethod("getService", String.class).invoke(null, "audio");
        Object audio = Class.forName("android.media.IAudioService$Stub")
                .getMethod("asInterface", android.os.IBinder.class).invoke(null, binder);
        boolean ready = (boolean) service.getMethod("loadSoundEffects").invoke(audio);
        System.out.println("Framework effects loaded=" + ready);
        if (!ready) throw new IllegalStateException("framework sound effects unavailable");
        service.getMethod("playSoundEffect", int.class, int.class).invoke(audio, 0, 0);
        MediaPlayer ring = new MediaPlayer();
        try {
            ring.setAudioAttributes(new AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE).build());
            byte[] file = Files.readAllBytes(Paths.get("/product/media/audio/ringtones/Ring_Synth_04.ogg"));
            ring.setDataSource(new MediaDataSource() {
                public int readAt(long pos, byte[] dst, int off, int size) {
                    if (pos >= file.length) return -1;
                    int count = Math.min(size, file.length - (int)pos);
                    System.arraycopy(file, (int)pos, dst, off, count);
                    return count;
                }
                public long getSize() { return file.length; }
                public void close() {}
            });
            ring.setVolume(0.15f, 0.15f);
            ring.prepare();
            ring.start();
            Thread.sleep(1100);
            int position = ring.getCurrentPosition();
            if (position < 500 || !ring.isPlaying()) throw new IllegalStateException("ring stalled");
            System.out.println("Ringtone advanced to " + position + " ms");
        } finally {
            ring.release();
        }
        SoundPool pool = new SoundPool.Builder().setMaxStreams(1).setAudioAttributes(
                new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
                        .build()).build();
        try {
            CompletableFuture<Integer> loaded = new CompletableFuture<>();
            pool.setOnLoadCompleteListener((p, id, status) -> loaded.complete(status));
            int tick = pool.load("/product/media/audio/ui/Effect_Tick.ogg", 1);
            if (tick == 0 || loaded.get(4, TimeUnit.SECONDS) != 0 ||
                    pool.play(tick, 0.5f, 0.5f, 1, 0, 1) == 0)
                throw new IllegalStateException("touch sound failed");
            Thread.sleep(350);
            System.out.println("SoundPool loaded and started Effect_Tick.ogg");
        } finally {
            pool.release();
        }
    }
}
