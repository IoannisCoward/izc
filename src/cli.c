// The izc command: compresses and decompresses files and streams.
#define _DEFAULT_SOURCE 1  // For POSIX beside strict C11.
#define _DARWIN_C_SOURCE 1
#define _CRT_SECURE_NO_WARNINGS 1
#include <izc.h>
#include <errno.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <sys/stat.h>
#include <sys/types.h>
#if defined(_WIN32)
#include <fcntl.h>
#include <io.h>
#include <windows.h>
#define isatty _isatty
#define fileno _fileno
#define S_ISREG(mode) (((mode) & _S_IFMT) == _S_IFREG)
#else
#include <fcntl.h>
#include <unistd.h>
#endif

#if !defined(IZC_COMMAND_VERSION)
#define IZC_COMMAND_VERSION "1.0.0-alpha"
#endif

static const char usage[] =
    "izc [options] [file...]  Without files, or for -, from standard input to standard output.\n"
    "\n"
    "  -0 ... -12      Level, 6 unless given. --fast=1 ... 3 are faster still.\n"
    "  --raw, --light  No entropy coding, or little: larger, and faster to decompress.\n"
    "  -d              Decompress.\n"
    "  -t              Test: decompress to nowhere.\n"
    "  -b              Benchmark in memory.\n"
    "  -o FILE, -c     Write to a file, or to standard output, instead of adding or removing .izc.\n"
    "  -f, --rm, -q    Overwrite files, remove inputs that are done, say only what goes wrong.\n"
    "  -T N            Threads; 0 for all cores. Up to 4 unless given.\n"
    "  -w N, --long    Window of 2^N bytes, 10 to 30; 27.\n"
    "  -D FILE         Dictionary: what --train makes, or an older version of the input.\n"
    "  --train         Make a dictionary from files that are like the inputs to come. Needs -o; --size=BYTES.\n"
    "  --no-check      No checksum.\n"
    "  --version, -h\n";

enum { PIECE = 1 << 20 };
static enum { PACK, UNPACK, TEST, BENCHMARK, TRAIN } mode = PACK;
static izc_options options = {IZC_DEFAULT_LEVEL, IZC_FULL, 0, 0, true, NULL, 0};
static bool force, quiet, removing, to_stdout; static const char* target; static int status;
static uint8_t* piece; static izc_encoder* encoder; static izc_decoder* decoder;
static char partial[4096];  // The output while it is incomplete.

static bool fail(const char* name, const char* why) { fprintf(stderr, "izc: %s: %s\n", name, why); status = 1; return false; }
static void die(const char* name, const char* why) { fail(name, why); exit(1); }
static void* must(void* p) { if (!p) die("memory", izc_error_text(IZC_MEMORY)); return p; }
static void interrupted(int signal) { if (*partial) remove(partial); _Exit(128 + signal); }
// A new file, for its owner's eyes until it is whole if the input may be private.
static FILE* create(const char* name, bool discreet) {
#if defined(_WIN32)
    (void)discreet; return fopen(name, "wbx");
#else
    const int fd = open(name, O_WRONLY | O_CREAT | O_EXCL, discreet ? 0600 : 0666); return fd < 0 ? NULL : fdopen(fd, "wb");
#endif
}
static double now(void) { struct timespec t; timespec_get(&t, TIME_UTC); return (double)t.tv_sec + 1e-9 * (double)t.tv_nsec; }

static uint8_t* load(const char* name, size_t* size) {
    FILE* const f = fopen(name, "rb"); size_t room = PIECE; uint8_t* data = (uint8_t*)must(malloc(room)); *size = 0; if (!f) die(name, strerror(errno));
    for (size_t n; (n = fread(data + *size, 1, room - *size, f));) if ((*size += n) == room) data = (uint8_t*)must(realloc(data, room *= 2));
    if (ferror(f)) die(name, strerror(errno));
    fclose(f); return data;
}

typedef struct { uint64_t read, written; } counts;
static bool put(const char* name, FILE* out, const izc_step* step, counts* n) {
    if (step->error) return fail(name, izc_error_text(step->error));
    n->read += step->read; n->written += step->size; return !out || fwrite(step->output, 1, step->size, out) == step->size || fail(name, strerror(errno));
}
static bool pack(const char* name, FILE* in, FILE* out, uint64_t size, counts* n) {
    const izc_error error = izc_encoder_begin(encoder, size, options); if (error) return fail(name, izc_error_text(error));
    for (bool end = false; !end;) {
        size_t left = fread(piece, 1, PIECE, in); if (ferror(in)) return fail(name, strerror(errno));
        end = left < PIECE; const uint8_t* p = piece;
        for (izc_step step = {0}; !step.done; p += step.read, left -= step.read) { step = izc_encoder_push(encoder, p, left, end ? IZC_END : IZC_MORE); if (!put(name, out, &step, n)) return false; }
    }
    return true;
}
static bool unpack(const char* name, FILE* in, FILE* out, counts* n) {
    bool done = false; izc_decoder_reset(decoder);
    for (size_t left; (left = fread(piece, 1, PIECE, in));) for (const uint8_t* p = piece; left;) {
        const izc_step step = izc_decoder_push(decoder, p, left); if (!put(name, out, &step, n)) return false;
        p += step.read; left -= step.read; if ((done = step.done)) izc_decoder_reset(decoder);
    }
    return ferror(in) ? fail(name, strerror(errno)) : done || fail(name, izc_error_text(IZC_TRUNCATED));
}

static bool process(const char* name) {
    const bool standard = !strcmp(name, "-"), packing = mode == PACK; FILE *in = standard ? stdin : fopen(name, "rb"), *out = NULL; struct stat about, old; if (!in) return fail(name, strerror(errno));
    const bool regular = !fstat(fileno(in), &about) && S_ISREG(about.st_mode), named = mode != TEST && !to_stdout && (target || !standard); char path[4096 - 16]; bool ok = true, spent = false;  // Spent: the output has all that was in the input, elsewhere.
    counts n = {0, 0}; const double start = now();
    if (named) {
        const size_t length = strlen(name), stem = length - 4; int wrote;
        if (target) wrote = snprintf(path, sizeof path, "%s", target);
        else if (packing) wrote = snprintf(path, sizeof path, "%s.izc", name);
        else if (length > 4 && !strcmp(name + stem, ".izc")) wrote = snprintf(path, sizeof path, "%.*s", (int)stem, name);
        else ok = fail(name, "does not end in .izc; say where to with -o or -c"), wrote = 0;
        if (ok && wrote >= (int)sizeof path) ok = fail(name, strerror(ENAMETOOLONG));
        const bool exists = ok && !stat(path, &old), device = exists && !S_ISREG(old.st_mode); if (exists && !device && !force) ok = fail(path, "exists; -f overwrites it");
        spent = !standard && !device && !(exists && regular && old.st_ino == about.st_ino && old.st_dev == about.st_dev);
        if (ok && device && !(out = fopen(path, "wb"))) ok = fail(path, strerror(errno));
        if (ok && !device) {
            char draft[sizeof partial]; snprintf(draft, sizeof draft, "%s.partial", path);
            if ((out = create(draft, regular))) strcpy(partial, draft); else ok = fail(draft, strerror(errno));
        }
    } else if (mode != TEST) {
        out = stdout; if (packing && !force && isatty(fileno(stdout))) ok = fail("standard output", "is a terminal; -f writes to it anyway");
    }
    if (ok) {
        setvbuf(in, NULL, _IONBF, 0); if (out) setvbuf(out, NULL, _IONBF, 0);
        ok = packing ? pack(name, in, out, regular && !standard ? (uint64_t)about.st_size : IZC_UNKNOWN, &n) : unpack(name, in, out, &n);
    }
    if (!standard) fclose(in);
    if (out && (named ? fclose(out) : fflush(out)) && ok) ok = fail(named ? path : "standard output", strerror(errno));
    if (*partial) {
#if !defined(_WIN32)
        if (ok && regular) {
#if defined(__APPLE__)
            const struct timespec times[2] = {about.st_atimespec, about.st_mtimespec};
#else
            const struct timespec times[2] = {about.st_atim, about.st_mtim};
#endif
            if (chmod(partial, about.st_mode & 0777) || utimensat(AT_FDCWD, partial, times, 0)) ok = fail(path, strerror(errno));
        }
#else
        if (ok) remove(path);
#endif
        if (ok && rename(partial, path)) ok = fail(path, strerror(errno));
        if (!ok) remove(partial);
        *partial = 0;
    }
    if (ok && !quiet && (named || mode == TEST)) {
        const uint64_t plain = packing ? n.read : n.written, packed = packing ? n.written : n.read;
        fprintf(stderr, "%s: %llu -> %llu bytes, ratio %.3f, %.0f MB/s\n", name, (unsigned long long)n.read, (unsigned long long)n.written, packed ? (double)plain / (double)packed : 0., (double)plain / (now() - start) / 1e6);
    }
    if (ok && removing && spent && remove(name)) ok = fail(name, strerror(errno));
    return ok;
}

static void benchmark(const char* name) {
    size_t size; uint8_t* const data = load(name, &size); const size_t room = izc_bound(size); uint8_t *const packed = (uint8_t*)must(malloc(room)), *const again = (uint8_t*)must(malloc(size + 1)); double best[2] = {1e9, 1e9}; izc_result r = {0, 0, IZC_OK};
    for (int k = 0; k < 2; ++k) for (const double begin = now(); now() - begin < 1.5;) {
        const double start = now(); const izc_result x = k ? izc_decoder_run(decoder, again, size, packed, r.written) : izc_encoder_run(encoder, packed, room, data, size, options);
        const double took = now() - start; if (took < best[k]) best[k] = took;
        if (x.error) die(name, izc_error_text(x.error));
        if (!k) r = x;
    }
    if (memcmp(data, again, size)) die(name, izc_error_text(IZC_CORRUPT));
    printf("%s: %zu -> %zu bytes, ratio %.3f, compress %.0f MB/s, decompress %.0f MB/s\n", name, size, r.written, (double)size / (double)r.written, (double)size / best[0] / 1e6, (double)size / best[1] / 1e6); free(data); free(packed); free(again);
}

static void train(char** names, int count, size_t capacity) {
    size_t *const sizes = (size_t*)must(malloc((size_t)count * sizeof *sizes + 1)), total = 0; uint8_t *samples = NULL, *const dictionary = (uint8_t*)must(malloc(capacity + 1)); if (!target) die("--train", "needs -o");
    for (int i = 0; i < count; ++i) { uint8_t* const data = load(names[i], sizes + i); samples = (uint8_t*)must(realloc(samples, total + sizes[i] + 1)); memcpy(samples + total, data, sizes[i]); total += sizes[i]; free(data); }
    const size_t n = izc_train(dictionary, capacity, samples, sizes, (size_t)count); if (!n) die("--train", "too little to learn from; many small files are best");
    FILE* const out = fopen(target, force ? "wb" : "wbx"); if (!out || fwrite(dictionary, 1, n, out) != n || fclose(out)) die(target, strerror(errno));
    if (!quiet) fprintf(stderr, "%s: %zu bytes from %d files of %zu bytes\n", target, n, count, total);
}

static uint32_t cores(void) {
#if defined(_WIN32)
    SYSTEM_INFO info; GetSystemInfo(&info); return info.dwNumberOfProcessors;
#else
    const long n = sysconf(_SC_NPROCESSORS_ONLN); return n > 0 ? (uint32_t)n : 1;
#endif
}
static long number(const char* option, const char* text, long most) { char* end; const long x = strtol(text, &end, 10); if (end == text || *end || x < 0 || x > most) die(option, "needs a number in its range"); return x; }

int main(int argc, char** argv) {
    int files = 0; size_t capacity = 100 << 10; const char* dictionary = NULL; options.threads = cores() < 4 ? cores() : 4; bool literal = false;
    for (int i = 1; i < argc; ++i) {
        char* const a = argv[i];
        // An option's value follows it, with or without a space.
#define VALUE (a[2] ? a + 2 : ++i < argc ? argv[i] : (die(a, "needs a value"), a))
        if (literal || a[0] != '-' || !a[1]) argv[files++] = a;
        else if (!strcmp(a, "--")) literal = true;
        else if (a[1] >= '0' && a[1] <= '9') options.level = (int)number(a, a + 1, IZC_MAX_LEVEL);
        else if (!strcmp(a, "--fast")) options.level = -1;
        else if (!strncmp(a, "--fast=", 7)) options.level = -(int)number(a, a + 7, -IZC_MIN_LEVEL);
        else if (!strcmp(a, "--raw")) options.entropy = IZC_NONE;
        else if (!strcmp(a, "--light")) options.entropy = IZC_LIGHT;
        else if (!strcmp(a, "--rm")) removing = true;
        else if (!strcmp(a, "--long")) options.window = 27;
        else if (!strcmp(a, "--no-check")) options.checksum = false;
        else if (!strcmp(a, "--train")) mode = TRAIN;
        else if (!strncmp(a, "--size=", 7)) capacity = (size_t)number(a, a + 7, 1 << 30);
        else if (!strcmp(a, "--version")) return puts("izc " IZC_COMMAND_VERSION), 0;
        else if (!strcmp(a, "-h") || !strcmp(a, "--help")) return fputs(usage, stdout), 0;
        else if (a[1] == 'T') options.threads = (uint32_t)number(a, VALUE, 1 << 16), options.threads = options.threads ? options.threads : cores();
        else if (a[1] == 'w') options.window = (uint32_t)number(a, VALUE, 30);
        else if (a[1] == 'o') target = VALUE;
        else if (a[1] == 'D') dictionary = VALUE;
        else for (const char* p = a + 1; *p; ++p) switch (*p) {
            case 'd': mode = UNPACK; break;
            case 't': mode = TEST; break;
            case 'b': mode = BENCHMARK; break;
            case 'c': to_stdout = true; break;
            case 'f': force = true; break;
            case 'k': break;  // As with gzip and zstd; inputs are kept anyway.
            case 'q': quiet = true; break;
            default: fputs(usage, stderr); die(a, "unknown option");
        }
    }
    if (mode == TRAIN) return train(argv, files, capacity), 0;
    if (!files) argv[files++] = (char*)"-";
    if (target && files > 1) die(target, "is one output for several inputs");
#if defined(_WIN32)
    _setmode(_fileno(stdin), _O_BINARY); _setmode(_fileno(stdout), _O_BINARY);
#endif
    signal(SIGINT, interrupted); signal(SIGTERM, interrupted);
    piece = (uint8_t*)must(malloc(PIECE)); encoder = (izc_encoder*)must(izc_encoder_new()); decoder = (izc_decoder*)must(izc_decoder_new()); izc_decoder_allow(decoder, 31);
    if (dictionary) { size_t size; uint8_t* const data = load(dictionary, &size); izc_dictionary* const d = izc_dictionary_new(data, size); if (!d) die(dictionary, izc_error_text(IZC_DICTIONARY)); options.dictionary = d; izc_decoder_use(decoder, d); free(data); }
    for (int i = 0; i < files; ++i) if (mode == BENCHMARK) benchmark(argv[i]); else process(argv[i]);
    return status;
}
