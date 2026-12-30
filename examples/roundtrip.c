#include <izc.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(void) {
    enum { SIZE = 65536 }; static uint8_t input[SIZE], output[SIZE]; for (size_t i = 0; i < SIZE; ++i) input[i] = (uint8_t)(i % 251);
    const size_t room = izc_bound(SIZE); uint8_t* frame = malloc(room); if (!frame) return 1;

    const izc_options options = {.level = 9, .entropy = IZC_FULL}; const izc_result packed = izc_compress(frame, room, input, SIZE, options);
    if (packed.error) return fprintf(stderr, "%s\n", izc_error_text(packed.error)), 1;

    izc_info info; if (izc_inspect(frame, packed.written, &info) || info.size != SIZE) return 1;
    const izc_result restored = izc_decompress(output, SIZE, frame, packed.written); if (restored.error || memcmp(input, output, SIZE)) return 1;
    printf("%d bytes -> %zu bytes\n", SIZE, packed.written); free(frame); return 0;
}
