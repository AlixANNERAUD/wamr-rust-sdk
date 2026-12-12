/* SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception */

/* The `host-output` feature defines BH_VPRINTF as `wamr_sdk_vprintf`. WAMR
   calls it for every message and for the call stack dump.

   The function formats the C format string with the C library and gives the
   text to the host as a pointer and a length. A `va_list` never crosses the
   language boundary, because the C compiler and the Rust compiler pass it
   differently on Xtensa. */

#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>

/* The host function. It receives text that is not NUL terminated, and may
   receive several fragments for one message. */
extern void wamr_sdk_write(const char *text, size_t length);

int wamr_sdk_vprintf(const char *format, va_list arguments)
{
    /* The text is truncated to the buffer. Stack use stays fixed. */
    char text[256];
    int length = vsnprintf(text, sizeof(text), format, arguments);
    /* The C standard does not promise a terminated text when `vsnprintf`
       fails. Terminate it here, so that `strlen` stays in the buffer. The host
       receives the text written before the failure. */
    text[sizeof(text) - 1] = '\0';
    wamr_sdk_write(text, strlen(text));
    return length;
}
