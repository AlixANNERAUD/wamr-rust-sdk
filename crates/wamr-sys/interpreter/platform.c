#include "platform_api_vmcore.h"

/* The other platform functions are in Rust: `src/interpreter.rs` of this
   crate and `src/interpreter/allocation.rs` of the SDK crate. These two functions
   stay in C, because `os_printf` takes a variable argument list and
   `os_vprintf` receives a `va_list`. The C compiler and the Rust compiler pass
   a `va_list` differently on Xtensa. */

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
