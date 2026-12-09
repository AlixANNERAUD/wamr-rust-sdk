/* SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception */

#ifndef WAMR_SDK_STDIO_H
#define WAMR_SDK_STDIO_H

#include <stdarg.h>
#include <stddef.h>

#define snprintf wamr_sdk_snprintf
#define vsnprintf wamr_sdk_vsnprintf

__attribute__((format(printf, 3, 4)))
int snprintf(char *buffer, size_t capacity, const char *format, ...);
__attribute__((format(printf, 3, 0)))
int vsnprintf(char *buffer, size_t capacity, const char *format, va_list arguments);

#endif
