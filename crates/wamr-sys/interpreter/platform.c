#include "platform_api_vmcore.h"

extern void *wamr_sdk_allocate(bool linear, unsigned int size);
extern void *wamr_sdk_resize(bool linear, void *pointer, unsigned int size);
extern void wamr_sdk_free(void *pointer);
extern unsigned char _stack_end;

int bh_platform_init(void) { return 0; }
void bh_platform_destroy(void) {}
void *os_malloc(unsigned size) { return wamr_sdk_allocate(false, size); }
void *os_realloc(void *ptr, unsigned size) { return wamr_sdk_resize(false, ptr, size); }
void os_free(void *ptr) { wamr_sdk_free(ptr); }
uint8 *os_thread_get_stack_boundary(void) { return &_stack_end; }
korp_tid os_self_thread(void) { return 0; }
/* The bare-metal profile requires all WAMR calls on one native thread. */
int os_mutex_init(korp_mutex *mutex) { *mutex = 0; return 0; }
int os_mutex_destroy(korp_mutex *mutex) { (void)mutex; return 0; }
int os_mutex_lock(korp_mutex *mutex) { (void)mutex; return 0; }
int os_mutex_unlock(korp_mutex *mutex) { (void)mutex; return 0; }
uint64 os_time_get_boot_us(void) { return 0; }

/* With the `host-output` feature, the build defines BH_VPRINTF as the name of
   the C function of host_output.c that receives the WAMR log messages and the
   call stack dump. Without it, the output is discarded. */
#ifdef BH_VPRINTF
extern int BH_VPRINTF(const char *format, va_list arguments);

int os_vprintf(const char *format, va_list arguments)
{
    return BH_VPRINTF(format, arguments);
}

int os_printf(const char *format, ...)
{
    va_list arguments;
    va_start(arguments, format);
    int length = BH_VPRINTF(format, arguments);
    va_end(arguments);
    return length;
}
#else
int os_vprintf(const char *format, va_list arguments)
{
    (void)format;
    (void)arguments;
    return 0;
}

int os_printf(const char *format, ...)
{
    (void)format;
    return 0;
}
#endif
