#if defined(__GNUC__) && !defined(_WIN32)
#define IZC_API __attribute__((visibility("default")))
#endif
#define IZC_IMPLEMENTATION
#include <izc.h>
