#pragma once
#include <atomic>
#include <cassert>
#include <cstdint>
struct mixer {} inline card;
struct mixer_ctl {} inline control;
struct pcm {} inline output;
struct pcm_config { unsigned channels, rate, period_size, period_count, format; };
constexpr int PCM_OUT = 0, PCM_FORMAT_S16_LE = 0;
inline std::atomic<bool> enabled{}, played{};
inline mixer* mixer_open(int) { return &card; }
inline void mixer_close(mixer*) {}
inline mixer_ctl* mixer_get_ctl_by_name(mixer*, const char*) { return &control; }
inline int mixer_ctl_set_value(mixer_ctl*, int, int on) { enabled = on; return 0; }
inline pcm* pcm_open(int, int, int, pcm_config* cfg) {
    assert(cfg->channels == 4 && cfg->rate == 48000);
    return &output;
}
inline bool pcm_is_ready(pcm*) { return true; }
inline void pcm_close(pcm*) {}
inline const char* pcm_get_error(pcm*) { return "fake"; }
inline int pcm_writei(pcm*, const int16_t* data, unsigned n) {
    assert(enabled);
    for (unsigned i = 0; i < n; ++i) {
        assert(!data[4*i] && !data[4*i+1] && !data[4*i+2]);
        if (data[4*i+3]) played = true;
    }
    return n;
}
