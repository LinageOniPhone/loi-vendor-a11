import android.media.AudioFormat;
import android.media.AudioManager;
import android.media.AudioRecord;
import android.media.AudioTrack;
import android.media.MediaRecorder;

/** Android mixer -> speaker -> onboard mic test. No captured audio leaves memory. */
public final class AudioLoopback {
    static final int RATE = 48000;
    static final int FRAMES = RATE / 10;
    static final int FORMAT = AudioFormat.ENCODING_PCM_16BIT;
    static final int[] HZ = {830, 1370};

    static double amplitude(short[] pcm, int channel, int hz) {
        double re = 0, im = 0;
        for (int i = 0; i < FRAMES; ++i) {
            double phase = 2 * Math.PI * hz * i / RATE;
            double x = pcm[i * 2 + channel];
            re += x * Math.cos(phase);
            im += x * Math.sin(phase);
        }
        return 2 * Math.hypot(re, im) / FRAMES;
    }

    static double[] measure(AudioRecord mic, int hz) {
        short[] data = new short[FRAMES * 2];
        double[] sums = new double[4];
        for (int block = 0; block < 10; ++block) {
            int n = mic.read(data, 0, data.length);
            if (n != data.length) throw new IllegalStateException("mic read " + n);
            if (block < 5) continue; // Drain input and output latency.
            for (int c = 0; c < 2; ++c)
                for (int f = 0; f < 2; ++f)
                    sums[2*c+f] += amplitude(data, c, HZ[f]) / 5;
        }
        System.out.printf(java.util.Locale.ROOT,
                "tone=%d Hz  L[830,1370]=%.3f %.3f  R[830,1370]=%.3f %.3f%n",
                hz, sums[0], sums[1], sums[2], sums[3]);
        return sums;
    }

    static void run() {
        AudioRecord mic = new AudioRecord(MediaRecorder.AudioSource.MIC, RATE,
                AudioFormat.CHANNEL_IN_STEREO, FORMAT, FRAMES * 8);
        try {
            mic.startRecording();
            double[] before = measure(mic, 0);
            double[][] tones = new double[HZ.length][];
            for (int f = 0; f < HZ.length; ++f) {
                int hz = HZ[f];
                short[] pcm = new short[2 * FRAMES];
                for (int i = 0; i < FRAMES; ++i)
                    pcm[2*i] = pcm[2*i+1] = (short)(2000 * Math.sin(2*Math.PI*hz*i/RATE));
                AudioTrack out = new AudioTrack(AudioManager.STREAM_MUSIC, RATE,
                        AudioFormat.CHANNEL_OUT_STEREO, FORMAT, pcm.length * 2, AudioTrack.MODE_STATIC);
                try {
                    if (out.write(pcm, 0, pcm.length) != pcm.length ||
                            out.setLoopPoints(0, FRAMES, 12) != AudioTrack.SUCCESS)
                        throw new IllegalStateException("tone setup failed");
                    out.play();
                    tones[f] = measure(mic, hz);
                    System.out.println("playback_frames=" + out.getPlaybackHeadPosition());
                    out.stop();
                } finally {
                    out.release();
                }
            }
            double[] after = measure(mic, 0);
            // Both tones must rise by 20 dB over baseline and the other tone
            // on at least one common mic channel. Noise alone is insufficient.
            for (int c = 0; c < 2; ++c) {
                boolean detected = true;
                for (int f = 0; f < HZ.length; ++f) {
                    int i = 2*c + f;
                    double noise = Math.max(Math.max(before[i], after[i]), tones[1-f][i]);
                    detected &= tones[f][i] > 10 * Math.max(1, noise);
                }
                if (detected) return;
            }
            throw new IllegalStateException("no clear two-tone response");
        } finally {
            mic.release();
        }
    }

    public static void main(String[] args) {
        try {
            run();
        } catch (Throwable e) {
            e.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }
}
