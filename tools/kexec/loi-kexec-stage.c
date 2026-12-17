/* SPDX-License-Identifier: Apache-2.0 */
/*
 * loi-kexec-stage: stage Android -> Android warm restart (kexec_file_load)
 * from the loi_boot (XBOOTLDR FAT32) partition's BLS entry, or trigger
 * clean Android / iOS reboots.
 *
 * Usage:
 *   loi-kexec-stage [--stage] [--force] [--boot-dev <path>]
 *   loi-kexec-stage --unload
 *   loi-kexec-stage --reboot-android
 *   loi-kexec-stage --reboot-ios
 */
#define _GNU_SOURCE
#include <ctype.h>
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <unistd.h>
#include <zlib.h>

#ifndef __NR_kexec_file_load
#define __NR_kexec_file_load 294
#endif

#ifndef KEXEC_FILE_UNLOAD
#define KEXEC_FILE_UNLOAD 0x00000001
#endif

#ifndef KEXEC_FILE_NO_INITRAMFS
#define KEXEC_FILE_NO_INITRAMFS 0x00000004
#endif

#ifndef MFD_CLOEXEC
#define MFD_CLOEXEC 0x0001U
#endif

static int sys_memfd_create(const char *name, unsigned int flags)
{
    return (int)syscall(__NR_memfd_create, name, flags);
}

static long sys_kexec_file_load(int kernel_fd, int initrd_fd,
                                unsigned long cmdline_len,
                                const char *cmdline, unsigned long flags)
{
    return syscall(__NR_kexec_file_load, kernel_fd, initrd_fd,
                   cmdline_len, cmdline, flags);
}

static bool is_kexec_loaded(void)
{
    int fd = open("/sys/kernel/kexec_loaded", O_RDONLY);
    if (fd < 0)
        return false;
    char buf[8] = {0};
    ssize_t n = read(fd, buf, sizeof(buf) - 1);
    close(fd);
    return n > 0 && buf[0] == '1';
}

static int unload_kexec(void)
{
    if (!is_kexec_loaded())
        return 0;
    if (sys_kexec_file_load(-1, -1, 0, NULL, KEXEC_FILE_UNLOAD) < 0) {
        fprintf(stderr, "loi-kexec-stage: kexec unload failed: %s\n", strerror(errno));
        return -1;
    }
    fprintf(stderr, "loi-kexec-stage: unloaded staged kexec image\n");
    return 0;
}

static void trim_right(char *s)
{
    size_t len = strlen(s);
    while (len > 0 && (s[len - 1] == '\n' || s[len - 1] == '\r' ||
                       s[len - 1] == ' ' || s[len - 1] == '\t')) {
        s[--len] = '\0';
    }
}

static bool token_present(const char *cmdline, const char *prefix)
{
    size_t plen = strlen(prefix);
    const char *p = cmdline;
    while (*p) {
        while (*p && isspace((unsigned char)*p))
            p++;
        if (!*p)
            break;
        const char *end = p;
        while (*end && !isspace((unsigned char)*end))
            end++;
        size_t tlen = (size_t)(end - p);
        if (tlen >= plen && strncmp(p, prefix, plen) == 0)
            return true;
        p = end;
    }
    return false;
}

/* Preserve live USB serial console / cpuidle tokens from /proc/cmdline */
static void append_live_debug_tokens(char *cmdline, size_t cap)
{
    FILE *f = fopen("/proc/cmdline", "r");
    if (!f)
        return;
    char live[4096];
    if (!fgets(live, sizeof(live), f)) {
        fclose(f);
        return;
    }
    fclose(f);
    trim_right(live);

    static const char *const keep_prefixes[] = {
        "g_serial.",
        "console=ttyGS0",
        "x-droid.cpuidle=",
    };

    char *save = NULL;
    for (char *tok = strtok_r(live, " \t", &save); tok; tok = strtok_r(NULL, " \t", &save)) {
        bool keep = false;
        for (size_t i = 0; i < sizeof(keep_prefixes) / sizeof(keep_prefixes[0]); i++) {
            if (strncmp(tok, keep_prefixes[i], strlen(keep_prefixes[i])) == 0) {
                keep = true;
                break;
            }
        }
        if (!keep)
            continue;
        /* Avoid duplicating the exact key prefix */
        char key[64];
        const char *eq = strchr(tok, '=');
        size_t klen = eq ? (size_t)(eq - tok + 1) : strlen(tok);
        if (klen >= sizeof(key))
            continue;
        memcpy(key, tok, klen);
        key[klen] = '\0';
        if (strncmp(tok, "console=ttyGS0", 14) == 0) {
            if (token_present(cmdline, "console=ttyGS0"))
                continue;
        } else if (token_present(cmdline, key)) {
            continue;
        }
        size_t cur = strlen(cmdline);
        size_t tlen = strlen(tok);
        if (cur + 1 + tlen + 1 < cap) {
            if (cur > 0)
                cmdline[cur++] = ' ';
            memcpy(cmdline + cur, tok, tlen + 1);
        }
    }
}

static int find_bls_entry(const char *mnt, char *out_path, size_t out_cap)
{
    char default_pat[256] = {0};
    char loader_conf[512];
    snprintf(loader_conf, sizeof(loader_conf), "%s/loader/loader.conf", mnt);
    FILE *lf = fopen(loader_conf, "r");
    if (lf) {
        char line[512];
        while (fgets(line, sizeof(line), lf)) {
            trim_right(line);
            char *p = line;
            while (*p && isspace((unsigned char)*p))
                p++;
            if (strncmp(p, "default", 7) == 0 && isspace((unsigned char)p[7])) {
                p += 7;
                while (*p && isspace((unsigned char)*p))
                    p++;
                snprintf(default_pat, sizeof(default_pat), "%s", p);
                break;
            }
        }
        fclose(lf);
    }

    char entries_dir[512];
    snprintf(entries_dir, sizeof(entries_dir), "%s/loader/entries", mnt);
    DIR *d = opendir(entries_dir);
    if (!d) {
        fprintf(stderr, "loi-kexec-stage: cannot open %s: %s\n", entries_dir, strerror(errno));
        return -1;
    }

    char chosen[256] = {0};
    struct dirent *ent;
    while ((ent = readdir(d)) != NULL) {
        const char *n = ent->d_name;
        size_t nlen = strlen(n);
        if (nlen < 6 || strcmp(n + nlen - 5, ".conf") != 0)
            continue;
        if (default_pat[0]) {
            /* Match exact name or prefix before '*' */
            char pat[256];
            snprintf(pat, sizeof(pat), "%s", default_pat);
            char *star = strchr(pat, '*');
            if (star) {
                *star = '\0';
                if (strncmp(n, pat, strlen(pat)) == 0) {
                    if (!chosen[0] || strcmp(n, chosen) > 0)
                        snprintf(chosen, sizeof(chosen), "%s", n);
                }
            } else if (strcmp(n, pat) == 0) {
                snprintf(chosen, sizeof(chosen), "%s", n);
                break;
            }
        } else {
            if (!chosen[0] || strcmp(n, chosen) > 0)
                snprintf(chosen, sizeof(chosen), "%s", n);
        }
    }
    closedir(d);

    if (!chosen[0]) {
        fprintf(stderr, "loi-kexec-stage: no BLS entry found in %s\n", entries_dir);
        return -1;
    }
    snprintf(out_path, out_cap, "%s/%s", entries_dir, chosen);
    return 0;
}

static int open_uncompressed_kernel(const char *path)
{
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) {
        fprintf(stderr, "loi-kexec-stage: open(%s) failed: %s\n", path, strerror(errno));
        return -1;
    }

    unsigned char magic[2] = {0, 0};
    if (pread(fd, magic, 2, 0) == 2 && magic[0] == 0x1f && magic[1] == 0x8b) {
        int mfd = sys_memfd_create("loi-kernel-image", MFD_CLOEXEC);
        if (mfd < 0) {
            fprintf(stderr, "loi-kexec-stage: memfd_create failed: %s\n", strerror(errno));
            close(fd);
            return -1;
        }
        gzFile gz = gzdopen(fd, "rb");
        if (!gz) {
            fprintf(stderr, "loi-kexec-stage: gzdopen failed\n");
            close(fd);
            close(mfd);
            return -1;
        }
        char buf[65536];
        int r;
        while ((r = gzread(gz, buf, sizeof(buf))) > 0) {
            int off = 0;
            while (off < r) {
                ssize_t w = write(mfd, buf + off, (size_t)(r - off));
                if (w <= 0) {
                    fprintf(stderr, "loi-kexec-stage: memfd write failed: %s\n", strerror(errno));
                    gzclose(gz);
                    close(mfd);
                    return -1;
                }
                off += (int)w;
            }
        }
        if (r < 0) {
            fprintf(stderr, "loi-kexec-stage: gzread error decompressing %s\n", path);
            gzclose(gz);
            close(mfd);
            return -1;
        }
        gzclose(gz); /* closes fd */
        if (lseek(mfd, 0, SEEK_SET) < 0) {
            close(mfd);
            return -1;
        }
        return mfd;
    }

    return fd;
}

static int stage_kexec(const char *boot_dev_override, bool force)
{
    if (!force && is_kexec_loaded()) {
        fprintf(stderr, "loi-kexec-stage: kexec image already loaded\n");
        return 0;
    }

    static const char *const candidates[] = {
        "/dev/block/by-name/loi_boot",
        "/dev/block/platform/soc/259cc0000.nvme/by-name/loi_boot",
        "/dev/block/nvme0n1p2",
    };

    const char *dev = boot_dev_override;
    if (!dev) {
        for (size_t i = 0; i < sizeof(candidates) / sizeof(candidates[0]); i++) {
            if (access(candidates[i], R_OK) == 0) {
                dev = candidates[i];
                break;
            }
        }
    }
    if (!dev) {
        fprintf(stderr, "loi-kexec-stage: loi_boot block device not found\n");
        return -1;
    }

    const char *mnt = "/mnt/vendor/loi_boot";
    mkdir("/mnt/vendor", 0755);
    if (mkdir(mnt, 0755) < 0 && errno != EEXIST) {
        mnt = "/data/local/tmp/loi_boot";
        mkdir(mnt, 0755);
    }

    bool mounted = false;
    if (mount(dev, mnt, "vfat", MS_RDONLY | MS_NOEXEC | MS_NOSUID | MS_NODEV, NULL) == 0) {
        mounted = true;
    } else if (errno == EBUSY) {
        /* Already mounted */
    } else {
        fprintf(stderr, "loi-kexec-stage: mount(%s, %s, vfat) failed: %s\n",
                dev, mnt, strerror(errno));
        return -1;
    }

    int rc = -1;
    int kfd = -1, ifd = -1;
    char entry_path[512];
    if (find_bls_entry(mnt, entry_path, sizeof(entry_path)) < 0)
        goto out;

    FILE *ef = fopen(entry_path, "r");
    if (!ef) {
        fprintf(stderr, "loi-kexec-stage: cannot open %s: %s\n", entry_path, strerror(errno));
        goto out;
    }

    char linux_rel[512] = {0};
    char initrd_rel[512] = {0};
    char cmdline[4096] = {0};
    char line[4096];
    while (fgets(line, sizeof(line), ef)) {
        trim_right(line);
        char *p = line;
        while (*p && isspace((unsigned char)*p))
            p++;
        if (*p == '#' || !*p)
            continue;
        if (strncmp(p, "linux", 5) == 0 && isspace((unsigned char)p[5])) {
            p += 5;
            while (*p && isspace((unsigned char)*p))
                p++;
            snprintf(linux_rel, sizeof(linux_rel), "%s", p);
        } else if (strncmp(p, "initrd", 6) == 0 && isspace((unsigned char)p[6])) {
            p += 6;
            while (*p && isspace((unsigned char)*p))
                p++;
            snprintf(initrd_rel, sizeof(initrd_rel), "%s", p);
        } else if (strncmp(p, "options", 7) == 0 && isspace((unsigned char)p[7])) {
            p += 7;
            while (*p && isspace((unsigned char)*p))
                p++;
            if (cmdline[0]) {
                strncat(cmdline, " ", sizeof(cmdline) - strlen(cmdline) - 1);
            }
            strncat(cmdline, p, sizeof(cmdline) - strlen(cmdline) - 1);
        }
    }
    fclose(ef);

    if (!linux_rel[0]) {
        fprintf(stderr, "loi-kexec-stage: BLS entry %s missing 'linux' line\n", entry_path);
        goto out;
    }

    append_live_debug_tokens(cmdline, sizeof(cmdline));

    char linux_full[1024];
    snprintf(linux_full, sizeof(linux_full), "%s/%s", mnt,
             linux_rel[0] == '/' ? linux_rel + 1 : linux_rel);
    kfd = open_uncompressed_kernel(linux_full);
    if (kfd < 0)
        goto out;

    unsigned long flags = 0;
    if (initrd_rel[0]) {
        char initrd_full[1024];
        snprintf(initrd_full, sizeof(initrd_full), "%s/%s", mnt,
                 initrd_rel[0] == '/' ? initrd_rel + 1 : initrd_rel);
        ifd = open(initrd_full, O_RDONLY | O_CLOEXEC);
        if (ifd < 0) {
            fprintf(stderr, "loi-kexec-stage: open(%s) failed: %s\n",
                    initrd_full, strerror(errno));
            goto out;
        }
    } else {
        flags |= KEXEC_FILE_NO_INITRAMFS;
    }

    if (force && is_kexec_loaded())
        unload_kexec();

    if (sys_kexec_file_load(kfd, ifd, strlen(cmdline) + 1, cmdline, flags) < 0) {
        fprintf(stderr, "loi-kexec-stage: kexec_file_load failed: %s\n", strerror(errno));
        goto out;
    }

    fprintf(stderr, "loi-kexec-stage: staged %s (entry %s)\n", linux_rel, entry_path);
    rc = 0;

out:
    if (ifd >= 0)
        close(ifd);
    if (kfd >= 0)
        close(kfd);
    if (mounted)
        umount2(mnt, MNT_DETACH);
    return rc;
}

static int trigger_powerctl(const char *target)
{
    char prop[128];
    snprintf(prop, sizeof(prop), "reboot,%s", target);
    execl("/system/bin/setprop", "setprop", "sys.powerctl", prop, (char *)NULL);
    fprintf(stderr, "loi-kexec-stage: exec setprop failed: %s\n", strerror(errno));
    return -1;
}

int main(int argc, char **argv)
{
    bool force = false;
    bool do_unload = false;
    bool reboot_android = false;
    bool reboot_ios = false;
    const char *boot_dev = NULL;

    for (int i = 1; i < argc; i++) {
        if (strcmp(argv[i], "--stage") == 0) {
            continue;
        } else if (strcmp(argv[i], "--force") == 0 || strcmp(argv[i], "-f") == 0) {
            force = true;
        } else if (strcmp(argv[i], "--unload") == 0 || strcmp(argv[i], "-u") == 0) {
            do_unload = true;
        } else if (strcmp(argv[i], "--reboot-android") == 0) {
            reboot_android = true;
        } else if (strcmp(argv[i], "--reboot-ios") == 0) {
            reboot_ios = true;
        } else if (strcmp(argv[i], "--boot-dev") == 0 && i + 1 < argc) {
            boot_dev = argv[++i];
        } else {
            fprintf(stderr, "usage: %s [--stage] [--force] [--unload] [--reboot-android] [--reboot-ios] [--boot-dev <dev>]\n", argv[0]);
            return 2;
        }
    }

    if (do_unload)
        return unload_kexec() == 0 ? 0 : 1;

    if (reboot_ios) {
        unload_kexec();
        return trigger_powerctl("ios") == 0 ? 0 : 1;
    }

    if (stage_kexec(boot_dev, force) != 0)
        return 1;

    if (reboot_android)
        return trigger_powerctl("android") == 0 ? 0 : 1;

    return 0;
}
