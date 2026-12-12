/* SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception */

#ifndef WAMR_SDK_STDLIB_H
#define WAMR_SDK_STDLIB_H

#include <stddef.h>

/* The firmware provides these functions. */
__attribute__((noreturn)) void abort(void);
int abs(int value);
void *bsearch(const void *key, const void *base, size_t count, size_t size,
              int (*compare)(const void *, const void *));
void qsort(void *base, size_t count, size_t size,
           int (*compare)(const void *, const void *));

#endif
