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
int os_mutex_init(korp_mutex *mutex) { *mutex = 0; return 0; }
int os_mutex_destroy(korp_mutex *mutex) { (void)mutex; return 0; }
int os_mutex_lock(korp_mutex *mutex) { (void)mutex; return 0; }
int os_mutex_unlock(korp_mutex *mutex) { (void)mutex; return 0; }
uint64 os_time_get_boot_us(void) { return 0; }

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

#include <sys/reent.h>

static struct _reent reentrancy = _REENT_INIT(reentrancy);

struct _reent *__getreent(void) { return &reentrancy; }

void *_malloc_r(struct _reent *context, size_t size)
{
    (void)context;
    return wamr_sdk_allocate(false, size);
}

void *_calloc_r(struct _reent *context, size_t count, size_t size)
{
    (void)context;
    if (size != 0 && count > UINT_MAX / size)
        return NULL;
    return wamr_sdk_allocate(true, count * size);
}

void *_realloc_r(struct _reent *context, void *pointer, size_t size)
{
    (void)context;
    return wamr_sdk_resize(false, pointer, size);
}

void _free_r(struct _reent *context, void *pointer)
{
    (void)context;
    wamr_sdk_free(pointer);
}
